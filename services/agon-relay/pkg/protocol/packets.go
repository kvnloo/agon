// SPDX-License-Identifier: AGPL-3.0-or-later
//
// Agon GGPO Binary Wire Protocol v1 ("AGN1").
//
// Used identically across UDP datagrams AND RFC 6455 WebSocket binary frames
// so the relay can transparently bridge Native (UDP) <-> Browser/WASM (WS)
// cross-play with zero re-serialization drift and exact Q32.32 fixed-point inputs.

package protocol

import (
	"encoding/binary"
	"errors"
	"fmt"
	"math"
)

const (
	// Magic bytes identifying Agon GGPO Wire Protocol v1.
	Magic0 byte = 'A'
	Magic1 byte = 'G'
	Magic2 byte = 'N'
	Magic3 byte = '1'

	ProtocolVersion uint8 = 1

	HeaderSize        = 12
	HardwareWireSize  = 10
	RoomCodeSize      = 16
	InputEntrySize    = 44
	MaxInputEntries   = 64
	MaxDatagramBytes  = 4096
	MaxAthletesPerSide = 11
)

// Message type opcodes.
const (
	MsgJoinQueue   uint8 = 0x01
	MsgQueueAck    uint8 = 0x02
	MsgMatchStart  uint8 = 0x03
	MsgInputBundle uint8 = 0x04
	MsgSyncHash    uint8 = 0x05
	MsgDesyncAlert uint8 = 0x06
	MsgPing        uint8 = 0x07
	MsgPong        uint8 = 0x08
	MsgLeave       uint8 = 0x09
)

// AthleteInput button bitflags (matching `AthleteInput` booleans in physics.rs).
const (
	BtnChargeHeld    uint8 = 1 << 0
	BtnStrikePressed uint8 = 1 << 1
	BtnDivePressed   uint8 = 1 << 2
)

// Errors returned on malformed wire packets.
var (
	ErrTruncated       = errors.New("agon wire: packet truncated")
	ErrBadMagic        = errors.New("agon wire: invalid magic")
	ErrBadVersion      = errors.New("agon wire: unsupported protocol version")
	ErrInvalidMsgType  = errors.New("agon wire: unexpected message type")
	ErrTooManyEntries  = errors.New("agon wire: input bundle exceeds MaxInputEntries")
	ErrInvalidSport    = errors.New("agon wire: sport_id out of range")
	ErrInvalidRoster   = errors.New("agon wire: athletes_per_team out of range (1..=11)")
	ErrTrailingBytes   = errors.New("agon wire: unexpected trailing bytes")
)

// Header is the common 12-byte prefix on every UDP datagram and WS binary frame.
type Header struct {
	Version uint8
	MsgType uint8
	Flags   uint16
	Seq     uint32
}

// ParseHeader validates and decodes the 12-byte common header.
func ParseHeader(buf []byte) (Header, error) {
	if len(buf) < HeaderSize {
		return Header{}, ErrTruncated
	}
	if buf[0] != Magic0 || buf[1] != Magic1 || buf[2] != Magic2 || buf[3] != Magic3 {
		return Header{}, ErrBadMagic
	}
	ver := buf[4]
	if ver != ProtocolVersion {
		return Header{}, fmt.Errorf("%w: got %d", ErrBadVersion, ver)
	}
	return Header{
		Version: ver,
		MsgType: buf[5],
		Flags:   binary.LittleEndian.Uint16(buf[6:8]),
		Seq:     binary.LittleEndian.Uint32(buf[8:12]),
	}, nil
}

func putHeader(dst []byte, msgType uint8, flags uint16, seq uint32) {
	dst[0] = Magic0
	dst[1] = Magic1
	dst[2] = Magic2
	dst[3] = Magic3
	dst[4] = ProtocolVersion
	dst[5] = msgType
	binary.LittleEndian.PutUint16(dst[6:8], flags)
	binary.LittleEndian.PutUint32(dst[8:12], seq)
}

