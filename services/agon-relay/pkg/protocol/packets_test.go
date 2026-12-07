// SPDX-License-Identifier: AGPL-3.0-or-later

package protocol

import (
	"errors"
	"testing"
)

func TestAllPacketRoundTrips(t *testing.T) {
	join := JoinQueue{
		Seq:             7,
		SportID:         SportPadelFIP,
		SurfaceID:       SurfaceDefault,
		AthletesPerTeam: 2,
		Hardware: HardwareProfile{
			ArchID:           ArchAArch64,
			SimdTier:         SimdArmNeonDotProd,
			Accelerator:      AccelAppleMetal,
			UnifiedMemory:    true,
			LogicalCores:     18,
			CacheLineBytes:   128,
			PreferredSoaTile: 32,
		},
		DisplayHz:   240,
		RoomCode:    RoomCodeFromString("COURT-42"),
		ClientNonce: 0xDEAD_BEEF_CAFE_1234,
	}
	gotJoin, err := DecodeJoinQueue(join.Encode())
	if err != nil {
		t.Fatalf("DecodeJoinQueue: %v", err)
	}
	if gotJoin != join || RoomCodeString(gotJoin.RoomCode) != "COURT-42" {
		t.Fatalf("JoinQueue mismatch: got %+v want %+v", gotJoin, join)
	}

	ack := QueueAck{Seq: 2, TicketID: 99, RecommendedSelfHz: 480, QueueDepth: 1}
	gotAck, err := DecodeQueueAck(ack.Encode())
	if err != nil || gotAck != ack {
		t.Fatalf("QueueAck roundtrip failed: err=%v got=%+v", err, gotAck)
	}

	start := MatchStart{
		Seq:              3,
		MatchID:          101,
		SessionToken:     0x1122334455667788,
		Seed:             0x9988776655443322,
		SportID:          SportTennisITF,
		SurfaceID:        SurfaceDefault,
		AthletesPerTeam:  1,
		PeerSlot:         1,
		LocalMask:        2,
		RemoteMask:       1,
		NegotiatedSimHz:  240,
		PeerARecHz:       2000,
		PeerBRecHz:       240,
		RollbackWindow:   32,
		InputDelayFrames: 0,
		LaunchBall:       DefaultLaunchBall(SportTennisITF),
	}
	gotStart, err := DecodeMatchStart(start.Encode())
	if err != nil || gotStart != start {
		t.Fatalf("MatchStart roundtrip failed: err=%v got=%+v", err, gotStart)
	}

	bundle := InputBundle{
		Seq:          42,
		MatchID:      101,
		SessionToken: 0xAABBCCDDEEFF0011,
		SenderSlot:   0,
		AckFrame:     40,
		Entries: []InputEntry{
			{
				Frame:      41,
				AthleteIdx: 0,
				ShotType:   1,
				Buttons:    BtnChargeHeld | BtnStrikePressed,
				MoveXRaw:   FixedFromFloat64(0.85),
				MoveZRaw:   FixedFromFloat64(-0.90),
				AimXRaw:    FixedFromFloat64(1.0),
				AimZRaw:    FixedFromFloat64(0.45),
			},
			{
				Frame:      42,
				AthleteIdx: 0,
				ShotType:   3,
				Buttons:    BtnDivePressed,
				MoveXRaw:   FixedFromFloat64(-0.35),
				MoveZRaw:   FixedFromFloat64(0.40),
				AimXRaw:    FixedFromFloat64(-1.0),
				AimZRaw:    FixedFromFloat64(-0.45),
			},
		},
	}
	rawBundle, err := bundle.Encode()
	if err != nil {
		t.Fatalf("InputBundle.Encode: %v", err)
	}
	gotBundle, err := DecodeInputBundle(rawBundle)
	if err != nil {
		t.Fatalf("DecodeInputBundle: %v", err)
	}
	if gotBundle.MatchID != bundle.MatchID || gotBundle.SessionToken != bundle.SessionToken ||
		len(gotBundle.Entries) != 2 || gotBundle.Entries[0] != bundle.Entries[0] ||
		gotBundle.Entries[1] != bundle.Entries[1] {
		t.Fatalf("InputBundle mismatch: got %+v", gotBundle)
	}

	scrubbed, err := ScrubInputBundleForForward(rawBundle, 1)
	if err != nil {
		t.Fatalf("ScrubInputBundleForForward: %v", err)
	}
	gotScrubbed, err := DecodeInputBundle(scrubbed)
	if err != nil {
		t.Fatalf("DecodeInputBundle(scrubbed): %v", err)
	}
	if gotScrubbed.SessionToken != 0 || gotScrubbed.SenderSlot != 1 {
		t.Fatalf("scrub failed: token=%x slot=%d", gotScrubbed.SessionToken, gotScrubbed.SenderSlot)
	}

	syncMsg := SyncHash{
		Seq:            55,
		MatchID:        101,
		SessionToken:   0x77,
		SenderSlot:     0,
		ConfirmedFrame: 500,
		StateHash:      0x321761abbcf7d082,
	}
	gotSync, err := DecodeSyncHash(syncMsg.Encode())
	if err != nil || gotSync != syncMsg {
		t.Fatalf("SyncHash roundtrip failed: err=%v got=%+v", err, gotSync)
	}

	alert := DesyncAlert{
		Seq:       56,
		MatchID:   101,
		Frame:     500,
		HashPeer0: 0x1111,
		HashPeer1: 0x2222,
	}
	gotAlert, err := DecodeDesyncAlert(alert.Encode())
	if err != nil || gotAlert != alert {
		t.Fatalf("DesyncAlert roundtrip failed: err=%v got=%+v", err, gotAlert)
	}

	ping := PingPong{Seq: 57, IsPong: false, MatchID: 101, ClientTimeNs: 123456, ServerTimeNs: 0}
	gotPing, err := DecodePingPong(ping.Encode())
	if err != nil || gotPing != ping {
		t.Fatalf("Ping roundtrip failed: err=%v got=%+v", err, gotPing)
	}

	leave := Leave{Seq: 58, MatchID: 101, SessionToken: 0x42, Reason: 1}
	gotLeave, err := DecodeLeave(leave.Encode())
	if err != nil || gotLeave != leave {
		t.Fatalf("Leave roundtrip failed: err=%v got=%+v", err, gotLeave)
	}
}

