# Changelog

All notable changes to **Agon** (`https://github.com/kvnloo/agon`, licensed under `AGPL-3.0-or-later`) are documented in this file.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

---

## [Unreleased]

### Added

- **Judge (`packages/agon-ts/src/judge.js`):** says whether a reconstruction of real play could have happened. Reports teleports, impossible limb speed, backward knees, changing bone length, frozen or doubled players, and a lost, jumping or impossible ball, each with its time, measured value and limit. Tennis and pickleball; other sports are refused until they have limits.

---

## [0.2.0] - 2026-12-07

### Highlights

Agon **v0.2.0** expands the deterministic Q32.32 multi-sport kernel from 5 to **8 formally verified, empirically validated sports**, ships **WebAssembly SIMD128** with bit-exact native parity, **non-authoritative GPU compute** (`4.73B` steps/s on Apple Metal), a **zero-dependency Go GGPO UDP/WebSocket cross-play relay**, **explicit ARM64 NEON / x86_64 AVX2 wide-lane SoA (`113.64M` bit-exact steps/s)**, and a **zero-dependency Interactive 8-Sport WebAssembly Trajectory Lab (`docs/lab/`)**.

### Added

- **Interactive 8-Sport WebAssembly Trajectory Lab (`docs/lab/`):**
  - Zero-dependency static HTML/CSS/ESM browser lab running the real compiled `docs/lab/agon_wasm.wasm` SIMD128 Q32.32 kernel (`270 KB`, `0` host imports, `62` exports).
  - Covers all **8 sports** with **24 empirical presets** (3 per sport), live Side Elevation (`X–Y`) and Top-Down Plan (`X–Z`) HiDPI canvases, paired Zero-Spin / Spin-Stabilized aerodynamic ghost overlays (`ΔY` & `ΔZ`), scrubbable Cubic Hermite `C¹` slow-motion playback, one-click Rust / C-ABI (`agon.h`) / WASM ESM snippet export, and a live **800,000-step 8-sport bit-exact determinism oracle verifier** (`8/8 BIT-EXACT` vs native ARM64 / x86_64 Rust).
  - Verified automatically by `docs/lab/verify_lab.test.mjs` in `scripts/verify.sh`.
- **Community Sports Pack #1 (8 Total Shipped Sports):**
  - **Padel (`SportId::PadelFip = 5`, `sports/padel_fip/spec.toml`):** 20 × 10 m FIP stepped tempered-glass (`COR 0.84, μ 0.22`) + welded wire-mesh (`COR 0.52, μ 0.65`) CCD enclosure, "por 4" >4 m smash clearance, FIP 2.54 m drop-test validation (`[1.35, 1.45] m`), Golden Point (*Punto de Oro*) & Advantage rule profile.
  - **Table Tennis (`SportId::TableTennisIttf = 6`, `sports/table_tennis_ittf/spec.toml`):** 40+ ABS `2.7 g` ball (`r = 20 mm`), `2.74 × 1.525 m` table, `0.1525 m` net, >3× Tennis Magnus acceleration at matched spin ratio, ITTF T1 `0.30 m` drop validation (`[0.23, 0.26] m`), 11-pt win-by-2 / 2-serve / 1-deuce / no-volley rules.
  - **Volleyball (`SportId::VolleyballFivb = 7`, `sports/volleyball_fivb/spec.toml`):** `270 g` ball with Reynolds drag-crisis float-serve lateral vortex shedding vs spin-stabilized wake, jump-topspin dive, suspended `[1.43, 2.43 m]` open-under net collider, 6v6 clockwise rotation, 3-touch & Rule 14.4 block exemption rules.