func putHardware(dst []byte, hw HardwareProfile) {
	dst[0] = hw.ArchID
	dst[1] = hw.SimdTier
	dst[2] = hw.Accelerator
	if hw.UnifiedMemory {
		dst[3] = 1
	} else {
		dst[3] = 0
	}
	binary.LittleEndian.PutUint16(dst[4:6], hw.LogicalCores)
	binary.LittleEndian.PutUint16(dst[6:8], hw.CacheLineBytes)
	binary.LittleEndian.PutUint16(dst[8:10], hw.PreferredSoaTile)
}

func getHardware(src []byte) HardwareProfile {
	return HardwareProfile{
		ArchID:           src[0],
		SimdTier:         src[1],
		Accelerator:      src[2],
		UnifiedMemory:    src[3] != 0,
		LogicalCores:     binary.LittleEndian.Uint16(src[4:6]),
		CacheLineBytes:   binary.LittleEndian.Uint16(src[6:8]),
		PreferredSoaTile: binary.LittleEndian.Uint16(src[8:10]),
	}
}

// JoinQueue (0x01) requests matchmaking or joining a private room code.
type JoinQueue struct {
	Seq             uint32
	SportID         uint8
	SurfaceID       uint8
	AthletesPerTeam uint8
	Hardware        HardwareProfile
	DisplayHz       uint32
	RoomCode        [RoomCodeSize]byte
	ClientNonce     uint64
}

const JoinQueueSize = HeaderSize + 3 + HardwareWireSize + 4 + RoomCodeSize + 8 // 53 bytes

func (m JoinQueue) Encode() []byte {
	buf := make([]byte, JoinQueueSize)
	putHeader(buf, MsgJoinQueue, 0, m.Seq)
	off := HeaderSize
	buf[off] = m.SportID
	buf[off+1] = m.SurfaceID
	buf[off+2] = m.AthletesPerTeam
	off += 3
	putHardware(buf[off:off+HardwareWireSize], m.Hardware)
	off += HardwareWireSize
	binary.LittleEndian.PutUint32(buf[off:off+4], m.DisplayHz)
	off += 4
	copy(buf[off:off+RoomCodeSize], m.RoomCode[:])
	off += RoomCodeSize
	binary.LittleEndian.PutUint64(buf[off:off+8], m.ClientNonce)
	return buf
}

func DecodeJoinQueue(buf []byte) (JoinQueue, error) {
	hdr, err := ParseHeader(buf)
	if err != nil {
		return JoinQueue{}, err
	}
	if hdr.MsgType != MsgJoinQueue {
		return JoinQueue{}, ErrInvalidMsgType
	}
	if len(buf) < JoinQueueSize {
		return JoinQueue{}, ErrTruncated
	}
	if len(buf) > JoinQueueSize {
		return JoinQueue{}, ErrTrailingBytes
	}
	off := HeaderSize
	sportID := buf[off]
	surfaceID := buf[off+1]
	perTeam := buf[off+2]
	if sportID >= SportCount {
		return JoinQueue{}, ErrInvalidSport
	}
	if perTeam < 1 || perTeam > MaxAthletesPerSide {
		return JoinQueue{}, ErrInvalidRoster
	}
	off += 3
	hw := getHardware(buf[off : off+HardwareWireSize])
	off += HardwareWireSize
	dispHz := binary.LittleEndian.Uint32(buf[off : off+4])
	off += 4
	var room [RoomCodeSize]byte
	copy(room[:], buf[off:off+RoomCodeSize])
	off += RoomCodeSize
	nonce := binary.LittleEndian.Uint64(buf[off : off+8])

	return JoinQueue{
		Seq:             hdr.Seq,
		SportID:         sportID,
		SurfaceID:       surfaceID,
		AthletesPerTeam: perTeam,
		Hardware:        hw,
		DisplayHz:       dispHz,
		RoomCode:        room,
		ClientNonce:     nonce,
	}, nil
}