func TestMalformedPacketRejections(t *testing.T) {
	if _, err := ParseHeader([]byte("AGN")); !errors.Is(err, ErrTruncated) {
		t.Fatalf("expected ErrTruncated, got %v", err)
	}
	if _, err := ParseHeader([]byte("NOPE12345678")); !errors.Is(err, ErrBadMagic) {
		t.Fatalf("expected ErrBadMagic, got %v", err)
	}
	badVer := []byte{'A', 'G', 'N', '1', 99, MsgJoinQueue, 0, 0, 0, 0, 0, 0}
	if _, err := ParseHeader(badVer); !errors.Is(err, ErrBadVersion) {
		t.Fatalf("expected ErrBadVersion, got %v", err)
	}
	badSport := (JoinQueue{SportID: 99, AthletesPerTeam: 1}).Encode()
	if _, err := DecodeJoinQueue(badSport); !errors.Is(err, ErrInvalidSport) {
		t.Fatalf("expected ErrInvalidSport, got %v", err)
	}
	badRoster := (JoinQueue{SportID: 0, AthletesPerTeam: 12}).Encode()
	if _, err := DecodeJoinQueue(badRoster); !errors.Is(err, ErrInvalidRoster) {
		t.Fatalf("expected ErrInvalidRoster, got %v", err)
	}
	tooMany := InputBundle{Entries: make([]InputEntry, MaxInputEntries+1)}
	if _, err := tooMany.Encode(); !errors.Is(err, ErrTooManyEntries) {
		t.Fatalf("expected ErrTooManyEntries, got %v", err)
	}
}
