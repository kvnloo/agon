// Godot 4.7 GDExtension minimal C++ bridge wrapping Agon's C-ABI (`agon.h`).
// Link against `libagon.a` / `libagon.dylib` / `libagon.so` built via `cargo build --release -p agon`.
//
// Usage inside a Godot `Node3D::_process(delta)` / `_physics_process`:
//   1. Query `agon_hardware_detect()` + `agon_recommended_sim_hz(display_hz)` at boot.
//   2. Step authoritative simulation with fixed `1 / sim_hz` ticks (`agon_world_step_with_input`).
//   3. Sample `agon_world_eval_continuous(world, alpha, pos, vel)` every render frame so
//      60 Hz, 120 Hz ProMotion, 240 Hz, and 1000 Hz displays render 100% framelessly.

#ifndef AGON_GDEXTENSION_BRIDGE_H
#define AGON_GDEXTENSION_BRIDGE_H

#include "../../crates/agon/include/agon.h"

namespace agon_godot {

class AgonCourtNodeBridge {
public:
    AgonCourtNodeBridge(uint8_t sport_id, uint8_t surface_id, uint64_t seed, uint32_t display_hz)
        : hw_(agon_hardware_detect()),
          sim_hz_(agon_recommended_sim_hz(hw_, display_hz)),
          dt_sec_(1.0 / static_cast<double>(sim_hz_)),
          accum_sec_(0.0),
          world_(agon_world_new_with_hz(sport_id, surface_id, seed, sim_hz_)) {}

    ~AgonCourtNodeBridge() {
        if (world_) {
            agon_world_free(world_);
            world_ = nullptr;
        }
    }

    AgonCourtNodeBridge(const AgonCourtNodeBridge&) = delete;
    AgonCourtNodeBridge& operator=(const AgonCourtNodeBridge&) = delete;

    uint32_t sim_hz() const { return sim_hz_; }
    const AgonHardwareProfile& hardware() const { return hw_; }

    /// Advance fixed-step simulation and return frameless continuous render pose `(pos, vel)`.
    AgonStepSummary advance_frameless(
        double frame_delta_sec,
        uint8_t athlete_idx,
        const AgonAthleteInputFfi& input,
        double out_render_pos[3],
        double out_render_vel[3],
        uint32_t max_substeps = 16
    ) {
        double clamped = frame_delta_sec > 0.1 ? 0.1 : (frame_delta_sec < 0.0 ? 0.0 : frame_delta_sec);
        accum_sec_ += clamped;
        AgonStepSummary summary{};
        uint32_t steps = 0;
        while (accum_sec_ >= dt_sec_ && steps < max_substeps) {
            summary = agon_world_step_with_input(world_, athlete_idx, input, 1);
            accum_sec_ -= dt_sec_;
            steps++;
        }
        double alpha = accum_sec_ / dt_sec_;
        agon_world_eval_continuous(world_, alpha, out_render_pos, out_render_vel);
        return summary;
    }

private:
    AgonHardwareProfile hw_;
    uint32_t sim_hz_;
    double dt_sec_;
    double accum_sec_;
    AgonWorldHandle* world_;
};

}  // namespace agon_godot

#endif  // AGON_GDEXTENSION_BRIDGE_H