// RoomCodeFromString encodes up to 16 UTF-8 bytes into a fixed zero-padded RoomCode.
func RoomCodeFromString(s string) [RoomCodeSize]byte {
	var out [RoomCodeSize]byte
	copy(out[:], s)
	return out
}

// RoomCodeString returns the trimmed string representation of a RoomCode.
func RoomCodeString(code [RoomCodeSize]byte) string {
	n := len(code)
	for n > 0 && code[n-1] == 0 {
		n--
	}
	return string(code[:n])
}

// QueueAck (0x02) acknowledges a client entering the matchmaking queue.
type QueueAck struct {
	Seq               uint32
	TicketID          uint64
	RecommendedSelfHz uint32
	QueueDepth        uint32
}

const QueueAckSize = HeaderSize + 8 + 4 + 4 // 28 bytes

func (m QueueAck) Encode() []byte {
	buf := make([]byte, QueueAckSize)
	putHeader(buf, MsgQueueAck, 0, m.Seq)
	binary.LittleEndian.PutUint64(buf[12:20], m.TicketID)
	binary.LittleEndian.PutUint32(buf[20:24], m.RecommendedSelfHz)
	binary.LittleEndian.PutUint32(buf[24:28], m.QueueDepth)
	return buf
}

func DecodeQueueAck(buf []byte) (QueueAck, error) {
	hdr, err := ParseHeader(buf)
	if err != nil {
		return QueueAck{}, err
	}
	if hdr.MsgType != MsgQueueAck {
		return QueueAck{}, ErrInvalidMsgType
	}
	if len(buf) != QueueAckSize {
		return QueueAck{}, ErrTruncated
	}
	return QueueAck{
		Seq:               hdr.Seq,
		TicketID:          binary.LittleEndian.Uint64(buf[12:20]),
		RecommendedSelfHz: binary.LittleEndian.Uint32(buf[20:24]),
		QueueDepth:        binary.LittleEndian.Uint32(buf[24:28]),
	}, nil
}

// LaunchBallQ32 stores exact Q32.32 initial ball state (pos, vel, omega).
type LaunchBallQ32 struct {
	PosX, PosY, PosZ       int64
	VelX, VelY, VelZ       int64
	OmegaX, OmegaY, OmegaZ int64
}

// FixedFromFloat64 quantizes a finite float64 into Q32.32 identically to
// `Fixed64::from_f64` in `crates/agon/src/fixed.rs`.
func FixedFromFloat64(v float64) int64 {
	if math.IsNaN(v) || math.IsInf(v, 0) {
		return 0
	}
	scaled := v * 4294967296.0
	if scaled >= float64(math.MaxInt64) {
		return math.MaxInt64
	}
	if scaled <= float64(math.MinInt64) {
		return math.MinInt64
	}
	return int64(math.Round(scaled))
}

