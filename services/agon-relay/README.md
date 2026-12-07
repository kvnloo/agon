# `agon-relay` — Lightweight Go GGPO UDP/WebSocket Relay & Cross-Play Matchmaker

**License:** `GNU AGPL-3.0-or-later` (zero external Go dependencies; 100% Go standard library).

`agon-relay` is Agon's server-side control plane for online cross-play across all 8 sports (`1v1`, `2v2`, `5v5`, `6v6`, and `11v11`):

- **Dual Transport Bridging (UDP + RFC 6455 WebSocket):** Native clients (Rust, Godot 4.7, Unreal 5, Unity, iOS Swift, Android Kotlin) connect over UDP while browser/WASM clients (`crates/agon-wasm`) connect over `ws://<host>/ws` using the **identical `AGN1` v1 binary wire format**. The relay forwards `UDP <-> UDP`, `WS <-> WS`, and `UDP <-> WS` transparently with zero re-serialization drift.
- **Exact Cross-Play Clock Negotiation (`negotiate_match_sim_hz`):** Implements exact parity with `crates/agon/src/hardware.rs` (`HardwareProfile::recommended_sim_hz` & `negotiate_match_sim_hz`) so an 8K 1,000 Hz 64-core desktop and a 120 Hz phone negotiate a shared canonical `240 Hz` Q32.32 simulation clock while each client still renders framelessly at its native refresh rate via Cubic Hermite `C¹` interpolation. Two 1,000 Hz rigs automatically negotiate `2,000 Hz` (`64`-frame rollback window).
- **Authenticated UDP NAT Rebinding:** Each matched peer receives a per-match 64-bit `SessionToken` that authenticates incoming input bundles (scrubbed to `0` before forwarding) and seamlessly rebinds UDP endpoints across mobile Wi-Fi/5G handoffs.
- **Live FNV-1a 64-Bit Desync Auditor:** Peers emit periodic `MsgSyncHash` checkpoints at confirmed frames; the relay compares Peer 0 and Peer 1 live, tracks `verified_checkpoints` on `/healthz` and `/v1/matches`, and immediately broadcasts `MsgDesyncAlert` to both peers on any single-bit divergence.
- **Optional Deterministic Netem Fault Injector:** Built-in SplitMix64 packet drop and latency jitter (`-netem-drop-pct`, `-netem-jitter-ms`, `-netem-seed`, zero overhead when disabled) for reproducible localhost GGPO torture testing.

## Wire Protocol (`AGN1` v1, Little-Endian)

Every UDP datagram and WebSocket binary frame starts with a 12-byte header:
`Magic ("AGN1")` (4B) | `Version (1)` (1B) | `MsgType` (1B) | `Flags` (2B) | `Seq` (4B).

| Opcode | Name | Size | Purpose |
|---:|---|---:|---|
| `0x01` | `MsgJoinQueue` | `53 B` | Enqueue for `(SportID, SurfaceID, AthletesPerTeam, RoomCode)` with `HardwareProfile` + `DisplayHz` |
| `0x02` | `MsgQueueAck` | `28 B` | Ticket confirmation + `RecommendedSelfHz` + `QueueDepth` (idempotent on UDP retry) |
| `0x03` | `MsgMatchStart` | `136 B` | `MatchID`, `SessionToken`, `Seed`, `PeerSlot`, `LocalMask`/`RemoteMask`, `NegotiatedSimHz`, `RollbackWindow`, Q32.32 `LaunchBall` |
| `0x04` | `MsgInputBundle` | `38 + 44·N B` | GGPO sliding-window redundant `N <= 64` exact Q32.32 `AthleteInput` tuples + `AckFrame` |
| `0x05` | `MsgSyncHash` | `48 B` | Confirmed-frame 64-bit FNV-1a state hash for live relay & peer desync verification |
| `0x06` | `MsgDesyncAlert` | `44 B` | Immediate relay alert containing `(MatchID, Frame, HashPeer0, HashPeer1)` |
| `0x07` / `0x08` | `MsgPing` / `MsgPong` | `36 B` | RTT probe timestamps |
| `0x09` | `MsgLeave` | `29 B` | Graceful queue cancel or match teardown |

## Running & Verifying

```bash
# Start relay locally (UDP :7777, HTTP/WS :8080)
cd services/agon-relay
go run ./cmd/agon-relay -udp-addr :7777 -http-addr :8080

# Run Go vet + race-checked unit & relay tests
go vet ./...
go test -race -v ./...

# Run full 2-client localhost cross-play rollback integration tests (Native Rust UDP <-> WASM SIMD128 WS)
node --test test/crossplay_e2e.test.mjs
```

## HTTP Control & Observability Endpoints

- `GET /ws` — RFC 6455 WebSocket binary endpoint for browser/WASM/Node clients
- `GET /healthz` — JSON server health, bound addresses, active matches, forwarded/dropped bundles, verified FNV-1a checkpoints, and desync count
- `POST /v1/negotiate` — Stateless JSON RPC computing `negotiate_match_sim_hz` and `rollback_window` for two `PeerCapability` descriptors
- `GET /v1/matches` — Live and recent match summaries including per-peer transports (`udp`/`ws`) and desync records
