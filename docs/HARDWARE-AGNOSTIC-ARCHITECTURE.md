# Hardware-Agnostic & Self-Optimizing Engine Architecture

**Goal:** Run Agon at bare-metal efficiency across every target platform (iOS Metal 4, Android Vulkan/Adreno/Mali, macOS Apple Silicon, Windows/Linux x86 + NVIDIA/AMD, WebGPU/WASM) and every host game engine (**Godot 4.7**, **Unreal Engine 5**, **Unity**, or custom **Rust `wgpu`**) — while maximizing development velocity through automated **hill-climbable code generation and hardware-aware routing**.

---

## 1. First Principles: The Five Distinct Compute Regimes

A modern sports engine is **not** one homogeneous loop. Forcing a single language or processor unit to execute all five workloads causes either lock-in, GC stutter, or 10× wasted silicon:

| Regime | Target Latency / Throughput | Determinism Contract | Bottleneck (Roofline) | Optimal Language & Silicon |
|---|---|---|---|---|
| **1. Authoritative Match Physics (1v1 / 2v2, 240 Hz)** | `< 2 µs/step`, `0` heap allocs | **Strict bit-exact** (`Q32.32` + FNV-1a rollback hash) | Single-core IPC & L1 cache (`~1.8 KB` world state) | **Rust (`no_std`-style `crates/agon`)** compiled to native ARM64 / x86_64 / WASM staticlib via C-ABI (`agon.h`) |
| **2. Official Sport Rules & Laws** | `< 100 ns/event`, 0 rule bugs | **Mathematically proved** | Correctness, not FLOPs | **Bend 2.0.40 + Lean 4** (authoritative spec & machine-checked proofs) lowered to zero-branch **Rust `RuleKernel<P>`** |
| **3. Massive Parallel Rollouts (RL self-play, "train my friend's twin", Monte-Carlo shot-value search)** | `10M–500M world-steps/sec` | **Bit-exact CPU SoA** (`2..512` worlds) OR **FP32 GPU fast-path** (`512..1M` worlds, strictly walled off) | Memory bandwidth, SIMD/SIMT occupancy | **CPU SoA + Multi-Core** (`crates/agon/src/batch.rs`) -> **GPU Compute** via **CubeCL (Rust `#[cube]`)** or **AgonIR -> Metal/CUDA/Vulkan/WGSL** |
| **4. Real-Time Rendering, Cloth & Neural Shaders** | `< 8.33 ms` (120 Hz), flat `0.1%` lows | **Non-deterministic OK** (visual only; zero feedback to match state) | Mobile TBDR tile bandwidth & ALU/sampler throughput | **Khronos Slang** (write ONE shader -> Metal MSL, Vulkan SPIR-V, WGSL, CUDA + automatic differentiation) inside **Godot 4.7 / Unreal / Unity / `wgpu`** |
| **5. On-Device Neural AI & Global Control Plane** | `< 2 ms` inference; `< 20 ms` matchmaking | **Bounded / Non-deterministic OK** (policies emit discrete clamped `AthleteInput` commands into the deterministic kernel) | Mobile NPU/ANE TOPS (client); socket concurrency (server) | **Client:** tinygrad / ExecuTorch / CoreML (ANE) / QNN (Hexagon NPU). **Server:** **Go** (matchmaking, GGPO relay, telemetry, fleet autotuner orchestrator) |

### Honest Polyglot Boundaries (Where Mixing Languages *Hurts*)
Using the right language per layer only works if you respect FFI and runtime overhead:
- **Never put Go, Python, or JS inside the 120 Hz native client hot loop:** Go's garbage collector and `cgo` call overhead violate sub-millisecond `0.1%`-low frametime budgets. Go shines on the **server/fleet control plane** (GGPO relay, matchmaking, distributed hardware-benchmark farm), never inside mobile frame pacing.
- **Never run Bend/HVM interaction nets per 240 Hz client tick:** Bend 2 excels at **formal algebraic proofs, parity specs, and massively parallel pure reductions**, whereas marshaling 1.8 KB world structs across FFI 240 times/sec destroys L1 cache locality.
- **Keep one C-ABI boundary (`crates/agon/include/agon.h`):** Every host engine talks to Agon across a flat, zero-copy `#[repr(C)]` interface (`agon_world_step`, `agon_hardware_detect`, `agon_select_route`).

---

## 2. Host Game Engine Agnosticism (Godot 4.7 vs. Unreal 5 vs. Unity)