// DefaultLaunchBall returns a realistic active in-play launch vector for each sport
// using exact dyadic Q32.32 coordinates (lossless across int64 and float64).
func DefaultLaunchBall(sportID uint8) LaunchBallQ32 {
	switch sportID {
	case SportTableTennisITTF:
		return LaunchBallQ32{
			PosX: FixedFromFloat64(-1.0), PosY: FixedFromFloat64(0.5), PosZ: FixedFromFloat64(0.125),
			VelX: FixedFromFloat64(8.0), VelY: FixedFromFloat64(1.5), VelZ: FixedFromFloat64(-0.5),
			OmegaX: 0, OmegaY: FixedFromFloat64(8.0), OmegaZ: FixedFromFloat64(-240.0),
		}
	case SportPadelFIP:
		return LaunchBallQ32{
			PosX: FixedFromFloat64(-6.0), PosY: FixedFromFloat64(2.0), PosZ: FixedFromFloat64(0.5),
			VelX: FixedFromFloat64(18.0), VelY: FixedFromFloat64(3.5), VelZ: FixedFromFloat64(-1.0),
			OmegaX: 0, OmegaY: FixedFromFloat64(10.0), OmegaZ: FixedFromFloat64(-120.0),
		}
	case SportBasketballNBAFIBA:
		return LaunchBallQ32{
			PosX: FixedFromFloat64(-4.0), PosY: FixedFromFloat64(2.5), PosZ: FixedFromFloat64(0.5),
			VelX: FixedFromFloat64(10.0), VelY: FixedFromFloat64(6.5), VelZ: FixedFromFloat64(-0.5),
			OmegaX: 0, OmegaY: 0, OmegaZ: FixedFromFloat64(24.0),
		}
	case SportVolleyballFIVB:
		return LaunchBallQ32{
			PosX: FixedFromFloat64(-7.0), PosY: FixedFromFloat64(2.75), PosZ: FixedFromFloat64(0.5),
			VelX: FixedFromFloat64(16.0), VelY: FixedFromFloat64(4.0), VelZ: FixedFromFloat64(-0.75),
			OmegaX: 0, OmegaY: 0, OmegaZ: FixedFromFloat64(-32.0),
		}
	case SportBadmintonBWF:
		return LaunchBallQ32{
			PosX: FixedFromFloat64(-5.5), PosY: FixedFromFloat64(2.5), PosZ: FixedFromFloat64(0.25),
			VelX: FixedFromFloat64(52.0), VelY: FixedFromFloat64(24.0), VelZ: FixedFromFloat64(-0.5),
			OmegaX: FixedFromFloat64(30.0), OmegaY: 0, OmegaZ: 0,
		}
	case SportBaseballMLB:
		return LaunchBallQ32{
			PosX: FixedFromFloat64(-18.44), PosY: FixedFromFloat64(1.85), PosZ: 0,
			VelX: FixedFromFloat64(42.5), VelY: FixedFromFloat64(-1.0), VelZ: FixedFromFloat64(0.25),
			OmegaX: 0, OmegaY: FixedFromFloat64(40.0), OmegaZ: FixedFromFloat64(240.0),
		}
	case SportGolfUSGA:
		return LaunchBallQ32{
			PosX: FixedFromFloat64(-180.0), PosY: FixedFromFloat64(0.05), PosZ: 0,
			VelX: FixedFromFloat64(73.3), VelY: FixedFromFloat64(14.1), VelZ: 0,
			OmegaX: 0, OmegaY: 0, OmegaZ: FixedFromFloat64(281.3),
		}
	default:
		// Tennis, Pickleball, Soccer, Football
		return LaunchBallQ32{
			PosX: FixedFromFloat64(-8.0), PosY: FixedFromFloat64(2.25), PosZ: FixedFromFloat64(0.5),
			VelX: FixedFromFloat64(24.0), VelY: FixedFromFloat64(4.25), VelZ: FixedFromFloat64(-1.25),
			OmegaX: 0, OmegaY: FixedFromFloat64(12.0), OmegaZ: FixedFromFloat64(-180.0),
		}
	}
}

// MatchStart (0x03) notifies both paired peers of their negotiated match parameters.
type MatchStart struct {
	Seq              uint32
	MatchID          uint64
	SessionToken     uint64
	Seed             uint64
	SportID          uint8
	SurfaceID        uint8
	AthletesPerTeam  uint8
	PeerSlot         uint8 // 0 = Team 0, 1 = Team 1
	LocalMask        uint32
	RemoteMask       uint32
	NegotiatedSimHz  uint32
	PeerARecHz       uint32
	PeerBRecHz       uint32
	RollbackWindow   uint16
	InputDelayFrames uint16
	LaunchBall       LaunchBallQ32
}

const MatchStartSize = HeaderSize + 8*3 + 4 + 4*5 + 2*2 + 8*9 // 136 bytes

