// SPDX-License-Identifier: AGPL-3.0-or-later
//
// Agon Lightweight Go GGPO UDP + WebSocket Cross-Play Relay & Matchmaker Server.
//
// Bridges Native (UDP) <-> Native (UDP), Browser/WASM (WebSocket) <-> Browser/WASM,
// and Native (UDP) <-> Browser/WASM (WebSocket) peers over the identical AGN1 binary
// wire protocol while negotiating canonical `sim_hz` via `NegotiateMatchSimHz` and
// running a live FNV-1a 64-bit Desync Auditor.

package relay

import (
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"net"
	"net/http"
	"sort"
	"sync"
	"sync/atomic"
	"time"

	"github.com/kvnloo/agon/services/agon-relay/pkg/protocol"
	"github.com/kvnloo/agon/services/agon-relay/pkg/ws"
)

// Config configures the Agon GGPO relay server.
type Config struct {
	UDPAddr          string       // e.g. "127.0.0.1:0" or ":7777"
	HTTPAddr         string       // e.g. "127.0.0.1:0" or ":8080"
	InputDelayFrames uint16       // Default 0 (pure GGPO rollback)
	FixedMatchSeed   uint64       // Optional deterministic world seed override for tests (0 = random)
	Fault            FaultProfile // Optional deterministic jitter/drop fault injector
}

// HealthSnapshot is returned by `GET /healthz`.
type HealthSnapshot struct {
	Status              string `json:"status"`
	UDPAddr             string `json:"udp_addr"`
	HTTPAddr            string `json:"http_addr"`
	WSURL               string `json:"ws_url"`
	QueuedPeers         int    `json:"queued_peers"`
	ActiveMatches       int    `json:"active_matches"`
	TotalMatches        uint64 `json:"total_matches"`
	ForwardedBundles    uint64 `json:"forwarded_bundles"`
	DroppedBundles      uint64 `json:"dropped_bundles"`
	VerifiedCheckpoints uint64 `json:"verified_checkpoints"`
	Desyncs             uint64 `json:"desyncs"`
	NetemDropPct        int    `json:"netem_drop_pct"`
	NetemMaxJitterMs    int    `json:"netem_max_jitter_ms"`
}

// NegotiateRequest is the JSON payload for `POST /v1/negotiate`.
type NegotiateRequest struct {
	PeerA protocol.PeerCapability `json:"peer_a"`
	PeerB protocol.PeerCapability `json:"peer_b"`
}

// NegotiateResponse is returned by `POST /v1/negotiate`.
type NegotiateResponse struct {
	NegotiatedSimHz    uint32 `json:"negotiated_sim_hz"`
	PeerARecommendedHz uint32 `json:"peer_a_recommended_hz"`
	PeerBRecommendedHz uint32 `json:"peer_b_recommended_hz"`
	RollbackWindow     uint16 `json:"rollback_window"`
}

// Server owns the UDP listener, HTTP/WebSocket listener, matchmaker queues,
// and active cross-play match table.
type Server struct {
	cfg   Config
	netem *netemEngine

	udpConn    *net.UDPConn
	httpLn     net.Listener
	httpServer *http.Server

	ctx    context.Context
	cancel context.CancelFunc
	wg     sync.WaitGroup

	mu          sync.Mutex
	nextTicket  uint64
	nextMatchID uint64
	queues      map[queueKey][]*queuedPeer
	matches     map[uint64]*Match
	wsConns     map[*ws.Conn]struct{}

	totalMatches        atomic.Uint64
	forwardedBundles    atomic.Uint64
	droppedBundles      atomic.Uint64
	verifiedCheckpoints atomic.Uint64
	desyncs             atomic.Uint64
	serverSeq           atomic.Uint32
}

// NewServer constructs a relay server with the supplied Config.
func NewServer(cfg Config) *Server {
	if cfg.UDPAddr == "" {
		cfg.UDPAddr = "127.0.0.1:0"
	}
	if cfg.HTTPAddr == "" {
		cfg.HTTPAddr = "127.0.0.1:0"
	}
	return &Server{
		cfg:     cfg,
		netem:   newNetemEngine(cfg.Fault),
		queues:  make(map[queueKey][]*queuedPeer),
		matches: make(map[uint64]*Match),
		wsConns: make(map[*ws.Conn]struct{}),
	}
}

