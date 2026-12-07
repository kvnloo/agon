# Agon Performance Leaderboard

Reproducible single-thread deterministic 240 Hz Q32.32 fixed-point benchmark (`100,000 steps/sport`, full RK4 aerodynamics + swept CCD + ground/net/rim bounce + athlete locomotion, zero heap allocations).

Run locally:
```bash
cargo run --release --bin agon-bench
```

## Baseline — v0.1.0 (Apple M5 Max, 18-core `arm64_neon_dotprod`, Rust 1.100, `--release` fat LTO)

### Single-World 240 Hz Latency (`100,000 steps/sport`)

| Sport | `ns/step` | `steps/sec` | `% of 8.33 ms 120 Hz frame (2 substeps)` | Deterministic 100k FNV-1a Hash |
|---|---:|---:|---:|---|
| `basketball_nba_fiba` | **697.5 ns** | **1,433,770** | **0.0167%** | `0xb5c0680e519aee49` |
| `pickleball_usapa_2026` | **709.1 ns** | **1,410,257** | **0.0170%** | `0x555fbef77cc9327a` |
| `tennis_itf` | **720.0 ns** | **1,388,936** | **0.0173%** | `0x61a90c92e4c09f77` |
| `soccer_fifa` | **758.3 ns** | **1,318,760** | **0.0182%** | `0x916e9b60992731c5` |
| `football_nfl` | **1,133.8 ns** | **881,993** | **0.0272%** | `0xace1047b3200d923` |

### Multi-World ABAB Paired-Block Route Scaling (`cargo run --release --bin agon-bench -- --compare-routes`)

| Parallel Tennis Worlds (× 240 ticks) | Router Choice | Scalar Baseline | L1-Tiled SoA (1T) | Parallel SoA (18T) | Throughput | Speedup | Bit-Exact FNV-1a |
|---:|---|---:|---:|---:|---:|---:|---|
| **64 worlds** | `cpu_parallel_soa` | `698.2 ns/ws` | `698.8 ns/ws` | **`93.3 ns/ws`** | **10.72M steps/s** | **7.49×** | **PASS** |
| **512 worlds** | `cpu_parallel_soa` | `710.4 ns/ws` | `710.7 ns/ws` | **`87.8 ns/ws`** | **11.39M steps/s** | **8.09×** | **PASS** |
| **2,048 worlds** | `cpu_parallel_soa` | `787.3 ns/ws` | `751.0 ns/ws` | **`77.4 ns/ws`** | **12.92M steps/s** | **10.18×** | **PASS** |

*JS/TS mirror (`@kvnloo/agon`, Node 26 V8 TurboFan, float64 zero-GC hot loop): **241 ns/step** across 24,000 steps (`5.79 ms` total).*

## Open Optimization Targets (PRs Welcome!)

Every performance PR **must** preserve exact bit-identical `100k Hash` determinism (or explicitly document a versioned math-kernel improvement with full proof & empirical suite passing):

1. **Batch SoA Multi-World SIMD (`step_batch_8` / `step_batch_16`)**: Simulate 10,000+ parallel matches simultaneously for RL / humanoid sim2real / Monte Carlo analytics using ARM64 NEON & x86_64 AVX2.
2. **Branchless `Fixed64` trig / `sqrt_q64_64`**: Tighten inner RK4 aerodynamic loops without breaking Q32.32 determinism.
3. **WASM SIMD128 target (`crates/agon-wasm`)**: Sub-100 KB `.wasm` bundle matching native C-ABI hashes in the browser.
