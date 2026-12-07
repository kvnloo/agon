# Agon Roadmap & Capability Matrix

Every `Shipped` cell below is backed by live code and passing tests in this repository. Planned items are explicitly marked `Planned`.

## Core Capabilities vs. General-Purpose Engines

| Capability | Agon (v0.2.0) | General Rigid-Body Engines (Rapier / Jolt / PhysX) | MuJoCo |
|---|---|---|---|
| **240 Hz–10 kHz Q32.32 Cross-Platform Determinism** | **Shipped** (`Fixed64` + FNV-1a `world_state_hash`) | Partial (float determinism requires strict flags/arch) | Float64 (not fixed-point rollback-hashed) |
| **Sport-Specific Aerodynamics** (Magnus, drag crisis, knuckleball, prolate spiral, shuttlecock turnover, seam-shifted wake, dimple boundary layer) | **Shipped** (11 sports in `physics.rs` & `simd_q32.rs`) | Custom user code required | Custom user code required |
| **Sport-Specific Colliders** (swept net cord/post, glass/mesh walls, rim torus gear-effect, glass backboard, suspended net) | **Shipped** (zero-tunneling swept CCD) | Generic meshes/primitives only | Generic geoms only |
| **Formally Verified Official Sport Rules** (Bend 2.0.40 + Exhaustive Reachability + Lean 4) | **Shipped** (60 Bend laws + 45 exhaustive invariants) | Not included | Not included |
| **Open Historical Equipment SI Database** (1975–2025 rackets & era rules) | **Shipped** (42 frames across 15 brands) | Not included | Not included |
| **Zero-Dep C-ABI (`agon.h`)** (Swift / Kotlin JNI / C++ / Unity) | **Shipped** | Available (C++/Rust bindings) | Available (C API) |
| **Zero-GC JS/TS Mirror (`@kvnloo/agon`)** | **Shipped** (`241 ns/step`, static AST zero-GC test) | WASM wrappers available | WASM port available |
| **Batch SoA Multi-World SIMD (`step_4_q32`)** | **Shipped** (`Fixed64x4` explicit ARM64 NEON & x86_64 AVX2+FMA SoA + lock-free multi-core work-stealing, **`113.6M bit-exact steps/s`** on M5 Max) | Varies | MJX (JAX/GPU) |
| **Rust -> WASM (`crates/agon-wasm`, SIMD128)** | **Shipped** (`316 KB`, 0 imports, bit-exact 64-bit FNV-1a parity vs native across all 11 sports + raw-Q32 rollback ABI) | Shipped (Rapier WASM) | Shipped |
| **Interactive 11-Sport Browser Trajectory Lab (`docs/lab/`)** | **Shipped** (Zero-dep HTML5/ESM + prebuilt `agon_wasm.wasm`, 33 empirical presets, ghost overlay & live 1.1M-step oracle) | Separate demos | Separate demos |
| **Non-Authoritative GPU Compute (`crates/agon-gpu`)** | **Shipped** (Zero-dep Apple Metal / Vulkan SPIR-V / CUDA / WGSL, `4.73B steps/s` kernel on M5 Max, `0.0015–0.115 mm` across all 11 sports vs Q32.32 oracle, strict Determinism Firewall) | PhysX GPU | MJX (JAX/GPU) |
| **GGPO Cross-Play Relay & Matchmaker (`services/agon-relay`)** | **Shipped** (Zero-dep Go UDP + RFC 6455 WebSocket relay, `negotiate_match_sim_hz`, NAT rebinding, live FNV-1a Desync Auditor, `0` desyncs across Native UDP <-> WASM WS) | External netcode required | Not included |
| **Python / Gymnasium Bindings (`crates/agon-py`, PyO3)** | **Planned** (v0.3; zero-dep `bindings/python` `ctypes` shipped at `89.2M steps/s`) | Community bindings | First-class |
| **Godot 4 GDExtension (`crates/agon-godot`)** | **Planned** (v0.3; C++17 `bindings/godot` bridge shipped) | Jolt built into Godot 4 | Community |
| **Additional Community Sports** (Squash, Cricket, Ice Hockey, Rugby) | **Packs #1 & #2 Shipped** (11 sports including Badminton BWF, Baseball MLB, Golf USGA; open for Pack #3 via 1-PR `_template/`) | N/A | N/A |

## Release Milestones

- **v0.2.0 (Shipped — 2026-12-07):**
  - 8 formally verified sports (Community Sports Pack #1: Padel FIP, Table Tennis ITTF, Volleyball FIVB) + `MAX_ATHLETES = 22` team physics.
  - `crates/agon-wasm` (`wasm32-unknown-unknown + SIMD128`) bit-exact native parity + zero-dep Interactive 8-Sport Trajectory Lab (`docs/lab/`).
  - `crates/agon-gpu` (Apple Metal / Vulkan SPIR-V / CUDA / WGSL) + explicit ARM64 NEON / x86_64 AVX2 `step_4_q32` SoA (`113.6M` bit-exact steps/s CPU).
  - Deterministic GGPO Rollback RingBuffer + zero-dep Go UDP/WebSocket cross-play relay (`services/agon-relay`).
- **v0.3.0 (In Progress):**
  - **Shipped:** Community Sports Pack #2 — Badminton (BWF shuttlecock turnover drag), Baseball (MLB seam-shifted wake), and Golf (USGA dimple aerodynamics) -> **11 formally verified sports** (`60` Bend laws, `45` BFS invariants, 11-sport Metal GPU & WASM Lab).
  - `crates/agon-py` PyO3 wheel (`pip install agon-sim`) & `crates/agon-godot` prebuilt GDExtension packages.
  - 8-wide AVX-512 / SVE2 `step_8_q32` SoA and open broadcast/wind-tunnel trajectory CSV corpus in `validation/`.