- **WebAssembly Target (`crates/agon-wasm`, `wasm32-unknown-unknown + SIMD128`):**
  - Zero-dependency standalone `.wasm` module (`0` host imports, `62` exports, `149` `v128` SIMD locals) with zero-GC `WasmStepOut` (216 B) and `WasmRollbackOut` (2,008 B) linear-memory readback views, raw Q32.32 rollback ABI, and `crates/agon-wasm/js/agon_wasm.{mjs,d.ts}`.
  - Proven bit-exact 64-bit FNV-1a parity against native ARM64 / x86_64 Rust across all 8 sports, multi-rate clocks (`60–20,000 Hz`), multi-athlete rosters (`1v1..11v11`), batch SoA, GGPO rollback, and formal rule kernels.
- **Non-Authoritative GPU Batch Compute (`crates/agon-gpu`):**
  - Zero-dependency compute engine targeting **Apple Metal** (`agon_batch.metal`), **Vulkan SPIR-V** (`agon_batch.comp`/`agon_batch.spv`), **NVIDIA CUDA** (`agon_batch.cu`), and **WebGPU WGSL** (`agon_batch.wgsl`), gated behind the strict **Determinism Firewall** (`require_bit_exact_rollback: false`).
  - Reaches `4.73B` kernel steps/sec (`4.65B` wall steps/sec @ 262k worlds) on Apple M5 Max Metal with `0.0015–0.0189 mm` max trajectory error vs the Q32.32 oracle across all 8 sports (`0` passivity violations, `0` NaNs).
- **Deterministic GGPO Rollback & Cross-Play Relay (`crates/agon/src/rollback.rs` + `services/agon-relay/`):**
  - Zero-allocation fixed ring-buffer `RollbackSession` (16f @ 60–240 Hz & 32f @ high-rate) verified with `0` FNV-1a desyncs across 10,000 frames under 100 ms jitter & 5% packet loss across all 8 sports (`1v1` through `11v11`), plus live 1-ULP (`2^-32 m`) sabotage detection.
  - Zero-dependency Go `services/agon-relay` UDP + RFC 6455 WebSocket (`TCP_NODELAY` + CORS) relay, `negotiate_match_sim_hz` matchmaker (`240/480/1000/2000 Hz`), NAT rebinding, and live FNV-1a Desync Auditor (`UDP<->UDP`, `UDP<->WS`, `WS<->WS` verified with `0` desyncs).
- **22-Athlete Team-Sport Multi-Body Physics & Formal Rules (`MAX_ATHLETES = 22`):**
  - Passive athlete-athlete collision separation, ball possession & harmonic dribbling, pass/catch/interception, FIFA Law 11 offside mask, NFL tackle & 4th-down rules, and NBA rebound/screen detection with zero 1v1 hot-loop overhead.
  - Complete ITF Tennis 1st/2nd serve-box, let, and double-fault state machine + USAPA 2026 Pickleball §9.B NVZ momentum carry-in collider and formal proofs.
- **Explicit ARM64 NEON / x86_64 AVX2+FMA Wide-Lane SoA (`step_4_q32`) & AgonIR E-Graph Compiler:**
  - `Fixed64x4` / `Vec3Fixedx4` explicit SIMD SoA (`crates/agon/src/simd_q32.rs`) + zero-libcall Q32.32 `fast_isqrt` / `fast_div` / branchless `mul` + egg-style `EGraph` optimizer (`tools/agon-ir/agon_ir.mjs`).
  - Apple M5 Max 5-trial 95% bootstrap CI verified: Tennis 1T **`216.8 ns`** (`3.32×` vs v0.1.0), 18T parallel SoA **`8.8 ns/ws`** (**`113.64M` bit-exact steps/s**, `8.80×` vs v0.1.0), Python `ctypes` **`78.01M` steps/s** (100% bit-identical 64-bit FNV-1a hashes).

### Fixed

- Fixed `Fixed64::reduce_quadrant` octant-8 trigonometric reduction boundary and eliminated 20+ software compiler-rt libcalls (`__floatuntidf`, `__fixunsdfti`, `__divti3`) per tick without altering a single output bit.
- Added `--remap-path-prefix` to `crates/agon-wasm/scripts/build.sh` so compiled `.wasm` release artifacts never embed local machine filesystem paths.

