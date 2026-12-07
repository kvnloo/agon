# Agon Cross-Engine & Multi-App Bindings

Agon exposes one zero-allocation C-ABI (`crates/agon/include/agon.h`) plus a zero-GC JavaScript/ESM mirror (`packages/agon-ts`) so every sports app — mobile, desktop, web, RL, or computer-vision coaching — shares the exact same deterministic physics & formally verified rules.

| Target / App Stack | Binding | Use Case |
|---|---|---|
| **Rust / `wgpu`** | `crates/agon` (direct Cargo dep) | Native bare-metal Metal 4 / Vulkan 1.3 apps, servers, CLI benchmarks |
| **WebAssembly (`wasm32` + SIMD128)** | [`../crates/agon-wasm/`](../crates/agon-wasm/README.md) (`docs/lab/agon_wasm.wasm`) | Bit-exact 64-bit FNV-1a native-parity browser/Node physics, GGPO rollback & formal rules across all 8 sports |
| **Web / Capacitor / React / Three.js** | `packages/agon-ts` (`@kvnloo/agon`) | Instant browser/mobile vertical slices, digital twins, interactive labs |
| **Python (CV / RL / Analytics)** | [`python/agon.py`](python/agon.py) (`ctypes` -> `libagon`) | Video-to-twin fitting, Gymnasium RL, `78M+` steps/sec batch rollouts (zero wheel build!) |
| **Godot 4.7 (MIT Primary Engine)** | [`godot/agon_gdextension_bridge.h`](godot/agon_gdextension_bridge.h) | Native iOS/Android/Desktop games with Vulkan subsampling & frameless Hermite rendering |
| **iOS Swift / Metal 4** | [`swift/AgonClient.swift`](swift/AgonClient.swift) | Native `CAMetalDisplayLink` 120 Hz mobile clients |
| **Unity (C# / Burst)** | [`unity/AgonNative.cs`](unity/AgonNative.cs) | C# `DllImport("agon")` P/Invoke drop-in |
| **Unreal Engine 5 (C++)** | [`unreal/AgonWorldSubsystem.h`](unreal/AgonWorldSubsystem.h) | Drop-in `UGameInstanceSubsystem` staticlib integration |

Build the native dynamic/static library once:

```bash
cargo build --release -p agon
```

Then run the live Python binding test:

```bash
python3 bindings/python/test_agon.py
```
