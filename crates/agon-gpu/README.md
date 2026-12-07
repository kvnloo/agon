# `agon-gpu` — Non-Authoritative GPU Batch Physics Engine

**Zero-dependency** GPU compute batch physics engine for **Agon** (`AGPL-3.0-or-later`), built for massively parallel non-authoritative workloads (**100M–4.7B+ world-steps/sec**): reinforcement learning self-play, player-twin parameter fitting, and Monte-Carlo shot-value search across all 8 shipped sports (Tennis, Pickleball, Soccer, American Football, Basketball, Padel, Table Tennis, Volleyball).

## Architecture & Strict Determinism Firewall

`agon-gpu` strictly enforces Agon's **Determinism Firewall** (`src/firewall.rs`):
- Every GPU execution requires a [`RolloutAuthorization`](src/firewall.rs) witness constructed from a `WorkloadRequest` with `require_bit_exact_rollback: false`.
- Requests with `require_bit_exact_rollback: true` are unconditionally rejected with `FirewallViolation::RollbackRequiresBitExactQ32` and directed to Agon's bit-exact Q32.32 backends (`crates/agon` / `crates/agon-wasm`).
- FP32 GPU trajectories carry verified bounded accuracy (`0.0015–0.0189 mm` max error across all 8 sports over 240 ticks) against the Q32.32 `agon` oracle and enforce strict bounce energy passivity (`0` passivity violations, `0` NaNs).

## Target Backends (Zero External Crates)

| Backend | Shader Source | Runtime Compilation / Execution |
|---|---|---|
| **Apple Metal** (`src/backend_metal.rs`) | [`shaders/agon_batch.metal`](shaders/agon_batch.metal) | Runtime MSL compile via `Metal.framework` (`MTLDevice::newLibraryWithSource:options:error:`, no offline `xcrun metal`), zero-copy `MTLResourceStorageModeShared`, hardware `GPUStartTime`/`GPUEndTime` timestamps |
| **Vulkan Compute** (`src/backend_vulkan.rs`) | [`shaders/agon_batch.comp`](shaders/agon_batch.comp) -> [`shaders/agon_batch.spv`](shaders/agon_batch.spv) | Dynamic `dlopen("libvulkan.so.1" / "libMoltenVK.dylib")` dispatching validated SPIR-V 1.0 binary |
| **NVIDIA CUDA** (`src/backend_cuda.rs`) | [`shaders/agon_batch.cu`](shaders/agon_batch.cu) | Dynamic `dlopen("libnvrtc.so" + "libcuda.so.1")` runtime PTX JIT + `cuLaunchKernel` |
| **WebGPU** | [`shaders/agon_batch.wgsl`](shaders/agon_batch.wgsl) | Standard WGSL `@compute @workgroup_size(64)` matching identical 256B/96B POD layouts |
| **CPU FP32 Reference** (`src/backend_cpu_fp32.rs`) | Exact Rust `f32` mirror | Differential GPU-vs-CPU shader validation + headless CI fallback (`is_hardware_gpu() == false`) |

## Quick Run

```bash
cargo test --release -p agon-gpu
cargo run --release -p agon-gpu --bin agon-gpu-bench
```

## License

Licensed under the **GNU Affero General Public License v3.0 or later (`AGPL-3.0-or-later`)**. See [`../../LICENSE`](../../LICENSE) and [`../../CLA.md`](../../CLA.md).