// Start binds UDP and HTTP/WebSocket sockets and begins serving requests.
func (s *Server) Start(parentCtx context.Context) error {
	udpAddr, err := net.ResolveUDPAddr("udp", s.cfg.UDPAddr)
	if err != nil {
		return fmt.Errorf("agon-relay: resolve udp addr: %w", err)
	}
	udpConn, err := net.ListenUDP("udp", udpAddr)
	if err != nil {
		return fmt.Errorf("agon-relay: listen udp: %w", err)
	}

	httpLn, err := net.Listen("tcp", s.cfg.HTTPAddr)
	if err != nil {
		_ = udpConn.Close()
		return fmt.Errorf("agon-relay: listen http: %w", err)
	}

	s.udpConn = udpConn
	s.httpLn = httpLn
	s.ctx, s.cancel = context.WithCancel(parentCtx)

	mux := http.NewServeMux()
	mux.HandleFunc("/ws", s.handleWebSocket)
	mux.HandleFunc("/healthz", s.handleHealthz)
	mux.HandleFunc("/v1/negotiate", s.handleNegotiate)
	mux.HandleFunc("/v1/matches", s.handleMatches)

	s.httpServer = &http.Server{
		Handler:           mux,
		ReadHeaderTimeout: 5 * time.Second,
	}

	s.wg.Add(2)
	go s.serveUDP()
	go func() {
		defer s.wg.Done()
		_ = s.httpServer.Serve(s.httpLn)
	}()

	return nil
}

// UDPAddr returns the bound UDP listener address (e.g. "127.0.0.1:54321").
func (s *Server) UDPAddr() string {
	if s.udpConn == nil {
		return ""
	}
	return s.udpConn.LocalAddr().String()
}

// HTTPAddr returns the bound HTTP/WS listener address.
func (s *Server) HTTPAddr() string {
	if s.httpLn == nil {
		return ""
	}
	return s.httpLn.Addr().String()
}

// WSURL returns the WebSocket endpoint URL for this server.
func (s *Server) WSURL() string {
	if s.httpLn == nil {
		return ""
	}
	return "ws://" + s.httpLn.Addr().String() + "/ws"
}

// Close shuts down UDP, HTTP, active WebSocket connections, and pending netem timers cleanly.
func (s *Server) Close() error {
	if s.cancel != nil {
		s.cancel()
	}
	if s.udpConn != nil {
		_ = s.udpConn.Close()
	}
	if s.httpServer != nil {
		ctx, cancel := context.WithTimeout(context.Background(), 2*time.Second)
		_ = s.httpServer.Shutdown(ctx)
		cancel()
	}
	s.mu.Lock()
	for c := range s.wsConns {
		_ = c.Close()
	}
	s.wsConns = make(map[*ws.Conn]struct{})
	s.mu.Unlock()
	s.wg.Wait()
	return nil
}

// Health returns a consistent observability snapshot of relay state.
func (s *Server) Health() HealthSnapshot {
	s.mu.Lock()
	queued := 0
	for _, q := range s.queues {
		queued += len(q)
	}
	active := 0
	for _, m := range s.matches {
		m.mu.Lock()
		if m.Active {
			active++
		}
		m.mu.Unlock()
	}
	s.mu.Unlock()

	return HealthSnapshot{
		Status:              "ok",
		UDPAddr:             s.UDPAddr(),
		HTTPAddr:            s.HTTPAddr(),
		WSURL:               s.WSURL(),
		QueuedPeers:         queued,
		ActiveMatches:       active,
		TotalMatches:        s.totalMatches.Load(),
		ForwardedBundles:    s.forwardedBundles.Load(),
		DroppedBundles:      s.droppedBundles.Load(),
		VerifiedCheckpoints: s.verifiedCheckpoints.Load(),
		Desyncs:             s.desyncs.Load(),
		NetemDropPct:        s.cfg.Fault.DropPct,
		NetemMaxJitterMs:    s.cfg.Fault.MaxJitterMs,
	}
}

// MatchSummaries returns summaries of all known matches ordered by MatchID ascending.
func (s *Server) MatchSummaries() []MatchSummary {
	s.mu.Lock()
	ms := make([]*Match, 0, len(s.matches))
	for _, m := range s.matches {
		ms = append(ms, m)
	}
	s.mu.Unlock()

	out := make([]MatchSummary, len(ms))
	for i, m := range ms {
		out[i] = m.Summary()
	}
	sort.Slice(out, func(i, j int) bool { return out[i].MatchID < out[j].MatchID })
	return out
}