func (m MatchStart) Encode() []byte {
	buf := make([]byte, MatchStartSize)
	putHeader(buf, MsgMatchStart, 0, m.Seq)
	off := HeaderSize
	binary.LittleEndian.PutUint64(buf[off:off+8], m.MatchID)
	off += 8
	binary.LittleEndian.PutUint64(buf[off:off+8], m.SessionToken)
	off += 8
	binary.LittleEndian.PutUint64(buf[off:off+8], m.Seed)
	off += 8
	buf[off] = m.SportID
	buf[off+1] = m.SurfaceID
	buf[off+2] = m.AthletesPerTeam
	buf[off+3] = m.PeerSlot
	off += 4
	binary.LittleEndian.PutUint32(buf[off:off+4], m.LocalMask)
	off += 4
	binary.LittleEndian.PutUint32(buf[off:off+4], m.RemoteMask)
	off += 4
	binary.LittleEndian.PutUint32(buf[off:off+4], m.NegotiatedSimHz)
	off += 4
	binary.LittleEndian.PutUint32(buf[off:off+4], m.PeerARecHz)
	off += 4
	binary.LittleEndian.PutUint32(buf[off:off+4], m.PeerBRecHz)
	off += 4
	binary.LittleEndian.PutUint16(buf[off:off+2], m.RollbackWindow)
	off += 2
	binary.LittleEndian.PutUint16(buf[off:off+2], m.InputDelayFrames)
	off += 2
	lb := [9]int64{
		m.LaunchBall.PosX, m.LaunchBall.PosY, m.LaunchBall.PosZ,
		m.LaunchBall.VelX, m.LaunchBall.VelY, m.LaunchBall.VelZ,
		m.LaunchBall.OmegaX, m.LaunchBall.OmegaY, m.LaunchBall.OmegaZ,
	}
	for _, v := range lb {
		binary.LittleEndian.PutUint64(buf[off:off+8], uint64(v))
		off += 8
	}
	return buf
}

func DecodeMatchStart(buf []byte) (MatchStart, error) {
	hdr, err := ParseHeader(buf)
	if err != nil {
		return MatchStart{}, err
	}
	if hdr.MsgType != MsgMatchStart {
		return MatchStart{}, ErrInvalidMsgType
	}
	if len(buf) != MatchStartSize {
		return MatchStart{}, ErrTruncated
	}
	off := HeaderSize
	m := MatchStart{Seq: hdr.Seq}
	m.MatchID = binary.LittleEndian.Uint64(buf[off : off+8])
	off += 8
	m.SessionToken = binary.LittleEndian.Uint64(buf[off : off+8])
	off += 8
	m.Seed = binary.LittleEndian.Uint64(buf[off : off+8])
	off += 8
	m.SportID = buf[off]
	m.SurfaceID = buf[off+1]
	m.AthletesPerTeam = buf[off+2]
	m.PeerSlot = buf[off+3]
	off += 4
	m.LocalMask = binary.LittleEndian.Uint32(buf[off : off+4])
	off += 4
	m.RemoteMask = binary.LittleEndian.Uint32(buf[off : off+4])
	off += 4
	m.NegotiatedSimHz = binary.LittleEndian.Uint32(buf[off : off+4])
	off += 4
	m.PeerARecHz = binary.LittleEndian.Uint32(buf[off : off+4])
	off += 4
	m.PeerBRecHz = binary.LittleEndian.Uint32(buf[off : off+4])
	off += 4
	m.RollbackWindow = binary.LittleEndian.Uint16(buf[off : off+2])
	off += 2
	m.InputDelayFrames = binary.LittleEndian.Uint16(buf[off : off+2])
	off += 2
	readI64 := func() int64 {
		v := int64(binary.LittleEndian.Uint64(buf[off : off+8]))
		off += 8
		return v
	}
	m.LaunchBall = LaunchBallQ32{
		PosX: readI64(), PosY: readI64(), PosZ: readI64(),
		VelX: readI64(), VelY: readI64(), VelZ: readI64(),
		OmegaX: readI64(), OmegaY: readI64(), OmegaZ: readI64(),
	}
	return m, nil
}

// InputEntry is one exact Q32.32 athlete input for a specific simulation frame.
// 44 bytes fixed-width on the wire (zero float rounding drift across architectures).
type InputEntry struct {
	Frame      uint64
	AthleteIdx uint8
	ShotType   uint8
	Buttons    uint8
	Reserved   uint8
	MoveXRaw   int64
	MoveZRaw   int64
	AimXRaw    int64
	AimZRaw    int64
}

