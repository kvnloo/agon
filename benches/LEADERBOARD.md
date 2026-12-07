# Agon Performance Leaderboard

Reproducible deterministic Q32.32 fixed-point benchmark (`100,000 steps/sport` single-world + ABAB paired-block multi-world scaling across `64 / 512 / 2,048` worlds, zero heap allocations).

Run locally:
```bash
cargo run --release --bin agon-bench -- --compare-routes
node tools/agon-evolve/hillclimb_runner.mjs --trials 5
```

## Verified Hill-Climb Progression — Apple M5 Max (18-core `arm64_neon_dotprod`, Rust 1.100, fat LTO)

### 5-Trial Statistical Median (v0.1.1 vs. v0.1.0 Baseline)

| Sport / Route | v0.1.0 Baseline | v0.1.1 Optimized (Median) | 95% Bootstrap CI | Throughput | Speedup vs. v0.1.0 | Deterministic 100k Hash |
|---|---:|---:|---:|---:|---:|---|
| `tennis_itf` (1T) | `720.0 ns` | **`340.3 ns`** | `[336.2, 391.0] ns` | **2.94M steps/s** | **2.12×** | `0x5480c0e6beb3bcd6` |
| `pickleball_usapa_2026` (1T) | `709.1 ns` | **`347.9 ns`** | `[332.4, 392.6] ns` | **2.87M steps/s** | **2.04×** | `0xfeba55b4afe998b0` |
| `basketball_nba_fiba` (1T) | `697.5 ns` | **`387.1 ns`** | `[355.1, 788.2] ns` | **2.58M steps/s** | **1.80×** | `0xf1274ce1120e0e80` |
| `soccer_fifa` (1T) | `758.3 ns` | **`387.2 ns`** | `[382.0, 646.6] ns` | **2.58M steps/s** | **1.96×** | `0x8e56d4a97c3d0d17` |
| `football_nfl` (1T) | `1,133.8 ns` | **`621.3 ns`** | `[615.9, 1370.8] ns` | **1.61M steps/s** | **1.82×** | `0x8a9a3d79843366cc` |
| **`parallel_soa_2048w` (18T)** | `77.4 ns/ws` | **`26.1 ns/ws`** *(peak `22.1`)* | `[25.4, 34.1] ns` | **38.31M steps/s** *(peak `45.25M`)* | **2.97×** *(30× vs 1T)* | **EXACT (FNV-1a)** |
| **Python `ctypes` 2048w batch** | — | **`29.4 ns/ws`** | — | **34.02M steps/s** | — | `0x9c9590b9c89f30f5` |

### What Drove the v0.1.1 Speedup (3 Scientific Rounds)

1. **Round 1 — Algebraic Cancellation + Precomputed `BallSpec` + Broad-Phase CCD Slab Reject (`-33%` latency):** Eliminated `v_hat` & `w_hat` normalizations inside RK4 Magnus/drag via exact algebraic cancellation (`r|v| / (r|w| + 0.45|v|) * (w x v)`), guarded prolate orientation normalization to Football only, and added 2 ns broad-phase slab rejects on net/goal posts.
2. **Round 2 — Hardware-Seeded Exact `fast_isqrt_u128` & `fast_div_q32` (`-31%` further latency, bit-identical hashes):** Replaced 128-bit software `u128::isqrt()` and `__divti3` libcalls with hardware `FSQRT`/`FDIV` seeding + exact integer bracket verification (`r^2 <= n < (r+1)^2` and `q*d <= num < (q+1)*d`), verified bit-for-bit across 50,000 differential vectors + exact 100k hash identity.
3. **Round 3 — Lock-Free Dynamic Tile-Stealing for Heterogeneous P+E Cores + Athlete Fast-Path (`-28%` parallel latency):** Replaced static chunking in `WorldBatch::step_parallel` with an `AtomicUsize` work-stealing tile queue so Apple Silicon / Snapdragon big.LITTLE P-cores never stall waiting for E-cores, and eliminated redundant athlete direction normalization.

## Non-Authoritative GPU Batch Compute (`crates/agon-gpu` — Apple M5 Max 32-Core Metal 4)

Strictly gated behind the **Agon Determinism Firewall** (`require_bit_exact_rollback: false`) for massive RL rollouts, twin fitting, and Monte-Carlo shot search. Zero external crates; runtime MSL compile via `Metal.framework` (`MTLResourceStorageModeShared`, `0` passivity violations, `0` NaNs).

| Scale / Sport (`240` ticks @ `240 Hz`) | Wall-Clock Median | 95% Bootstrap CI | Hardware GPU Kernel | Max Error vs Q32.32 Oracle |
|---|---:|---:|---:|---:|
| `tennis_itf` (`2,048` worlds) | `253.66 M steps/s` | `[174.65, 312.91] M/s` | `274.94 M steps/s` | `0.0134 mm` |
| `tennis_itf` (`16,384` worlds) | `2,845.53 M steps/s` | `[2,808.45, 2,853.55] M/s` | `3,155.62 M steps/s` | `0.0134 mm` |
| `tennis_itf` (`65,536` worlds) | `3,981.93 M steps/s` | `[3,957.18, 3,979.15] M/s` | `4,155.24 M steps/s` | `0.0134 mm` |
| `tennis_itf` (`262,144` worlds) | **`4,651.97 M steps/s`** | `[4,649.11, 4,658.16] M/s` | **`4,726.29 M steps/s`** | `0.0134 mm` |
| `pickleball_usapa_2026` (`65,536` worlds) | `3,964.00 M steps/s` | — | `4,151.95 M steps/s` | `0.0054 mm` |
| `soccer_fifa` (`65,536` worlds) | `4,253.71 M steps/s` | — | `4,435.13 M steps/s` | `0.0144 mm` |
| `football_nfl` (`65,536` worlds) | `2,889.46 M steps/s` | — | `2,994.22 M steps/s` | `0.0189 mm` |
| `basketball_nba_fiba` (`65,536` worlds) | `3,965.70 M steps/s` | — | `4,148.67 M steps/s` | `0.0088 mm` |

## Open Optimization Targets (PRs Welcome!)

1. **Explicit `std::arch` NEON / AVX2 / AVX-512 Wide-Lane SoA (`step_4_q32` / `step_8_q32`)**: Vectorize across 4–8 worlds per core inside `batch.rs`.
2. **Additional Community Sports (`sports/_template/`)**: Padel (FIP glass walls), Table Tennis (ITTF high-spin), Volleyball (FIVB 3-touch).
3. **Go GGPO Relay & Cross-Play Matchmaker**: Lightweight UDP/WebSocket relay with `negotiate_match_sim_hz`.
