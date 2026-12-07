# Agon Roadmap & Capability Matrix

Every `Shipped` cell below is backed by live code and passing tests in this repository. Planned items are explicitly marked `Planned`.

## Core Capabilities vs. General-Purpose Engines

| Capability | Agon (v0.1.0) | General Rigid-Body Engines (Rapier / Jolt / PhysX) | MuJoCo |
|---|---|---|---|
| **240 Hz Q32.32 Cross-Platform Determinism** | **Shipped** (`Fixed64` + FNV-1a `world_state_hash`) | Partial (float determinism requires strict flags/arch) | Float64 (not fixed-point rollback-hashed) |
| **Sport-Specific Aerodynamics** (Magnus, drag crisis, knuckleball, prolate spiral) | **Shipped** (8 sports in `physics.rs` & `simd_q32.rs`) | Custom user code required | Custom user code required |
| **Sport-Specific Colliders** (swept net cord/post, glass/mesh walls, rim torus gear-effect, glass backboard) | **Shipped** (zero-tunneling swept CCD) | Generic meshes/primitives only | Generic geoms only |
| **Formally Verified Official Sport Rules** (Bend 2.0.40 + Exhaustive Reachability + Lean 4) | **Shipped** (45 Bend laws + 36 exhaustive invariants) | Not included | Not included |
| **Open Historical Equipment SI Database** (1975–2025 rackets & era rules) | **Shipped** (42 frames across 15 brands) | Not included | Not included |
| **Zero-Dep C-ABI (`agon.h`)** (Swift / Kotlin JNI / C++ / Unity) | **Shipped** | Available (C++/Rust bindings) | Available (C API) |
| **Zero-GC JS/TS Mirror (`@kvnloo/agon`)** | **Shipped** (`241 ns/step`, static AST zero-GC test) | WASM wrappers available | WASM port available |
| **Batch SoA Multi-World SIMD (`step_4_q32`)** | **Shipped** (`Fixed64x4` explicit ARM64 NEON & x86_64 AVX2+FMA SoA + lock-free multi-core work-stealing, **`113.6M bit-exact steps/s`** on M5 Max) | Varies | MJX (JAX/GPU) |
| **Rust -> WASM (`crates/agon-wasm`, SIMD128)** | **Shipped** (260 KB, 0 imports, bit-exact 64-bit FNV-1a parity vs native across all 8 sports) | Shipped (Rapier WASM) | Shipped |
| **Non-Authoritative GPU Compute (`crates/agon-gpu`)** | **Shipped** (Zero-dep Apple Metal / Vulkan SPIR-V / CUDA / WGSL, `4.65B steps/s` on M5 Max, `< 0.02 mm` vs Q32.32 oracle, strict Determinism Firewall) | PhysX GPU | MJX (JAX/GPU) |
| **GGPO Cross-Play Relay & Matchmaker (`services/agon-relay`)** | **Shipped** (Zero-dep Go UDP + RFC 6455 WebSocket relay, `negotiate_match_sim_hz`, NAT rebinding, live FNV-1a Desync Auditor, `0` desyncs across Native UDP <-> WASM WS) | External netcode required | Not included |
| **Python / Gymnasium Bindings (`crates/agon-py`, PyO3)** | **Planned** (v0.2; zero-dep `bindings/python` `ctypes` shipped at `78.0M steps/s`) | Community bindings | First-class |
| **Godot 4 GDExtension (`crates/agon-godot`)** | **Planned** (v0.3; C++17 `bindings/godot` bridge shipped) | Jolt built into Godot 4 | Community |
| **Additional Community Sports** (Badminton, Squash, Golf, Baseball, Cricket) | **Pack #1 Shipped** (Padel, Table Tennis & Volleyball; 1-PR `_template/` ready for Pack #2) | N/A | N/A |

## Near-Term Milestones

- **v0.2 — High-Throughput Simulation & Multi-Language Bindings**
  - `crates/agon-wasm`: `wasm32-unknown-unknown` build guaranteeing exact FNV-1a hash parity with native Rust in browsers.
  - `crates/agon-py`: PyO3 bindings (`pip install agon-sim`) with vectorized multi-world stepping for RL & humanoid sim2real.
  - SIMD SoA batch stepping (`step_batch_8`) for 10,000+ parallel matches per second on CPU.
- **v0.3 — Game Engine Plugins & Open Empirical Telemetry**
  - `crates/agon-godot`: drop-in Godot 4 GDExtension node.
  - Open broadcast/wind-tunnel trajectory CSV corpus in `validation/` with automated cm-error regression tracking.
  - Interactive browser trajectory lab published via GitHub Pages.
