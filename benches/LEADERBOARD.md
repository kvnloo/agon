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

## Open Optimization Targets (PRs Welcome!)

1. **Explicit `std::arch` NEON / AVX2 / AVX-512 Wide-Lane SoA (`step_4_q32` / `step_8_q32`)**: Vectorize across 4–8 worlds per core inside `batch.rs`.
2. **CubeCL Rust GPU Compute (`crates/agon-gpu`)**: Compile one Rust `#[cube]` batch physics kernel to Metal, Vulkan, CUDA, and WebGPU for `100M–500M steps/sec` non-authoritative RL rollouts.
3. **WASM SIMD128 (`crates/agon-wasm`)**: Sub-100 KB `.wasm` bundle matching native C-ABI hashes in browsers.
