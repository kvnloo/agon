// SPDX-License-Identifier: AGPL-3.0-or-later

package relay

import (
	"bytes"
	"context"
	"encoding/json"
	"net"
	"net/http"
	"testing"
	"time"

	"github.com/kvnloo/agon/services/agon-relay/pkg/protocol"
	"github.com/kvnloo/agon/services/agon-relay/pkg/ws"
)

func startTestServer(t *testing.T, cfg Config) *Server {
	t.Helper()
	srv := NewServer(cfg)
	if err := srv.Start(context.Background()); err != nil {
		t.Fatalf("Server.Start: %v", err)
	}
	t.Cleanup(func() { _ = srv.Close() })
	return srv
}

func dialUDPPeer(t *testing.T, addr string) *net.UDPConn {
	t.Helper()
	raddr, err := net.ResolveUDPAddr("udp", addr)
	if err != nil {
		t.Fatalf("ResolveUDPAddr: %v", err)
	}
	c, err := net.DialUDP("udp", nil, raddr)
	if err != nil {
		t.Fatalf("DialUDP: %v", err)
	}
	t.Cleanup(func() { _ = c.Close() })
	return c
}

func readUDPType(t *testing.T, c *net.UDPConn, wantType uint8) []byte {
	t.Helper()
	deadline := time.Now().Add(3 * time.Second)
	_ = c.SetReadDeadline(deadline)
	buf := make([]byte, protocol.MaxDatagramBytes)
	for {
		n, err := c.Read(buf)
		if err != nil {
			t.Fatalf("UDP read waiting for msg %#x: %v", wantType, err)
		}
		hdr, err := protocol.ParseHeader(buf[:n])
		if err != nil {
			continue
		}
		if hdr.MsgType == wantType {
			out := make([]byte, n)
			copy(out, buf[:n])
			return out
		}
	}
}

func readWSType(t *testing.T, c *ws.Conn, wantType uint8) []byte {
	t.Helper()
	_ = c.SetReadDeadline(time.Now().Add(3 * time.Second))
	for {
		_, data, err := c.ReadMessage()
		if err != nil {
			t.Fatalf("WS read waiting for msg %#x: %v", wantType, err)
		}
		hdr, err := protocol.ParseHeader(data)
		if err != nil {
			continue
		}
		if hdr.MsgType == wantType {
			return data
		}
	}
}

