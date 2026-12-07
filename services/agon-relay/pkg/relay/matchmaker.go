// SPDX-License-Identifier: AGPL-3.0-or-later
//
// Cross-play matchmaker queue (`negotiate_match_sim_hz`) and live per-match
// FNV-1a 64-bit Desync Auditor.

package relay

import (
	"crypto/rand"
	"encoding/binary"
	"fmt"
	"sync"
	"time"

	"github.com/kvnloo/agon/services/agon-relay/pkg/protocol"
)

// TransportKind identifies a peer's active link protocol.
type TransportKind string

const (
	TransportUDP TransportKind = "udp"
	TransportWS  TransportKind = "ws"
)

// queueKey scopes matchmaking buckets so peers only pair on matching sport,
// surface, roster size, and optional private room code.
type queueKey struct {
	sportID         uint8
	surfaceID       uint8
	athletesPerTeam uint8
	roomCode        [protocol.RoomCodeSize]byte
}

type queuedPeer struct {
	ticketID   uint64
	endpointID string
	transport  TransportKind
	sendFn     func([]byte) error
	join       protocol.JoinQueue
	recHz      uint32
	enqueuedAt time.Time
}

// DesyncRecord captures the exact frame and disagreeing FNV-1a hashes on desync.
type DesyncRecord struct {
	Frame     uint64 `json:"frame"`
	HashPeer0 string `json:"hash_peer_0"`
	HashPeer1 string `json:"hash_peer_1"`
}

type peerSlotState struct {
	slot         uint8
	sessionToken uint64
	endpointID   string
	transport    TransportKind
	hardware     protocol.HardwareProfile
	displayHz    uint32
	recHz        uint32
	sendFn       func([]byte) error
}

type frameHashPair struct {
	has0  bool
	hash0 uint64
	has1  bool
	hash1 uint64
	done  bool
}

// Match holds active match routing state and the live FNV-1a Desync Auditor.
type Match struct {
	mu sync.Mutex

	ID                  uint64
	Seed                uint64
	SportID             uint8
	SurfaceID           uint8
	AthletesPerTeam     uint8
	RoomCode            string
	NegotiatedSimHz     uint32
	RollbackWindow      uint16
	InputDelayFrames    uint16
	LaunchBall          protocol.LaunchBallQ32
	CreatedAt           time.Time
	Active              bool
	Peers               [2]peerSlotState
	ForwardedBundles    uint64
	DroppedBundles      uint64
	VerifiedCheckpoints uint64
	DesyncCount         uint64
	DesyncRecords       []DesyncRecord

	// Bounded map of confirmed-frame hashes awaiting peer comparison.
	pendingHashes map[uint64]*frameHashPair
}

// MatchSummary is the JSON-serializable view returned by `GET /v1/matches`.
type MatchSummary struct {
	MatchID             uint64         `json:"match_id"`
	Sport               string         `json:"sport"`
	SportID             uint8          `json:"sport_id"`
	SurfaceID           uint8          `json:"surface_id"`
	AthletesPerTeam     uint8          `json:"athletes_per_team"`
	RoomCode            string         `json:"room_code,omitempty"`
	NegotiatedSimHz     uint32         `json:"negotiated_sim_hz"`
	RollbackWindow      uint16         `json:"rollback_window"`
	Peer0Transport      TransportKind  `json:"peer_0_transport"`
	Peer1Transport      TransportKind  `json:"peer_1_transport"`
	Peer0RecHz          uint32         `json:"peer_0_recommended_hz"`
	Peer1RecHz          uint32         `json:"peer_1_recommended_hz"`
	Active              bool           `json:"active"`
	ForwardedBundles    uint64         `json:"forwarded_bundles"`
	DroppedBundles      uint64         `json:"dropped_bundles"`
	VerifiedCheckpoints uint64         `json:"verified_checkpoints"`
	DesyncCount         uint64         `json:"desync_count"`
	DesyncRecords       []DesyncRecord `json:"desync_records,omitempty"`
}

func (m *Match) Summary() MatchSummary {
	m.mu.Lock()
	defer m.mu.Unlock()
	recs := make([]DesyncRecord, len(m.DesyncRecords))
	copy(recs, m.DesyncRecords)
	return MatchSummary{
		MatchID:             m.ID,
		Sport:               protocol.SportName(m.SportID),
		SportID:             m.SportID,
		SurfaceID:           m.SurfaceID,
		AthletesPerTeam:     m.AthletesPerTeam,
		RoomCode:            m.RoomCode,
		NegotiatedSimHz:     m.NegotiatedSimHz,
		RollbackWindow:      m.RollbackWindow,
		Peer0Transport:      m.Peers[0].transport,
		Peer1Transport:      m.Peers[1].transport,
		Peer0RecHz:          m.Peers[0].recHz,
		Peer1RecHz:          m.Peers[1].recHz,
		Active:              m.Active,
		ForwardedBundles:    m.ForwardedBundles,
		DroppedBundles:      m.DroppedBundles,
		VerifiedCheckpoints: m.VerifiedCheckpoints,
		DesyncCount:         m.DesyncCount,
		DesyncRecords:       recs,
	}
}

// recordSyncHash compares Peer 0 & Peer 1's FNV-1a 64-bit hashes at `frame`.
// Returns `(compared, matched, alert)`.
func (m *Match) recordSyncHash(slot uint8, frame uint64, hash uint64) (bool, bool, *protocol.DesyncAlert) {
	m.mu.Lock()
	defer m.mu.Unlock()
	if slot > 1 {
		return false, false, nil
	}
	if m.pendingHashes == nil {
		m.pendingHashes = make(map[uint64]*frameHashPair, 64)
	}
	entry, ok := m.pendingHashes[frame]
	if !ok {
		// Prevent unbounded growth on long matches if one peer drops sync packets.
		if len(m.pendingHashes) > 256 {
			var oldest uint64 = ^uint64(0)
			for f := range m.pendingHashes {
				if f < oldest {
					oldest = f
				}
			}
			delete(m.pendingHashes, oldest)
		}
		entry = &frameHashPair{}
		m.pendingHashes[frame] = entry
	}
	if slot == 0 {
		entry.has0 = true
		entry.hash0 = hash
	} else {
		entry.has1 = true
		entry.hash1 = hash
	}
	if !entry.has0 || !entry.has1 || entry.done {
		return false, false, nil
	}
	entry.done = true
	delete(m.pendingHashes, frame)

	if entry.hash0 == entry.hash1 {
		m.VerifiedCheckpoints++
		return true, true, nil
	}

	m.DesyncCount++
	m.DesyncRecords = append(m.DesyncRecords, DesyncRecord{
		Frame:     frame,
		HashPeer0: fmt.Sprintf("0x%016x", entry.hash0),
		HashPeer1: fmt.Sprintf("0x%016x", entry.hash1),
	})
	alert := &protocol.DesyncAlert{
		MatchID:   m.ID,
		Frame:     frame,
		HashPeer0: entry.hash0,
		HashPeer1: entry.hash1,
	}
	return true, false, alert
}

func randomUint64() uint64 {
	var b [8]byte
	if _, err := rand.Read(b[:]); err != nil {
		return uint64(time.Now().UnixNano()) ^ 0xA601_5EED_BEEF_1234
	}
	v := binary.LittleEndian.Uint64(b[:])
	if v == 0 {
		return 1
	}
	return v
}
