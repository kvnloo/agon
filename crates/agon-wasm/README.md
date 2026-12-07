# `agon-wasm`

Zero-dependency WebAssembly (`wasm32-unknown-unknown` + **SIMD128**) build of the **Agon** deterministic Q32.32 multi-sport physics, GGPO rollback, batch SoA, and formally verified rule kernel (`AGPL-3.0-or-later`).

## Highlights

- **Bit-exact cross-architecture determinism**: guarantees identical 64-bit FNV-1a state hashes (`world_state_hash`, `batch_state_hash`, `RollbackSession::confirmed_state_hash`, and `RuleKernel::state_hash`) between native ARM64 / x86_64 Rust and WebAssembly across all **8 shipped sports** (Tennis ITF, Pickleball USAPA 2026, Soccer FIFA, American Football NFL, Basketball NBA/FIBA, Padel FIP, Table Tennis ITTF, Volleyball FIVB).
- **WASM SIMD128 (`-C target-feature=+simd128`)**: compiles with WebAssembly 128-bit vector instructions enabled (`0` host imports, `62` exports), reports `SimdTier::WasmSimd128` via `HardwareProfile::detect()`, and ships explicit `core::arch::wasm32` `i64x2` / `f64x2` SoA reducers in [`src/simd128.rs`](src/simd128.rs).
- **Zero external runtime dependencies**: compiles offline without `wasm-bindgen` or npm packages; loads directly in Node.js (>= 20) and browsers via [`js/agon_wasm.mjs`](js/agon_wasm.mjs) (with TypeScript definitions in [`js/agon_wasm.d.ts`](js/agon_wasm.d.ts)).
- **Zero-GC hot-path stepping & GGPO rollback**: `AgonWasmWorld` exposes a fixed 216-byte `WasmStepOut` and `AgonWasmRollback` exposes a fixed 2,008-byte `WasmRollbackOut` read through persistent TypedArray views with zero per-tick allocations.
- **Prebuilt Browser Bundle & Interactive Lab**: a prebuilt `agon_wasm.wasm` (+ `agon_wasm.mjs`) ships directly inside [`docs/lab/`](../../docs/lab/) powering the zero-dep Interactive 8-Sport WebAssembly Trajectory Lab.

## Build & Verify

```bash
# 1. Build target/wasm32-unknown-unknown/release/agon_wasm.wasm (+simd128)
bash crates/agon-wasm/scripts/build.sh

# Optional: refresh the prebuilt bundle in docs/lab/
bash crates/agon-wasm/scripts/build.sh --sync-lab

# 2. Prove live bit-exact 64-bit FNV-1a parity vs native Rust across all 8 sports
node --test crates/agon-wasm/test/parity.test.mjs
```

## Quick Example (Node.js / Browser ESM)

```js
import { loadAgonWasm, SPORT_TENNIS_ITF, SURFACE_TENNIS_CLAY, hashToHex } from './js/agon_wasm.mjs';

const agon = await loadAgonWasm('../../docs/lab/agon_wasm.wasm');
const world = agon.createWorld({
  sportId: SPORT_TENNIS_ITF,
  surfaceId: SURFACE_TENNIS_CLAY,
  seed: 42n,
  simHz: 240,
});
world.launchBall([-10.5, 2.5, 0.0], [28.0, 2.2, 0.0], [0.0, 0.0, -240.0]);
const hash = world.step(240);
console.log('Bit-exact WASM FNV-1a hash:', hashToHex(hash));
console.log('Ball pos / vel / omega:', world.readBallPos(), world.readBallVel(), world.readBallOmega());
world.free();
```
