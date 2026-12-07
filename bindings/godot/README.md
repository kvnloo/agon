# Godot 4.7 GDExtension Integration

Link `libagon.a` (iOS/macOS/Android) or `libagon.dylib` / `libagon.so` (editor hot-reload) and include [`agon_gdextension_bridge.h`](agon_gdextension_bridge.h) inside your `godot-cpp` GDExtension class.

Why Godot 4.7 + Agon:
- **Zero royalty (MIT engine + AGPLv3/commercial kernel)**
- **Native Metal + Vulkan subsampled images / Fragment Density Maps** on mobile TBDR GPUs
- **Frameless continuous rendering** via `AgonCourtNodeBridge::advance_frameless()` (`agon_world_eval_continuous`)