func TestCrossPlayUDPAndWebSocketNegotiationForwardingAndDesyncAudit(t *testing.T) {
	srv := startTestServer(t, Config{
		UDPAddr:        "127.0.0.1:0",
		HTTPAddr:       "127.0.0.1:0",
		FixedMatchSeed: 20261207,
	})

	// Peer A: 8K 1000 Hz 64-core desktop over UDP.
	udpA := dialUDPPeer(t, srv.UDPAddr())
	// Peer B: 120 Hz 8-core phone / WASM client over WebSocket.
	wsB, err := ws.Dial(srv.WSURL(), 2*time.Second)
	if err != nil {
		t.Fatalf("ws.Dial: %v", err)
	}
	defer wsB.Close()

	joinA := protocol.JoinQueue{
		Seq:             1,
		SportID:         protocol.SportTennisITF,
		SurfaceID:       protocol.SurfaceDefault,
		AthletesPerTeam: 1,
		Hardware: protocol.HardwareProfile{
			ArchID:       protocol.ArchX86_64,
			SimdTier:     protocol.SimdX86Avx512,
			LogicalCores: 64,
		},
		DisplayHz:   1000,
		RoomCode:    protocol.RoomCodeFromString("CROSSPLAY-1"),
		ClientNonce: 0xAAA1,
	}
	// Send duplicate UDP join to prove idempotency (must NOT self-match!).
	if _, err := udpA.Write(joinA.Encode()); err != nil {
		t.Fatalf("udpA write 1: %v", err)
	}
	_ = readUDPType(t, udpA, protocol.MsgQueueAck)
	if _, err := udpA.Write(joinA.Encode()); err != nil {
		t.Fatalf("udpA write 2: %v", err)
	}
	ack2Raw := readUDPType(t, udpA, protocol.MsgQueueAck)
	ack2, err := protocol.DecodeQueueAck(ack2Raw)
	if err != nil || ack2.RecommendedSelfHz != 2000 || ack2.QueueDepth != 1 {
		t.Fatalf("unexpected retry QueueAck: err=%v ack=%+v", err, ack2)
	}

	joinB := protocol.JoinQueue{
		Seq:             1,
		SportID:         protocol.SportTennisITF,
		SurfaceID:       protocol.SurfaceDefault,
		AthletesPerTeam: 1,
		Hardware: protocol.HardwareProfile{
			ArchID:       protocol.ArchWasm32,
			SimdTier:     protocol.SimdWasmSimd128,
			LogicalCores: 8,
		},
		DisplayHz:   120,
		RoomCode:    protocol.RoomCodeFromString("CROSSPLAY-1"),
		ClientNonce: 0xBBB2,
	}
	if err := wsB.WriteBinary(joinB.Encode()); err != nil {
		t.Fatalf("wsB write join: %v", err)
	}

	startA, err := protocol.DecodeMatchStart(readUDPType(t, udpA, protocol.MsgMatchStart))
	if err != nil {
		t.Fatalf("DecodeMatchStart A: %v", err)
	}
	startB, err := protocol.DecodeMatchStart(readWSType(t, wsB, protocol.MsgMatchStart))
	if err != nil {
		t.Fatalf("DecodeMatchStart B: %v", err)
	}

	// Verify cross-hardware `negotiate_match_sim_hz`: 2000 Hz desktop vs 240 Hz phone -> 240 Hz!
	if startA.NegotiatedSimHz != 240 || startB.NegotiatedSimHz != 240 {
		t.Fatalf("NegotiatedSimHz = (%d, %d), want (240, 240)", startA.NegotiatedSimHz, startB.NegotiatedSimHz)
	}
	if startA.PeerARecHz != 2000 || startA.PeerBRecHz != 240 {
		t.Fatalf("Peer rec Hz = (%d, %d), want (2000, 240)", startA.PeerARecHz, startA.PeerBRecHz)
	}
	if startA.MatchID != startB.MatchID || startA.Seed != 20261207 || startB.Seed != 20261207 {
		t.Fatalf("match identity/seed mismatch: A=%+v B=%+v", startA, startB)
	}
	if startA.PeerSlot != 0 || startB.PeerSlot != 1 || startA.LocalMask != 1 || startB.LocalMask != 2 {
		t.Fatalf("slot/mask mismatch: A=(%d,%#x) B=(%d,%#x)", startA.PeerSlot, startA.LocalMask, startB.PeerSlot, startB.LocalMask)
	}

	// Cross-transport InputBundle forwarding: UDP -> WS and WS -> UDP with token scrubbing.
	bundleA := protocol.InputBundle{
		Seq:          10,
		MatchID:      startA.MatchID,
		SessionToken: startA.SessionToken,
		AckFrame:     0,
		Entries: []protocol.InputEntry{
			{Frame: 0, AthleteIdx: 0, MoveXRaw: protocol.FixedFromFloat64(0.75), Buttons: protocol.BtnChargeHeld},
		},
	}
	rawA, _ := bundleA.Encode()
	if _, err := udpA.Write(rawA); err != nil {
		t.Fatalf("udpA send bundle: %v", err)
	}
	recvAtB, err := protocol.DecodeInputBundle(readWSType(t, wsB, protocol.MsgInputBundle))
	if err != nil {
		t.Fatalf("DecodeInputBundle at B: %v", err)
	}
	if recvAtB.SessionToken != 0 || recvAtB.SenderSlot != 0 || len(recvAtB.Entries) != 1 ||
		recvAtB.Entries[0].MoveXRaw != protocol.FixedFromFloat64(0.75) {
		t.Fatalf("UDP->WS bundle corrupt or un-scrubbed: %+v", recvAtB)
	}

	// Test NAT rebinding for Peer A: open a brand new UDP socket using startA.SessionToken!
	udpARebound := dialUDPPeer(t, srv.UDPAddr())
	bundleA2 := protocol.InputBundle{
		Seq:          11,
		MatchID:      startA.MatchID,
		SessionToken: startA.SessionToken,
		Entries:      []protocol.InputEntry{{Frame: 1, AthleteIdx: 0, MoveZRaw: protocol.FixedFromFloat64(-0.5)}},
	}
	rawA2, _ := bundleA2.Encode()
	if _, err := udpARebound.Write(rawA2); err != nil {
		t.Fatalf("udpARebound send: %v", err)
	}
	_ = readWSType(t, wsB, protocol.MsgInputBundle)

	// Now WS B sends back -> must arrive on udpARebound (NAT rebind worked)!
	bundleB := protocol.InputBundle{
		Seq:          20,
		MatchID:      startB.MatchID,
		SessionToken: startB.SessionToken,
		Entries:      []protocol.InputEntry{{Frame: 0, AthleteIdx: 1, MoveXRaw: protocol.FixedFromFloat64(-0.75)}},
	}
	rawB, _ := bundleB.Encode()
	if err := wsB.WriteBinary(rawB); err != nil {
		t.Fatalf("wsB send bundle: %v", err)
	}
	recvAtA, err := protocol.DecodeInputBundle(readUDPType(t, udpARebound, protocol.MsgInputBundle))
	if err != nil {
		t.Fatalf("DecodeInputBundle at rebound A: %v", err)
	}
	if recvAtA.SessionToken != 0 || recvAtA.SenderSlot != 1 || recvAtA.Entries[0].AthleteIdx != 1 {
		t.Fatalf("WS->UDP rebound bundle mismatch: %+v", recvAtA)
	}

	// Live FNV-1a Desync Auditor: matching checkpoint increments verified_checkpoints.
	hGood := uint64(0x321761abbcf7d082)
	_, _ = udpARebound.Write((protocol.SyncHash{
		Seq: 30, MatchID: startA.MatchID, SessionToken: startA.SessionToken, ConfirmedFrame: 100, StateHash: hGood,
	}).Encode())
	_ = wsB.WriteBinary((protocol.SyncHash{
		Seq: 30, MatchID: startB.MatchID, SessionToken: startB.SessionToken, ConfirmedFrame: 100, StateHash: hGood,
	}).Encode())
	_ = readWSType(t, wsB, protocol.MsgSyncHash)
	_ = readUDPType(t, udpARebound, protocol.MsgSyncHash)

	// Sabotage control: 1-bit hash mismatch at frame 200 MUST emit MsgDesyncAlert to both peers!
	_, _ = udpARebound.Write((protocol.SyncHash{
		Seq: 31, MatchID: startA.MatchID, SessionToken: startA.SessionToken, ConfirmedFrame: 200, StateHash: hGood,
	}).Encode())
	_ = wsB.WriteBinary((protocol.SyncHash{
		Seq: 31, MatchID: startB.MatchID, SessionToken: startB.SessionToken, ConfirmedFrame: 200, StateHash: hGood ^ 1,
	}).Encode())

	alertA, err := protocol.DecodeDesyncAlert(readUDPType(t, udpARebound, protocol.MsgDesyncAlert))
	if err != nil {
		t.Fatalf("DecodeDesyncAlert A: %v", err)
	}
	alertB, err := protocol.DecodeDesyncAlert(readWSType(t, wsB, protocol.MsgDesyncAlert))
	if err != nil {
		t.Fatalf("DecodeDesyncAlert B: %v", err)
	}
	if alertA.Frame != 200 || alertA.HashPeer0 != hGood || alertA.HashPeer1 != (hGood^1) || alertB.Frame != 200 {
		t.Fatalf("DesyncAlert mismatch: A=%+v B=%+v", alertA, alertB)
	}

	health := srv.Health()
	if health.VerifiedCheckpoints != 1 || health.Desyncs != 1 || health.TotalMatches != 1 {
		t.Fatalf("unexpected health counters: %+v", health)
	}
}