Because Agon owns all physics, rules, hardware routing, and equipment SI data behind `agon.h`, the host game engine becomes a **replaceable rendering, audio, and tooling shell**:

| Host Engine | Integration Seam | Strengths (2026) | License / Risk |
|---|---|---|---|
| **Godot 4.7 (Open-Source Primary Target)** | **GDExtension** (`libagon.a/.dylib/.so`) + **LibGodot** | MIT licensed (0% royalty), tiny footprint, native **Metal** + **Vulkan subsampled images / Fragment Density Maps** for mobile TBDR bandwidth, zero engine recompile needed for C/Rust extensions | **MIT** (0% royalty, full source ownership) |
| **Unreal Engine 5** | Thin C++ `UAgonSubsystem` plugin linking `libagon.a` | Highest-end cinematics, Nanite/Lumen tooling for flagship PC/console | 5% gross royalty > $1M; heavy mobile binary & thermal overhead |
| **Unity** | C# `DllImport("agon")` + Burst jobs | Mature mobile SDK/store ecosystem, URP mobile tooling | Commercial seat & runtime-policy risk |
| **Custom Rust `wgpu`** | Direct `agon` Cargo dependency | Minimum binary size, maximum bare-metal Metal 4 / Vulkan 1.3 control | Must build editor/scene/animation tooling yourself |

**Strategic Rule:** Build all core physics, rules, hardware routing, and shaders (`Khronos Slang`) renderer-agnostically so Godot 4.7 can ship with zero royalties, while Unreal or Unity remains a thin adapter away if a studio partnership ever requires it.

---

## 3. Stealing Tinygrad's Superpower: Algorithm vs. Schedule (`AgonIR`)

Maintaining 6 hand-written rewrites in Rust, C, CUDA, Metal, WGSL, and JS kills development velocity — every physics tweak causes silent backend drift.

George Hotz's **tinygrad** solved this for deep learning with three minimal ideas that transfer directly to sports physics:

1. **Universal Tiny IR (`UOp`):** Represent the **Algorithm** (aerodynamics, Magnus `ω × v`, drag crisis, swept CCD) ONCE as a tiny pure DAG of ~10–25 primitive operations (`ADD`, `SUB`, `MUL`, `DIV`, `SQRT`, `FMA`, `SELECT`).
2. **Rewrite Passes (`PatternMatcher` / `egg` e-graphs):** Separate *how* a kernel runs from *what* it computes — algebraic simplification, common subexpression elimination (CSE), FMA fusion, branch elimination (`SELECT` masking for SIMT warp coherence), AoS-to-SoA lane upcasting (`UPCAST`), and cache tiling (`LOCAL`).
3. **Empirical Search on Real Metal (`BEAM` + `AlphaEvolve` / `KernelFoundry` MAP-Elites):** Never guess tile sizes, vector widths, or register pressure by hand. Automatically generate candidate schedules/kernels, check strict equivalence against the canonical oracle, benchmark on real silicon with **ABAB paired-block interleaving** (Mytkowicz et al., ASPLOS 2009), and cache winning routes per chip!

A live, self-verifying Phase-1 prototype ships in [`tools/agon-ir/agon_ir.mjs`](../tools/agon-ir/agon_ir.mjs):
- Encodes the canonical 3D sport aerodynamic kernel (`g + (-k_d |v|)v + k_m(ω × v)`) in a tiny `UOp` DAG.
- Runs CSE + algebraic simplification + FMA fusion (`37 ops -> 32 FMA-fused ops`) with `< 1e-12` differential verification.
- Lowers the single DAG cleanly to **5 target backends**: `rust_q32`, `c99_soa`, `metal`, `cuda`, and `wgsl`.

---

## 4. Dual-Brain Intelligence: Deterministic vs. Non-Deterministic Routing

Agon splits hardware intelligence into **two cooperating brains** separated by a hard **Determinism Firewall**:

```text
                        ┌──────────────────────────────────────────────┐
                        │  OFFLINE / FLEET NON-DETERMINISTIC BRAIN     │
                        │  AgonEvolve (AlphaEvolve + tinygrad BEAM +   │
                        │  KernelFoundry MAP-Elites + egg e-graphs)    │
                        │  Generates Rust SIMD / CubeCL / Slang kernels│
                        └──────────────────────┬───────────────────────┘
                                               │ MUST PASS:
                                               │ 1. Zero-warn compile
                                               │ 2. Bit-exact FNV-1a (or bounded FP32)
                                               │ 3. Bend 2.0.40 + Prover (46 laws)
                                               │ 4. ABAB paired-block speedup > null band
                                               ▼
┌────────────────────────────────────────────────────────────────────────────────┐
│                        SIGNED HARDWARE ROUTE TABLE                             │
├──────────────────────────────────────┬─────────────────────────────────────────┤
│ BRAIN 1: DETERMINISTIC ROUTER        │ BRAIN 2: ADAPTIVE RUNTIME ROUTER        │
│ (`crates/agon/src/hardware.rs`)      │ (`AdaptiveRuntimeRouter` in hardware.rs)│
│                                      │                                         │
│ Cold-boot probe (<0.1 ms):           │ Live telemetry (every ~1 s):            │
│ • CPU ISA (NEON/AVX2/AVX-512/WASM)   │ • 0.1%-low frametime vs 8.33 ms budget  │
│ • Core count & cache line (64/128 B) │ • Thermal pressure / clock throttle     │
│ • Unified memory & GPU family        │                                         │
│                                      │ Controls NON-AUTHORITATIVE knobs ONLY:  │
│ Routes authoritative work ONLY to:   │ • AI lookahead rollouts (128 -> 16)     │
│ • ScalarQ32       (1-2 worlds)       │ • MetalFX / GSR render scale (100->70%) │
│ • CpuSoaSimd      (3-15 worlds)      │ • Neural IK offload (GPU -> ANE/NPU)    │
│ • CpuParallelSoa  (16+ bit-exact)    │                                         │
│                                      │ ==== HARD DETERMINISM FIREWALL ====     │
│ Routes non-auth RL (512+ worlds) to: │ NEVER alters dt=1/240, Q32.32 physics,  │
│ • GpuComputeBatch (CubeCL / Slang)   │ or RuleKernel scoring transitions!      │
└──────────────────────────────────────┴─────────────────────────────────────────┘
```

### Why This Maximizes Both Velocity and Safety
- **Creative/Non-Deterministic Search Offline (`AgonEvolve`):** LLMs + MAP-Elites + BEAM search can freely invent wild SIMD/GPU optimizations in Rust, CubeCL, C, or Slang overnight on a device farm (Mac Studio M5 Max, Snapdragon S25, Linux RTX). Bad mutations die silently at the compile/FNV-1a/ABAB gate.
- **Deterministic Dispatch Online (`select_execution_plan`):** Shipping devices never compile untrusted AI code on the fly and never desync GGPO rollback. They run the cold-boot `HardwareProfile::detect()` fingerprint and pick the verified route from the signed table.
- **Adaptive Resilience Online (`AdaptiveRuntimeRouter`):** Mobile SoCs throttle after 4 minutes in summer heat. A hysteresis-guarded adaptive controller sheds render scale (`100% -> 70%`), cuts non-authoritative AI rollout depth (`128 -> 16`), and shifts neural IK to the ANE/Hexagon NPU **before** 120 Hz `0.1%` lows ever drop — with zero risk of match desync.

---

## 5. Decoupling the Three Clocks: Rate-Agnostic Sim & Frameless Displays (2026 -> 2036)

Hardcoding `240 Hz` would artificially cap a 2036 **8K @ 1,000 Hz + H100** rig, while naive variable-`dt` physics ("`dt = frame_time`") breaks determinism, multiplayer rollback, and bounce physics consistency across devices.

Agon solves this by decoupling **three clocks** cleanly:

1. **Display / Render Clock (100% Frameless Continuous Time):** `WorldState::evaluate_continuous(alpha)` (and C-ABI `agon_world_eval_continuous`) evaluates exact **Cubic Hermite `C¹` splines** over `(prev_ball_pos, prev_ball_vel, ball.pos, ball.vel)` at ANY continuous photon scanout timestamp `alpha ∈ [0, 1]` (switching cleanly to linear interpolation on collision ticks to avoid spline overshoot). On a **150 mph spinning tennis serve**, 240 Hz sim sampled framelessly at **1,000 Hz** matches a **10,000 Hz ground-truth RK4 trajectory to `0.1154 mm` max error** (~1 hair width).
2. **Hardware-Negotiated Deterministic Simulation Clock (`WorldState::with_sim_hz`, `60..=20,000 Hz`):** `HardwareProfile::recommended_sim_hz(display_hz)` automatically scales simulation cadence to silicon & display rate — `240 Hz` on a 120 Hz phone, `480 Hz` on a 240 Hz desktop, and **`2,000 Hz` (`0.5 ms` input quanta)** on an 8K @ 1,000 Hz rig. Measured live on Apple M5 Max: `1,000 Hz` costs **`756 ns/step` (`0.076%` of a 1.0 ms frame)** and converges with `2,000 Hz` to **`0.0170 mm`** over 0.5 s of flight + bounce.
3. **Cross-Play Match Clock (`negotiate_match_sim_hz`):** When an 8K 1,000 Hz desktop plays a 120 Hz phone over GGPO rollback, both peers negotiate the highest mutually-sustainable canonical `sim_hz` (`240 Hz`) so FNV-1a hashes stay 100% bit-identical — while the 1,000 Hz rig STILL renders **completely frameless at 1,000 FPS**!