func (s *Server) serveUDP() {
	defer s.wg.Done()
	buf := make([]byte, protocol.MaxDatagramBytes)
	for {
		n, remoteAddr, err := s.udpConn.ReadFromUDP(buf)
		if err != nil {
			if s.ctx.Err() != nil || errors.Is(err, net.ErrClosed) {
				return
			}
			continue
		}
		if n < protocol.HeaderSize {
			continue
		}
		pkt := make([]byte, n)
		copy(pkt, buf[:n])
		addrCopy := *remoteAddr
		endpointID := "udp:" + addrCopy.String()
		sendFn := func(payload []byte) error {
			_, werr := s.udpConn.WriteToUDP(payload, &addrCopy)
			return werr
		}
		s.handlePacket(endpointID, TransportUDP, sendFn, pkt)
	}
}

func (s *Server) handleWebSocket(w http.ResponseWriter, r *http.Request) {
	conn, err := ws.Upgrade(w, r)
	if err != nil {
		return
	}
	s.mu.Lock()
	s.wsConns[conn] = struct{}{}
	s.mu.Unlock()

	endpointID := fmt.Sprintf("ws:%s#%p", conn.RemoteAddr().String(), conn)
	sendFn := func(payload []byte) error {
		return conn.WriteBinary(payload)
	}

	defer func() {
		s.removeQueuedEndpoint(endpointID)
		s.mu.Lock()
		delete(s.wsConns, conn)
		s.mu.Unlock()
		_ = conn.Close()
	}()

	for {
		op, payload, err := conn.ReadMessage()
		if err != nil {
			return
		}
		if op != ws.OpBinary || len(payload) < protocol.HeaderSize {
			continue
		}
		s.handlePacket(endpointID, TransportWS, sendFn, payload)
	}
}

func (s *Server) handlePacket(
	endpointID string,
	transport TransportKind,
	sendFn func([]byte) error,
	raw []byte,
) {
	hdr, err := protocol.ParseHeader(raw)
	if err != nil {
		return
	}

	switch hdr.MsgType {
	case protocol.MsgJoinQueue:
		req, err := protocol.DecodeJoinQueue(raw)
		if err != nil {
			return
		}
		s.handleJoinQueue(endpointID, transport, sendFn, req)

	case protocol.MsgInputBundle:
		s.handleInputBundle(endpointID, transport, sendFn, raw)

	case protocol.MsgSyncHash:
		msg, err := protocol.DecodeSyncHash(raw)
		if err != nil {
			return
		}
		s.handleSyncHash(endpointID, transport, sendFn, msg)

	case protocol.MsgPing:
		ping, err := protocol.DecodePingPong(raw)
		if err != nil {
			return
		}
		pong := protocol.PingPong{
			Seq:          s.serverSeq.Add(1),
			IsPong:       true,
			MatchID:      ping.MatchID,
			ClientTimeNs: ping.ClientTimeNs,
			ServerTimeNs: time.Now().UnixNano(),
		}
		_ = sendFn(pong.Encode())

	case protocol.MsgLeave:
		leave, err := protocol.DecodeLeave(raw)
		if err != nil {
			return
		}
		s.handleLeave(endpointID, leave)
	}
}