func TestHTTPEndpointsHealthzNegotiateAndMatches(t *testing.T) {
	srv := startTestServer(t, Config{
		UDPAddr:  "127.0.0.1:0",
		HTTPAddr: "127.0.0.1:0",
	})
	base := "http://" + srv.HTTPAddr()

	// 1. GET /healthz
	resp, err := http.Get(base + "/healthz")
	if err != nil || resp.StatusCode != http.StatusOK {
		t.Fatalf("GET /healthz failed: err=%v resp=%v", err, resp)
	}
	var health HealthSnapshot
	_ = json.NewDecoder(resp.Body).Decode(&health)
	_ = resp.Body.Close()
	if health.Status != "ok" || health.UDPAddr == "" || health.WSURL == "" {
		t.Fatalf("unexpected /healthz body: %+v", health)
	}

	// 2. POST /v1/negotiate (8K 1000Hz vs 120Hz phone -> 240Hz; 2x 1000Hz rigs -> 2000Hz)
	reqBody, _ := json.Marshal(NegotiateRequest{
		PeerA: protocol.PeerCapability{
			Hardware:  protocol.HardwareProfile{ArchID: protocol.ArchX86_64, LogicalCores: 64},
			DisplayHz: 1000,
		},
		PeerB: protocol.PeerCapability{
			Hardware:  protocol.HardwareProfile{ArchID: protocol.ArchAArch64, LogicalCores: 16},
			DisplayHz: 1000,
		},
	})
	resp, err = http.Post(base+"/v1/negotiate", "application/json", bytes.NewReader(reqBody))
	if err != nil || resp.StatusCode != http.StatusOK {
		t.Fatalf("POST /v1/negotiate failed: err=%v", err)
	}
	var neg NegotiateResponse
	_ = json.NewDecoder(resp.Body).Decode(&neg)
	_ = resp.Body.Close()
	if neg.NegotiatedSimHz != 2000 || neg.RollbackWindow != 64 {
		t.Fatalf("unexpected negotiate response: %+v", neg)
	}

	// 3. GET /v1/matches
	resp, err = http.Get(base + "/v1/matches")
	if err != nil || resp.StatusCode != http.StatusOK {
		t.Fatalf("GET /v1/matches failed: err=%v", err)
	}
	_ = resp.Body.Close()
}

