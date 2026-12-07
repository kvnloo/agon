# AGENTS.md — Agon Contributor & Coding-Agent Guide

## Setup (Run First)

```bash
bash scripts/setup.sh          # Check tools, compile Rust, run fast tests & invariant prover
bash scripts/setup.sh --check  # Doctor check only (no build)
bash scripts/install-bend.sh   # Install pinned Bend 2.0.40 binary into .tools/bend
bash scripts/verify.sh         # Full verification battery (Rust + C-ABI + TS + Prover + Bend + path check)
```

## What Agon Is

**Agon** is a deterministic, zero-allocation, renderer-agnostic, rate-agnostic (**240 Hz – 10 kHz + frameless Cubic Hermite evaluation**) **multi-sport physics and formally verified rule kernel** (licensed under `AGPL-3.0-or-later` with commercial dual-licensing via `CLA.md`).

Core architecture invariants:
1. **Strict physics/rules separation**: `WorldState` (`crates/agon/src/physics.rs`) is sport-blind and emits `WorldObservation` events; `RuleKernel<P>` (`crates/agon/src/rules.rs`) consumes observations and enforces official sport laws. Never hardcode scoring rules inside physics integration.
2. **Bit-identical determinism**: Rust physics uses Q32.32 signed fixed-point (`Fixed64`, `i64`) and deterministic FNV-1a 64-bit state hashing (`world_state_hash`). Never introduce nondeterministic `HashMap`, system clocks, or unseeded RNG into simulation stepping.
3. **Zero heap allocations on the 240 Hz hot path**: Both Rust `step_world` and JS `SportWorldKernel.step` must perform zero heap allocations per tick. `packages/agon-ts/test/hotloop.test.mjs` statically audits the JS hot loop.
4. **Formal proof & sabotage parity**: Rule changes must pass both Bend 2.0.40 (`proofs/bend/verify_bend.mjs`) and the exhaustive reachable-state prover (`proofs/invariants/verify_all_sports.mjs`), including all negative sabotage controls.

## Repository Layout

- `crates/agon/` — Zero-dependency Rust library (`rlib`, `cdylib`, `staticlib`), C-ABI header (`include/agon.h`), benchmark (`src/bin/agon-bench.rs`), invariant tests (`tests/invariants.rs`), and empirical literature validation (`tests/empirical_validation.rs`).
- `packages/agon-ts/` — Zero-dependency zero-GC JavaScript/ESM mirror (`@kvnloo/agon`) + 50-year tennis equipment physics.
- `sports/` — Declarative SI specs (`*/spec.toml`) and `_template/` scaffold for "Add a Sport in 1 PR".
- `data/equipment/` — Open SI equipment database (`tennis-rackets-50yr.json`).
- `proofs/bend/` — Bend 2.0.40 machine-checked algebraic laws (`model.bend`, `LAWS.bend`, `PROOF.bend`, `parity.bend`, `toolchain.lock`).
- `proofs/invariants/` — Exhaustive reachable-state BFS prover + Lean 4 certificate emitter (`lean/AgonLaws.lean`).
- `scripts/` — Hermetic setup, verification, Bend installer, and local-path leak guard.

## Hard Rules

- **Zero external runtime dependencies** in `crates/agon` and `packages/agon-ts` unless approved via an RFC.
- **No absolute local paths or secrets** in tracked files or receipts; `scripts/check-no-local-paths.sh` runs in CI and must exit 0.
- **No fake green checks**: every test and proof script must exit non-zero on regression and reject its intentional sabotage controls.
- **Performance budget**: keep single-step Rust release runtime well under 0.1% of an 8.33 ms 120 Hz frame (`< 8,333 ns/step`; current baseline is `770–1,282 ns/step`).
- **License & CLA**: Agon is `AGPL-3.0-or-later` (`LICENSE`) with [`CLA.md`](CLA.md) for outside contributors. Never commit unlicensed or incompatible third-party code or datasets.