func (s *Server) handleJoinQueue(
	endpointID string,
	transport TransportKind,
	sendFn func([]byte) error,
	req protocol.JoinQueue,
) {
	key := queueKey{
		sportID:         req.SportID,
		surfaceID:       req.SurfaceID,
		athletesPerTeam: req.AthletesPerTeam,
		roomCode:        req.RoomCode,
	}
	recHz := req.Hardware.RecommendedSimHz(req.DisplayHz)

	s.mu.Lock()
	q := s.queues[key]

	// Idempotent retry dedup: never pair a retrying UDP peer with itself!
	for _, existing := range q {
		if existing.endpointID == endpointID || (req.ClientNonce != 0 && existing.join.ClientNonce == req.ClientNonce) {
			existing.endpointID = endpointID
			existing.transport = transport
			existing.sendFn = sendFn
			existing.join = req
			existing.recHz = recHz
			ack := protocol.QueueAck{
				Seq:               s.serverSeq.Add(1),
				TicketID:          existing.ticketID,
				RecommendedSelfHz: recHz,
				QueueDepth:        uint32(len(q)),
			}
			s.mu.Unlock()
			_ = sendFn(ack.Encode())
			return
		}
	}

	s.nextTicket++
	incoming := &queuedPeer{
		ticketID:   s.nextTicket,
		endpointID: endpointID,
		transport:  transport,
		sendFn:     sendFn,
		join:       req,
		recHz:      recHz,
		enqueuedAt: time.Now(),
	}

	if len(q) == 0 {
		s.queues[key] = append(q, incoming)
		ack := protocol.QueueAck{
			Seq:               s.serverSeq.Add(1),
			TicketID:          incoming.ticketID,
			RecommendedSelfHz: recHz,
			QueueDepth:        1,
		}
		s.mu.Unlock()
		_ = sendFn(ack.Encode())
		return
	}

	// Pop oldest waiting peer and form a cross-play match!
	peerA := q[0]
	if len(q) == 1 {
		delete(s.queues, key)
	} else {
		s.queues[key] = q[1:]
	}
	peerB := incoming

	s.nextMatchID++
	matchID := s.nextMatchID
	seed := s.cfg.FixedMatchSeed
	if seed == 0 {
		seed = randomUint64()
	}

	negotiatedHz := protocol.NegotiateMatchSimHz(
		peerA.join.Hardware, peerA.join.DisplayHz,
		peerB.join.Hardware, peerB.join.DisplayHz,
	)
	rollbackWin := protocol.RecommendedRollbackWindow(negotiatedHz)
	mask0, mask1 := protocol.TeamMasks(req.AthletesPerTeam)
	token0 := randomUint64()
	token1 := randomUint64()
	launchBall := protocol.DefaultLaunchBall(req.SportID)

	match := &Match{
		ID:               matchID,
		Seed:             seed,
		SportID:          req.SportID,
		SurfaceID:        req.SurfaceID,
		AthletesPerTeam:  req.AthletesPerTeam,
		RoomCode:         protocol.RoomCodeString(req.RoomCode),
		NegotiatedSimHz:  negotiatedHz,
		RollbackWindow:   rollbackWin,
		InputDelayFrames: s.cfg.InputDelayFrames,
		LaunchBall:       launchBall,
		CreatedAt:        time.Now(),
		Active:           true,
		Peers: [2]peerSlotState{
			{
				slot:         0,
				sessionToken: token0,
				endpointID:   peerA.endpointID,
				transport:    peerA.transport,
				hardware:     peerA.join.Hardware,
				displayHz:    peerA.join.DisplayHz,
				recHz:        peerA.recHz,
				sendFn:       peerA.sendFn,
			},
			{
				slot:         1,
				sessionToken: token1,
				endpointID:   peerB.endpointID,
				transport:    peerB.transport,
				hardware:     peerB.join.Hardware,
				displayHz:    peerB.join.DisplayHz,
				recHz:        peerB.recHz,
				sendFn:       peerB.sendFn,
			},
		},
	}
	s.matches[matchID] = match
	s.totalMatches.Add(1)
	s.mu.Unlock()

	startA := protocol.MatchStart{
		Seq:              s.serverSeq.Add(1),
		MatchID:          matchID,
		SessionToken:     token0,
		Seed:             seed,
		SportID:          req.SportID,
		SurfaceID:        req.SurfaceID,
		AthletesPerTeam:  req.AthletesPerTeam,
		PeerSlot:         0,
		LocalMask:        mask0,
		RemoteMask:       mask1,
		NegotiatedSimHz:  negotiatedHz,
		PeerARecHz:       peerA.recHz,
		PeerBRecHz:       peerB.recHz,
		RollbackWindow:   rollbackWin,
		InputDelayFrames: s.cfg.InputDelayFrames,
		LaunchBall:       launchBall,
	}
	startB := protocol.MatchStart{
		Seq:              s.serverSeq.Add(1),
		MatchID:          matchID,
		SessionToken:     token1,
		Seed:             seed,
		SportID:          req.SportID,
		SurfaceID:        req.SurfaceID,
		AthletesPerTeam:  req.AthletesPerTeam,
		PeerSlot:         1,
		LocalMask:        mask1,
		RemoteMask:       mask0,
		NegotiatedSimHz:  negotiatedHz,
		PeerARecHz:       peerA.recHz,
		PeerBRecHz:       peerB.recHz,
		RollbackWindow:   rollbackWin,
		InputDelayFrames: s.cfg.InputDelayFrames,
		LaunchBall:       launchBall,
	}

	_ = peerA.sendFn(startA.Encode())
	_ = peerB.sendFn(startB.Encode())
}