func TestNetemFaultInjectionDropsAndDelays(t *testing.T) {
	srv := startTestServer(t, Config{
		UDPAddr:  "127.0.0.1:0",
		HTTPAddr: "127.0.0.1:0",
		Fault: FaultProfile{
			DropPct:     20,
			MaxJitterMs: 8,
			Seed:        1337,
		},
	})

	udpA := dialUDPPeer(t, srv.UDPAddr())
	udpB := dialUDPPeer(t, srv.UDPAddr())

	join := protocol.JoinQueue{
		Seq: 1, SportID: protocol.SportTennisITF, SurfaceID: protocol.SurfaceDefault,
		AthletesPerTeam: 1, Hardware: protocol.HardwareProfile{LogicalCores: 8}, DisplayHz: 120,
	}
	join.ClientNonce = 1
	_, _ = udpA.Write(join.Encode())
	join.ClientNonce = 2
	_, _ = udpB.Write(join.Encode())

	startA, _ := protocol.DecodeMatchStart(readUDPType(t, udpA, protocol.MsgMatchStart))
	_ = readUDPType(t, udpB, protocol.MsgMatchStart)

	for i := 0; i < 40; i++ {
		raw, _ := (protocol.InputBundle{
			Seq: uint32(i + 1), MatchID: startA.MatchID, SessionToken: startA.SessionToken,
			Entries: []protocol.InputEntry{{Frame: uint64(i), AthleteIdx: 0}},
		}).Encode()
		_, _ = udpA.Write(raw)
	}

	time.Sleep(60 * time.Millisecond)
	h := srv.Health()
	if h.DroppedBundles == 0 || h.ForwardedBundles == 0 {
		t.Fatalf("expected both drops and delayed deliveries under 20%% netem, got %+v", h)
	}
}

