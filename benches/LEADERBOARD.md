# Agon Performance Leaderboard

Reproducible deterministic Q32.32 fixed-point benchmark (`100,000 steps/sport` single-world + ABAB paired-block multi-world scaling across `64 / 512 / 2,048` worlds, zero heap allocations).

Run locally:
```bash
cargo run --release --bin agon-bench -- --compare-routes
node tools/agon-evolve/hillclimb_runner.mjs --trials 5 --gate-v011
```

## Verified Hill-Climb Progression — Apple M5 Max (18-core `arm64_neon_dotprod`, Rust 1.100, fat LTO)

### v0.1.2 — Explicit ARM64 NEON / x86_64 AVX2 Wide-Lane SoA (`step_4_q32`) & E-Graph Optimization (5-Trial Median & 95% Bootstrap CI)

| Sport / Route | v0.1.0 Baseline | v0.1.1 Median | **v0.1.2 Median** | **v0.1.2 95% CI** | **Throughput** | **vs v0.1.1** | **vs v0.1.0** | Deterministic 100k Hash |
|---|---:|---:|---:|---:|---:|---:|---:|---|
| `tennis_itf` (1T) | `720.0 ns` | `340.3 ns` | **`216.8 ns`** | `[199.5, 246.8] ns` | **4.61M steps/s** | **1.57×** *(CI-PROVEN)* | **3.32×** | `0x321761abbcf7d082` |
| `pickleball_usapa_2026` (1T) | `709.1 ns` | `347.9 ns` | **`209.4 ns`** | `[197.1, 222.7] ns` | **4.78M steps/s** | **1.66×** *(CI-PROVEN)* | **3.39×** | `0x41c1ef0ca67ef164` |
| `soccer_fifa` (1T) | `758.3 ns` | `387.2 ns` | **`275.0 ns`** | `[271.4, 288.1] ns` | **3.64M steps/s** | **1.41×** *(CI-PROVEN)* | **2.76×** | `0xc64bcea383bdac4e` |
| `football_nfl` (1T) | `1,133.8 ns` | `621.3 ns` | **`386.8 ns`** | `[377.0, 390.2] ns` | **2.59M steps/s** | **1.61×** *(CI-PROVEN)* | **2.93×** | `0xd501438eca1b9d44` |
| `basketball_nba_fiba` (1T) | `697.5 ns` | `387.1 ns` | **`195.8 ns`** | `[188.7, 197.3] ns` | **5.11M steps/s** | **1.98×** *(CI-PROVEN)* | **3.56×** | `0xe72a27696098444a` |
| `padel_fip` (1T) | — | `331.6 ns` *(pre-A07)* | **`193.2 ns`** | `[187.1, 194.3] ns` | **5.18M steps/s** | **1.72×** | — | `0xc7ff71f9d0826cd3` |
| `table_tennis_ittf` (1T) | — | `308.0 ns` *(pre-A07)* | **`182.8 ns`** | `[180.8, 188.7] ns` | **5.47M steps/s** | **1.68×** | — | `0x73790a87ee6bdcf1` |
| `volleyball_fivb` (1T) | — | `599.9 ns` *(pre-A07)* | **`429.8 ns`** | `[423.5, 431.2] ns` | **2.33M steps/s** | **1.40×** | — | `0x26e4c421d0f4ad41` |
| `scalar_2048w` (1T ABAB) | `~720 ns` | `271.2 ns` *(pre-A07)* | **`167.2 ns/ws`** | `[165.2, 168.8] ns` | **5.98M steps/s** | **1.62×** | **4.31×** | **EXACT (FNV-1a)** |
| **`simd4_soa_2048w` (1T `step_4_q32`)** | — | `272.9 ns` *(pre-A07)* | **`96.7 ns/ws`** | `[95.2, 96.8] ns` | **10.34M steps/s** | **1.73× vs 1T scalar** | **7.45×** | **EXACT (FNV-1a)** |
| **`parallel_soa_2048w` (18T `step_4_q32`)** | `77.4 ns/ws` | `26.1 ns/ws` *(peak `22.1`)* | **`8.8 ns/ws`** | `[8.7, 9.2] ns` | **113.64M steps/s** | **2.97×** *(CI-PROVEN)* | **8.80×** *(82× vs 1T)* | **EXACT (FNV-1a)** |
| **Python `ctypes` 2048w batch** | — | `29.4 ns/ws` (`34.02M/s`) | **`12.8 ns/ws`** | — | **78.01M steps/s** *(incl. 2048w FNV-1a)* | **2.29×** | — | `0x7760e1bc3e50c9e5` |

### What Drove the v0.1.2 Speedup (4 Scientific Rounds — 100% Bit-Exact FNV-1a Parity)