func (s *Server) lookupMatchAndAuthenticate(
	matchID uint64,
	token uint64,
	endpointID string,
	transport TransportKind,
	sendFn func([]byte) error,
) (*Match, uint8, func([]byte) error, bool) {
	s.mu.Lock()
	match, ok := s.matches[matchID]
	s.mu.Unlock()
	if !ok {
		return nil, 0, nil, false
	}

	match.mu.Lock()
	defer match.mu.Unlock()
	if !match.Active {
		return nil, 0, nil, false
	}

	var senderSlot uint8
	switch token {
	case match.Peers[0].sessionToken:
		senderSlot = 0
	case match.Peers[1].sessionToken:
		senderSlot = 1
	default:
		return nil, 0, nil, false
	}

	// Allow authenticated UDP NAT rebinding (e.g., Wi-Fi -> 5G mid-match).
	if transport == TransportUDP && match.Peers[senderSlot].transport == TransportUDP &&
		match.Peers[senderSlot].endpointID != endpointID {
		match.Peers[senderSlot].endpointID = endpointID
		match.Peers[senderSlot].sendFn = sendFn
	}

	remoteSlot := 1 - senderSlot
	return match, senderSlot, match.Peers[remoteSlot].sendFn, true
}

func (s *Server) handleInputBundle(
	endpointID string,
	transport TransportKind,
	sendFn func([]byte) error,
	raw []byte,
) {
	if len(raw) < protocol.InputBundleHeaderSize {
		return
	}
	// Quick header field extraction without allocating InputEntry slice on the hot path.
	matchID := uint64(raw[12]) | uint64(raw[13])<<8 | uint64(raw[14])<<16 | uint64(raw[15])<<24 |
		uint64(raw[16])<<32 | uint64(raw[17])<<40 | uint64(raw[18])<<48 | uint64(raw[19])<<56
	token := uint64(raw[20]) | uint64(raw[21])<<8 | uint64(raw[22])<<16 | uint64(raw[23])<<24 |
		uint64(raw[24])<<32 | uint64(raw[25])<<40 | uint64(raw[26])<<48 | uint64(raw[27])<<56

	match, senderSlot, _, ok := s.lookupMatchAndAuthenticate(matchID, token, endpointID, transport, sendFn)
	if !ok {
		return
	}

	forwarded, err := protocol.ScrubInputBundleForForward(raw, senderSlot)
	if err != nil {
		return
	}

	drop, delay := s.netem.Decide()
	if drop {
		match.mu.Lock()
		match.DroppedBundles++
		match.mu.Unlock()
		s.droppedBundles.Add(1)
		return
	}

	deliver := func() {
		match.mu.Lock()
		if !match.Active {
			match.mu.Unlock()
			return
		}
		targetSend := match.Peers[1-senderSlot].sendFn
		match.mu.Unlock()

		if err := targetSend(forwarded); err == nil {
			match.mu.Lock()
			match.ForwardedBundles++
			match.mu.Unlock()
			s.forwardedBundles.Add(1)
		}
	}

	if delay <= 0 {
		deliver()
		return
	}

	// Deterministic delayed delivery (creates genuine internet jitter & reordering).
	s.wg.Add(1)
	go func() {
		defer s.wg.Done()
		timer := time.NewTimer(delay)
		defer timer.Stop()
		select {
		case <-timer.C:
			deliver()
		case <-s.ctx.Done():
		}
	}()
}

func (s *Server) handleSyncHash(
	endpointID string,
	transport TransportKind,
	sendFn func([]byte) error,
	msg protocol.SyncHash,
) {
	match, senderSlot, remoteSend, ok := s.lookupMatchAndAuthenticate(
		msg.MatchID, msg.SessionToken, endpointID, transport, sendFn,
	)
	if !ok {
		return
	}

	// Forward scrubbed SyncHash to opponent so peers can also audit directly.
	fwd := msg
	fwd.SessionToken = 0
	fwd.SenderSlot = senderSlot
	_ = remoteSend(fwd.Encode())

	// Live relay-side FNV-1a 64-bit Desync Auditor.
	compared, matched, alert := match.recordSyncHash(senderSlot, msg.ConfirmedFrame, msg.StateHash)
	if !compared {
		return
	}
	if matched {
		s.verifiedCheckpoints.Add(1)
		return
	}

	s.desyncs.Add(1)
	if alert != nil {
		alert.Seq = s.serverSeq.Add(1)
		encoded := alert.Encode()
		match.mu.Lock()
		send0 := match.Peers[0].sendFn
		send1 := match.Peers[1].sendFn
		match.mu.Unlock()
		_ = send0(encoded)
		_ = send1(encoded)
	}
}