func TestRoomCodeIsolationPingPongAndUnauthorizedRejection(t *testing.T) {
	srv := startTestServer(t, Config{
		UDPAddr:  "127.0.0.1:0",
		HTTPAddr: "127.0.0.1:0",
	})

	wsA, err := ws.Dial(srv.WSURL(), 2*time.Second)
	if err != nil {
		t.Fatalf("ws.Dial A: %v", err)
	}
	defer wsA.Close()
	wsB, err := ws.Dial(srv.WSURL(), 2*time.Second)
	if err != nil {
		t.Fatalf("ws.Dial B: %v", err)
	}
	defer wsB.Close()
	wsC, err := ws.Dial(srv.WSURL(), 2*time.Second)
	if err != nil {
		t.Fatalf("ws.Dial C: %v", err)
	}
	defer wsC.Close()

	// Ping/Pong RTT probe works before matchmaking.
	_ = wsA.WriteBinary((protocol.PingPong{Seq: 1, ClientTimeNs: 987654321}).Encode())
	pong, err := protocol.DecodePingPong(readWSType(t, wsA, protocol.MsgPong))
	if err != nil || !pong.IsPong || pong.ClientTimeNs != 987654321 || pong.ServerTimeNs == 0 {
		t.Fatalf("unexpected pong: err=%v pong=%+v", err, pong)
	}

	// Room ALPHA and Room BETA must NOT cross-pair!
	jA := protocol.JoinQueue{
		Seq: 2, SportID: protocol.SportPadelFIP, SurfaceID: protocol.SurfaceDefault,
		AthletesPerTeam: 2, Hardware: protocol.HardwareProfile{LogicalCores: 8}, DisplayHz: 240,
		RoomCode: protocol.RoomCodeFromString("ALPHA"), ClientNonce: 10,
	}
	jB := jA
	jB.RoomCode = protocol.RoomCodeFromString("BETA")
	jB.ClientNonce = 20
	jC := jA
	jC.ClientNonce = 30

	_ = wsA.WriteBinary(jA.Encode())
	_ = readWSType(t, wsA, protocol.MsgQueueAck)
	_ = wsB.WriteBinary(jB.Encode())
	_ = readWSType(t, wsB, protocol.MsgQueueAck)

	if h := srv.Health(); h.QueuedPeers != 2 || h.ActiveMatches != 0 {
		t.Fatalf("distinct rooms must not pair: %+v", h)
	}

	// wsC joins ALPHA -> pairs exclusively with wsA!
	_ = wsC.WriteBinary(jC.Encode())
	startA, _ := protocol.DecodeMatchStart(readWSType(t, wsA, protocol.MsgMatchStart))
	startC, _ := protocol.DecodeMatchStart(readWSType(t, wsC, protocol.MsgMatchStart))
	if startA.MatchID != startC.MatchID || startA.NegotiatedSimHz != 480 || startA.LocalMask != 0x3 || startC.LocalMask != 0xC {
		t.Fatalf("ALPHA WS<->WS pair mismatch: A=%+v C=%+v", startA, startC)
	}

	// Spoofed SessionToken must be silently dropped (0 forwarded bundles).
	spoof, _ := (protocol.InputBundle{
		Seq: 9, MatchID: startA.MatchID, SessionToken: startA.SessionToken ^ 0xFF,
		Entries: []protocol.InputEntry{{Frame: 0, AthleteIdx: 0}},
	}).Encode()
	_ = wsA.WriteBinary(spoof)
	time.Sleep(20 * time.Millisecond)
	if h := srv.Health(); h.ForwardedBundles != 0 {
		t.Fatalf("spoofed token should not forward, got %+v", h)
	}

	// Leave from wsA notifies wsC and deactivates match.
	_ = wsA.WriteBinary((protocol.Leave{Seq: 10, MatchID: startA.MatchID, SessionToken: startA.SessionToken, Reason: 3}).Encode())
	lv, err := protocol.DecodeLeave(readWSType(t, wsC, protocol.MsgLeave))
	if err != nil || lv.Reason != 3 || lv.SessionToken != 0 {
		t.Fatalf("expected scrubbed Leave notification, got err=%v lv=%+v", err, lv)
	}
	if h := srv.Health(); h.ActiveMatches != 0 {
		t.Fatalf("match should be inactive after Leave: %+v", h)
	}
}

func TestBrowserCORSPreflightAndHeaders(t *testing.T) {
	srv := startTestServer(t, Config{
		UDPAddr:  "127.0.0.1:0",
		HTTPAddr: "127.0.0.1:0",
	})
	base := "http://" + srv.HTTPAddr()

	req, _ := http.NewRequest(http.MethodOptions, base+"/v1/negotiate", nil)
	resp, err := http.DefaultClient.Do(req)
	if err != nil {
		t.Fatalf("OPTIONS /v1/negotiate: %v", err)
	}
	_ = resp.Body.Close()
	if resp.StatusCode != http.StatusNoContent {
		t.Fatalf("OPTIONS status = %d, want 204", resp.StatusCode)
	}
	if got := resp.Header.Get("Access-Control-Allow-Origin"); got != "*" {
		t.Fatalf("CORS Allow-Origin = %q, want *", got)
	}

	hz, err := http.Get(base + "/healthz")
	if err != nil {
		t.Fatalf("GET /healthz: %v", err)
	}
	_ = hz.Body.Close()
	if got := hz.Header.Get("Access-Control-Allow-Origin"); got != "*" {
		t.Fatalf("/healthz CORS Allow-Origin = %q, want *", got)
	}
}