---

## 6. Live Verified Phase-1 Implementation & M5 Max ABAB Benchmarks

Implemented and live-verified in `crates/agon` (zero external runtime dependencies):
- [`crates/agon/src/hardware.rs`](../crates/agon/src/hardware.rs) — `HardwareProfile::detect()`, `select_execution_plan()`, Determinism Firewall, `AdaptiveRuntimeRouter`.
- [`crates/agon/src/batch.rs`](../crates/agon/src/batch.rs) — `BallSoaView`, `WorldBatch::step_scalar`, `step_soa_tiled`, `step_parallel`, `step_with_plan`.
- [`crates/agon/include/agon.h`](../crates/agon/include/agon.h) — C-ABI `agon_hardware_detect()` and `agon_select_route()`.
- [`crates/agon/tests/hardware_routing.rs`](../crates/agon/tests/hardware_routing.rs) — Proves Determinism Firewall, adaptive thermal hysteresis, FFI round-trip, and **100% bit-exact FNV-1a parity across all 5 sports**.

Measured live via **ABAB paired-block interleaving** (`cargo run --release --bin agon-bench -- --compare-routes`) on Apple M5 Max (`aarch64`, `arm64_neon_dotprod`, `18 cores`, `128B cache line`, `unified_mem=true`):

| Parallel Tennis Worlds (× 240 ticks) | Router Choice | Scalar Baseline | L1-Tiled SoA (1T) | Parallel SoA (18T) | Throughput | Speedup | Bit-Exact Hash |
|---:|---|---:|---:|---:|---:|---:|---|
| **64 worlds** (15,360 world-steps) | `cpu_parallel_soa` | `698.2 ns/ws` | `698.8 ns/ws` | **`93.3 ns/ws`** | **10.72M steps/s** | **7.49×** | **PASS (FNV-1a)** |
| **512 worlds** (122,880 world-steps) | `cpu_parallel_soa` | `710.4 ns/ws` | `710.7 ns/ws` | **`87.8 ns/ws`** | **11.39M steps/s** | **8.09×** | **PASS (FNV-1a)** |
| **2,048 worlds** (491,520 world-steps) | `cpu_parallel_soa` | `787.3 ns/ws` | `751.0 ns/ws` | **`77.4 ns/ws`** | **12.92M steps/s** | **10.18×** | **PASS (FNV-1a)** |

---

## 7. Phased Evolution Roadmap

1. **Phase 1 (Shipped in v0.1):** Live `HardwareProfile::detect()`, Determinism Firewall, `WorldBatch` bit-exact multi-core SoA (`12.92M steps/sec` on M5 Max), `AdaptiveRuntimeRouter`, C-ABI routing hooks, and `AgonIR` 5-target prototype (`rust_q32`, `c99_soa`, `metal`, `cuda`, `wgsl`).
2. **Phase 2 (v0.2 — GPU Compute & Explicit SIMD):** Add `crates/agon-gpu` built on **CubeCL (`#[cube]`)** compiling one Rust batch physics kernel to Metal, Vulkan, CUDA, and WebGPU for `100M+ steps/sec` RL / twin training; add explicit `std::arch` NEON/AVX2 wide-lane SoA inner loops (`step_4_q32` / `step_8_q32`).
3. **Phase 3 (v0.3 — Automated `AgonEvolve` Device-Farm Hill-Climber):** Stand up a Go orchestrator driving real target nodes (Apple Silicon, Android Snapdragon, Linux x86/NVIDIA) running `AlphaEvolve` + `KernelFoundry` MAP-Elites + ABAB paired-block promotion directly into PRs with signed route tables.
4. **Phase 4 (v0.4 — Godot 4.7 GDExtension + Khronos Slang Shaders):** Ship `crates/agon-godot` linking `libagon` directly into Godot 4.7 Mobile (`RenderingDevice` Vulkan subsampling + Metal) with unified Slang PBR + differentiable shaders.