func (s *Server) handleLeave(endpointID string, msg protocol.Leave) {
	s.removeQueuedEndpoint(endpointID)
	if msg.MatchID == 0 {
		return
	}
	s.mu.Lock()
	match, ok := s.matches[msg.MatchID]
	s.mu.Unlock()
	if !ok {
		return
	}

	match.mu.Lock()
	if !match.Active {
		match.mu.Unlock()
		return
	}
	var otherSend func([]byte) error
	switch msg.SessionToken {
	case match.Peers[0].sessionToken:
		otherSend = match.Peers[1].sendFn
	case match.Peers[1].sessionToken:
		otherSend = match.Peers[0].sendFn
	default:
		match.mu.Unlock()
		return
	}
	match.Active = false
	match.mu.Unlock()

	fwd := protocol.Leave{
		Seq:          s.serverSeq.Add(1),
		MatchID:      msg.MatchID,
		SessionToken: 0,
		Reason:       msg.Reason,
	}
	_ = otherSend(fwd.Encode())
}

func (s *Server) removeQueuedEndpoint(endpointID string) {
	s.mu.Lock()
	defer s.mu.Unlock()
	for k, q := range s.queues {
		kept := q[:0]
		for _, p := range q {
			if p.endpointID != endpointID {
				kept = append(kept, p)
			}
		}
		if len(kept) == 0 {
			delete(s.queues, k)
		} else {
			s.queues[k] = kept
		}
	}
}

func setCORSHeaders(w http.ResponseWriter) {
	w.Header().Set("Access-Control-Allow-Origin", "*")
	w.Header().Set("Access-Control-Allow-Methods", "GET, POST, OPTIONS")
	w.Header().Set("Access-Control-Allow-Headers", "Content-Type")
}

func (s *Server) handleHealthz(w http.ResponseWriter, r *http.Request) {
	setCORSHeaders(w)
	if r.Method == http.MethodOptions {
		w.WriteHeader(http.StatusNoContent)
		return
	}
	if r.Method != http.MethodGet {
		http.Error(w, "method not allowed", http.StatusMethodNotAllowed)
		return
	}
	w.Header().Set("Content-Type", "application/json")
	_ = json.NewEncoder(w).Encode(s.Health())
}

func (s *Server) handleNegotiate(w http.ResponseWriter, r *http.Request) {
	setCORSHeaders(w)
	if r.Method == http.MethodOptions {
		w.WriteHeader(http.StatusNoContent)
		return
	}
	if r.Method != http.MethodPost {
		http.Error(w, "method not allowed", http.StatusMethodNotAllowed)
		return
	}
	defer r.Body.Close()
	var req NegotiateRequest
	if err := json.NewDecoder(r.Body).Decode(&req); err != nil {
		http.Error(w, "invalid JSON payload", http.StatusBadRequest)
		return
	}
	recA := req.PeerA.Hardware.RecommendedSimHz(req.PeerA.DisplayHz)
	recB := req.PeerB.Hardware.RecommendedSimHz(req.PeerB.DisplayHz)
	simHz := protocol.NegotiateMatchSimHz(
		req.PeerA.Hardware, req.PeerA.DisplayHz,
		req.PeerB.Hardware, req.PeerB.DisplayHz,
	)
	resp := NegotiateResponse{
		NegotiatedSimHz:    simHz,
		PeerARecommendedHz: recA,
		PeerBRecommendedHz: recB,
		RollbackWindow:     protocol.RecommendedRollbackWindow(simHz),
	}
	w.Header().Set("Content-Type", "application/json")
	_ = json.NewEncoder(w).Encode(resp)
}

func (s *Server) handleMatches(w http.ResponseWriter, r *http.Request) {
	setCORSHeaders(w)
	if r.Method == http.MethodOptions {
		w.WriteHeader(http.StatusNoContent)
		return
	}
	if r.Method != http.MethodGet {
		http.Error(w, "method not allowed", http.StatusMethodNotAllowed)
		return
	}
	w.Header().Set("Content-Type", "application/json")
	_ = json.NewEncoder(w).Encode(map[string]any{
		"matches": s.MatchSummaries(),
	})
}