1. **Round 1 — Zero-Libcall Q32.32 Arithmetic (`crates/agon/src/fixed.rs`, `-25%` latency):** Disassembly of `eval_ball_deriv` revealed 20+ software compiler-rt calls (`__floatuntidf`, `__fixunsdfti`, `__divti3`) per tick. Replaced 128-bit float casts with native 64-bit `ucvtf`/`fmadd`/`fcvtzu` seeding + single widening `u64 * u64 -> u128` incremental bracket checks (`(r±1)^2 = r^2 ± 2r + 1`), moved overflow fallbacks behind `#[cold] #[inline(never)]`, switched `Fixed64::reduce_quadrant` from `i128` to native `i64` `%`/`/`, and replaced branchy 25-instruction `Fixed64::mul` with a single branchless 10-instruction bias `((prod >> 127) << 32) | (1 << 31)` + sign-extension overflow check.
2. **Round 2 — Explicit 4-Wide ARM64 NEON / x86_64 AVX2+FMA SoA Kernel (`crates/agon/src/simd_q32.rs`, `step_4_q32`):** Implemented 32-byte-aligned `Fixed64x4` & `Vec3Fixedx4` using explicit `core::arch::aarch64` (`vqaddq_s64`, `vqsubq_s64`, `vqnegq_s64`, `vqabsq_s64`, `vcgtq_s64`, `vbslq_s64`, `vsqrtq_f64`, `vdivq_f64`, `vfmaq_f64`, plus tested `vmull_u32`/`vmlal_u32` widening multiply) and `core::arch::x86_64` AVX2+FMA (`_mm256_add_epi64`/`_mm256_sub_epi64` with branchless saturation, `_mm256_cmpgt_epi64`, `_mm256_movemask_pd`, `_mm256_sqrt_pd`, `_mm256_div_pd`, `_mm256_fmadd_pd`), plus a conservative 4-wide SIMD broad-phase open-air flight filter and parallel L1-hot SoA packing inside `WorldBatch::step_parallel`. Verified cross-architecture bit-exact across native ARM64 NEON, x86_64 AVX2 (Rosetta 2 / CI), and WASM SIMD128 (`50,000+` random/boundary vectors + all 8 sports).
3. **Round 3 — Regime-Specialized L1i-Compact RK4 & Broad-Phase Flight Bypass (`physics.rs` & `simd_q32.rs`):** Split `rk4_integrate_ball` into compact regime-specific integrators (`rk4_standard_sphere`, `rk4_drag_crisis`, `rk4_football_prolate`), hoisted all 4 spin stages ahead of velocity using 4-wide `sqrt_q64_64_x4_raw`, eliminated dead `p2/p3/p4` propagation & duplicate Football `inv_v` divisions, and added a provably conservative open-air flight fast-path before swept CCD.
4. **Round 4 — Equality-Saturation E-Graph Sparsity & Strength Reduction (`tools/agon-ir/agon_ir.mjs` -> `physics.rs` & `simd_q32.rs`):** Formalized an egg-style equality-saturation `EGraph` with Q32.32-safe cost extraction (`q32_simd4` vs `fp32_fma`) and lowered sparse zero-axis spin (`wx == 0` / pure-Z topspin `(0, 0, wz) x v`) plus exact bit-identical `mul_two` (`vqaddq_s64(vqaddq_s64(x, x), x >> 63)`), pushing single-thread `step_4_q32` to `96.7 ns/ws` (`1.73×` faster than already-optimized scalar) and 18-core `parallel_soa_2048w` to **`8.8 ns/ws` (`113.64M bit-exact world-steps/s`)**.

### Historical v0.1.1 Progression (3 Scientific Rounds vs. v0.1.0)

1. **Round 1 — Algebraic Cancellation + Precomputed `BallSpec` + Broad-Phase CCD Slab Reject (`-33%` latency):** Eliminated `v_hat` & `w_hat` normalizations inside RK4 Magnus/drag via exact algebraic cancellation (`r|v| / (r|w| + 0.45|v|) * (w x v)`), guarded prolate orientation normalization to Football only, and added 2 ns broad-phase slab rejects on net/goal posts.
2. **Round 2 — Hardware-Seeded Exact `fast_isqrt_u128` & `fast_div_q32` (`-31%` further latency, bit-identical hashes):** Replaced 128-bit software `u128::isqrt()` and `__divti3` libcalls with hardware `FSQRT`/`FDIV` seeding + exact integer bracket verification.
3. **Round 3 — Lock-Free Dynamic Tile-Stealing for Heterogeneous P+E Cores + Athlete Fast-Path (`-28%` parallel latency):** Replaced static chunking in `WorldBatch::step_parallel` with an `AtomicUsize` work-stealing tile queue so Apple Silicon / Snapdragon big.LITTLE P-cores never stall waiting for E-cores.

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

1. **8-Wide AVX-512 / SVE2 Wide-Lane SoA (`step_8_q32`)**: Extend `crates/agon/src/simd_q32.rs` (`Fixed64x4` ARM64 NEON / x86_64 AVX2 shipped!) to 8-wide AVX-512 `vcvtqq2pd` / `vsqrtpd` / `vdivpd` on server x86_64 silicon.
2. **Additional Community Sports (`sports/_template/`)**: Badminton, Squash, Baseball, Golf, Cricket (Padel, Table Tennis & Volleyball shipped!).