// InputBundle (0x04) carries a GGPO sliding window of redundant athlete inputs.
type InputBundle struct {
	Seq          uint32
	MatchID      uint64
	SessionToken uint64 // Authenticated by relay; scrubbed to 0 before forwarding to opponent.
	SenderSlot   uint8  // Stamped authoritatively by relay on forward.
	AckFrame     uint64 // Highest remote confirmed frame seen by sender.
	Entries      []InputEntry
}

const InputBundleHeaderSize = HeaderSize + 8 + 8 + 2 + 8 // 38 bytes

func (m InputBundle) Encode() ([]byte, error) {
	if len(m.Entries) > MaxInputEntries {
		return nil, ErrTooManyEntries
	}
	buf := make([]byte, InputBundleHeaderSize+len(m.Entries)*InputEntrySize)
	putHeader(buf, MsgInputBundle, 0, m.Seq)
	off := HeaderSize
	binary.LittleEndian.PutUint64(buf[off:off+8], m.MatchID)
	off += 8
	binary.LittleEndian.PutUint64(buf[off:off+8], m.SessionToken)
	off += 8
	buf[off] = m.SenderSlot
	buf[off+1] = uint8(len(m.Entries))
	off += 2
	binary.LittleEndian.PutUint64(buf[off:off+8], m.AckFrame)
	off += 8
	for _, e := range m.Entries {
		binary.LittleEndian.PutUint64(buf[off:off+8], e.Frame)
		buf[off+8] = e.AthleteIdx
		buf[off+9] = e.ShotType
		buf[off+10] = e.Buttons
		buf[off+11] = e.Reserved
		binary.LittleEndian.PutUint64(buf[off+12:off+20], uint64(e.MoveXRaw))
		binary.LittleEndian.PutUint64(buf[off+20:off+28], uint64(e.MoveZRaw))
		binary.LittleEndian.PutUint64(buf[off+28:off+36], uint64(e.AimXRaw))
		binary.LittleEndian.PutUint64(buf[off+36:off+44], uint64(e.AimZRaw))
		off += InputEntrySize
	}
	return buf, nil
}

func DecodeInputBundle(buf []byte) (InputBundle, error) {
	hdr, err := ParseHeader(buf)
	if err != nil {
		return InputBundle{}, err
	}
	if hdr.MsgType != MsgInputBundle {
		return InputBundle{}, ErrInvalidMsgType
	}
	if len(buf) < InputBundleHeaderSize {
		return InputBundle{}, ErrTruncated
	}
	off := HeaderSize
	matchID := binary.LittleEndian.Uint64(buf[off : off+8])
	off += 8
	token := binary.LittleEndian.Uint64(buf[off : off+8])
	off += 8
	senderSlot := buf[off]
	count := int(buf[off+1])
	off += 2
	if count > MaxInputEntries {
		return InputBundle{}, ErrTooManyEntries
	}
	ackFrame := binary.LittleEndian.Uint64(buf[off : off+8])
	off += 8
	expected := InputBundleHeaderSize + count*InputEntrySize
	if len(buf) < expected {
		return InputBundle{}, ErrTruncated
	}
	if len(buf) > expected {
		return InputBundle{}, ErrTrailingBytes
	}
	entries := make([]InputEntry, count)
	for i := 0; i < count; i++ {
		entries[i] = InputEntry{
			Frame:      binary.LittleEndian.Uint64(buf[off : off+8]),
			AthleteIdx: buf[off+8],
			ShotType:   buf[off+9],
			Buttons:    buf[off+10],
			Reserved:   buf[off+11],
			MoveXRaw:   int64(binary.LittleEndian.Uint64(buf[off+12 : off+20])),
			MoveZRaw:   int64(binary.LittleEndian.Uint64(buf[off+20 : off+28])),
			AimXRaw:    int64(binary.LittleEndian.Uint64(buf[off+28 : off+36])),
			AimZRaw:    int64(binary.LittleEndian.Uint64(buf[off+36 : off+44])),
		}
		off += InputEntrySize
	}
	return InputBundle{
		Seq:          hdr.Seq,
		MatchID:      matchID,
		SessionToken: token,
		SenderSlot:   senderSlot,
		AckFrame:     ackFrame,
		Entries:      entries,
	}, nil
}