### Verification Summary (`v0.2.0`)

- **Bend 2.0.40 Algebraic Laws:** `45/45` laws `ALL PROOFS CHECK`, `28` parity lines, `9/9` sabotages rejected.
- **Exhaustive Reachability Prover:** `36/36` invariants across `218,012` states and `2,355,096` transitions, `10/10` sabotages refuted, Lean 4 theorem certificate updated.
- **Rust Workspace Tests:** `64/64` tests pass (`RUSTFLAGS="-D warnings" cargo test --release`).
- **WASM SIMD128 & Lab Verification:** `10/10` native-vs-WASM parity tests + `4/4` `docs/lab/verify_lab.test.mjs` (all 24 empirical presets + `8/8` 100k-step bit-exact oracles).
- **Go GGPO Relay & E2E:** `go vet`, `go test -race`, and automated 2-client cross-play rollback E2E pass (`0` desyncs under 5% loss + jitter).

### Using Prebuilt `v0.2.0` Release Artifacts (`agon_wasm.wasm` + `agon.h`)

#### 1. Browser / Node.js WebAssembly (SIMD128, Zero Dependencies)

Use the prebuilt `docs/lab/agon_wasm.wasm` + `docs/lab/agon_wasm.mjs` (or download from the `v0.2.0` GitHub Release assets and verify via `SHA256SUMS.txt`):

```js
import { loadAgonWasm, SPORT_TENNIS_ITF, SURFACE_TENNIS_CLAY, hashToHex } from './agon_wasm.mjs';

const agon = await loadAgonWasm('./agon_wasm.wasm');
const world = agon.createWorld({ sportId: SPORT_TENNIS_ITF, surfaceId: SURFACE_TENNIS_CLAY, seed: 42n, simHz: 240 });
world.launchBall([-10.5, 2.5, 0.0], [28.0, 2.2, 0.0], [0.0, 0.0, -240.0]);
console.log('FNV-1a:', hashToHex(world.step(240)));
world.free();
```

Or launch the interactive 8-sport lab locally with zero build steps:

```bash
python3 -m http.server 8080 --directory docs/lab
# Open http://127.0.0.1:8080/
```

#### 2. Native C / C++ / Swift / Kotlin / Godot / Unreal / Unity (`agon.h`)

Compile `libagon` once (no external Cargo crates required) and include `crates/agon/include/agon.h`:

```bash
cargo build --release -p agon
# Artifacts: target/release/libagon.{dylib,so,dll} and target/release/libagon.a
cc my_app.c -Icrates/agon/include -Ltarget/release -lagon -Wl,-rpath,target/release -o my_app
```

For Python (`ctypes`, `78M+ steps/s`, zero wheel build):

```bash
python3 bindings/python/test_agon.py
```

---

## [0.1.0] - 2026-12-06

### Added

- Initial public `AGPL-3.0-or-later` release of **Agon** with 5 flagship sports (Tennis ITF, Pickleball USAPA 2026, Soccer FIFA, American Football NFL, Basketball NBA/FIBA).
- Zero-dependency Q32.32 `Fixed64` 240 Hz RK4 + swept CCD physics kernel (`crates/agon`), C-ABI header (`crates/agon/include/agon.h`), zero-GC `@kvnloo/agon` ESM mirror (`packages/agon-ts`), and 50-year (1975–2025) 42-frame tennis racket SI database (`data/equipment/tennis-rackets-50yr.json`).
- Frameless Cubic Hermite `C¹` render evaluation (`evaluate_continuous`), `HardwareProfile::detect()`, Dual-Brain Router, and `bindings/` bridges for Python, Godot 4, Unreal 5, Unity, and iOS Swift.
- Bend 2.0.40 machine-checked proofs + exhaustive reachable-state BFS prover + Lean 4 certificate + intentional sabotage negative controls.