// ScrubInputBundleForForward returns a copy of a validated raw InputBundle with
// SessionToken zeroed and SenderSlot authoritatively stamped for the opponent.
func ScrubInputBundleForForward(raw []byte, senderSlot uint8) ([]byte, error) {
	if len(raw) < InputBundleHeaderSize {
		return nil, ErrTruncated
	}
	count := int(raw[HeaderSize+17])
	if count > MaxInputEntries {
		return nil, ErrTooManyEntries
	}
	expected := InputBundleHeaderSize + count*InputEntrySize
	if len(raw) != expected {
		return nil, ErrTruncated
	}
	out := make([]byte, len(raw))
	copy(out, raw)
	// Scrub SessionToken (bytes 20..28) so opponent never learns sender's token.
	binary.LittleEndian.PutUint64(out[HeaderSize+8:HeaderSize+16], 0)
	// Authoritatively stamp SenderSlot (byte 28).
	out[HeaderSize+16] = senderSlot
	return out, nil
}

// SyncHash (0x05) reports a peer's deterministic FNV-1a 64-bit hash at ConfirmedFrame.
type SyncHash struct {
	Seq            uint32
	MatchID        uint64
	SessionToken   uint64
	SenderSlot     uint8
	ConfirmedFrame uint64
	StateHash      uint64
}

const SyncHashSize = HeaderSize + 8 + 8 + 4 + 8 + 8 // 48 bytes

func (m SyncHash) Encode() []byte {
	buf := make([]byte, SyncHashSize)
	putHeader(buf, MsgSyncHash, 0, m.Seq)
	binary.LittleEndian.PutUint64(buf[12:20], m.MatchID)
	binary.LittleEndian.PutUint64(buf[20:28], m.SessionToken)
	buf[28] = m.SenderSlot
	binary.LittleEndian.PutUint64(buf[32:40], m.ConfirmedFrame)
	binary.LittleEndian.PutUint64(buf[40:48], m.StateHash)
	return buf
}

func DecodeSyncHash(buf []byte) (SyncHash, error) {
	hdr, err := ParseHeader(buf)
	if err != nil {
		return SyncHash{}, err
	}
	if hdr.MsgType != MsgSyncHash {
		return SyncHash{}, ErrInvalidMsgType
	}
	if len(buf) != SyncHashSize {
		return SyncHash{}, ErrTruncated
	}
	return SyncHash{
		Seq:            hdr.Seq,
		MatchID:        binary.LittleEndian.Uint64(buf[12:20]),
		SessionToken:   binary.LittleEndian.Uint64(buf[20:28]),
		SenderSlot:     buf[28],
		ConfirmedFrame: binary.LittleEndian.Uint64(buf[32:40]),
		StateHash:      binary.LittleEndian.Uint64(buf[40:48]),
	}, nil
}

// DesyncAlert (0x06) is emitted immediately by the relay when Peer 0 and Peer 1
// report disagreeing FNV-1a hashes for the exact same confirmed frame.
type DesyncAlert struct {
	Seq       uint32
	MatchID   uint64
	Frame     uint64
	HashPeer0 uint64
	HashPeer1 uint64
}

const DesyncAlertSize = HeaderSize + 8*4 // 44 bytes

func (m DesyncAlert) Encode() []byte {
	buf := make([]byte, DesyncAlertSize)
	putHeader(buf, MsgDesyncAlert, 0, m.Seq)
	binary.LittleEndian.PutUint64(buf[12:20], m.MatchID)
	binary.LittleEndian.PutUint64(buf[20:28], m.Frame)
	binary.LittleEndian.PutUint64(buf[28:36], m.HashPeer0)
	binary.LittleEndian.PutUint64(buf[36:44], m.HashPeer1)
	return buf
}

func DecodeDesyncAlert(buf []byte) (DesyncAlert, error) {
	hdr, err := ParseHeader(buf)
	if err != nil {
		return DesyncAlert{}, err
	}
	if hdr.MsgType != MsgDesyncAlert {
		return DesyncAlert{}, ErrInvalidMsgType
	}
	if len(buf) != DesyncAlertSize {
		return DesyncAlert{}, ErrTruncated
	}
	return DesyncAlert{
		Seq:       hdr.Seq,
		MatchID:   binary.LittleEndian.Uint64(buf[12:20]),
		Frame:     binary.LittleEndian.Uint64(buf[20:28]),
		HashPeer0: binary.LittleEndian.Uint64(buf[28:36]),
		HashPeer1: binary.LittleEndian.Uint64(buf[36:44]),
	}, nil
}

// PingPong carries RTT probe timestamps for MsgPing (0x07) and MsgPong (0x08).
type PingPong struct {
	Seq          uint32
	IsPong       bool
	MatchID      uint64
	ClientTimeNs int64
	ServerTimeNs int64
}

const PingPongSize = HeaderSize + 8*3 // 36 bytes

func (m PingPong) Encode() []byte {
	buf := make([]byte, PingPongSize)
	msgType := MsgPing
	if m.IsPong {
		msgType = MsgPong
	}
	putHeader(buf, msgType, 0, m.Seq)
	binary.LittleEndian.PutUint64(buf[12:20], m.MatchID)
	binary.LittleEndian.PutUint64(buf[20:28], uint64(m.ClientTimeNs))
	binary.LittleEndian.PutUint64(buf[28:36], uint64(m.ServerTimeNs))
	return buf
}

func DecodePingPong(buf []byte) (PingPong, error) {
	hdr, err := ParseHeader(buf)
	if err != nil {
		return PingPong{}, err
	}
	if hdr.MsgType != MsgPing && hdr.MsgType != MsgPong {
		return PingPong{}, ErrInvalidMsgType
	}
	if len(buf) != PingPongSize {
		return PingPong{}, ErrTruncated
	}
	return PingPong{
		Seq:          hdr.Seq,
		IsPong:       hdr.MsgType == MsgPong,
		MatchID:      binary.LittleEndian.Uint64(buf[12:20]),
		ClientTimeNs: int64(binary.LittleEndian.Uint64(buf[20:28])),
		ServerTimeNs: int64(binary.LittleEndian.Uint64(buf[28:36])),
	}, nil
}

// Leave (0x09) cleanly detaches a client from a queue or active match.
type Leave struct {
	Seq          uint32
	MatchID      uint64
	SessionToken uint64
	Reason       uint8
}

const LeaveSize = HeaderSize + 8 + 8 + 1 // 29 bytes

func (m Leave) Encode() []byte {
	buf := make([]byte, LeaveSize)
	putHeader(buf, MsgLeave, 0, m.Seq)
	binary.LittleEndian.PutUint64(buf[12:20], m.MatchID)
	binary.LittleEndian.PutUint64(buf[20:28], m.SessionToken)
	buf[28] = m.Reason
	return buf
}

func DecodeLeave(buf []byte) (Leave, error) {
	hdr, err := ParseHeader(buf)
	if err != nil {
		return Leave{}, err
	}
	if hdr.MsgType != MsgLeave {
		return Leave{}, ErrInvalidMsgType
	}
	if len(buf) != LeaveSize {
		return Leave{}, ErrTruncated
	}
	return Leave{
		Seq:          hdr.Seq,
		MatchID:      binary.LittleEndian.Uint64(buf[12:20]),
		SessionToken: binary.LittleEndian.Uint64(buf[20:28]),
		Reason:       buf[28],
	}, nil
}
