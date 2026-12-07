// Unreal Engine 5 C++ drop-in subsystem header wrapping Agon's C-ABI (`agon.h`).
// Link `libagon.a` / `agon.lib` via your module's `Build.cs` PublicAdditionalLibraries.

#ifndef AGON_WORLD_SUBSYSTEM_H
#define AGON_WORLD_SUBSYSTEM_H

#include "../../crates/agon/include/agon.h"

namespace AgonUnreal
{
    struct FContinuousPose
    {
        double Pos[3];
        double Vel[3];
    };

    class FAgonWorldRunner
    {
    public:
        FAgonWorldRunner(uint8_t SportId, uint8_t SurfaceId, uint64_t Seed, uint32_t DisplayHz)
            : Hardware(agon_hardware_detect())
            , SimHz(agon_recommended_sim_hz(Hardware, DisplayHz))
            , Handle(agon_world_new_with_hz(SportId, SurfaceId, Seed, SimHz))
        {}

        ~FAgonWorldRunner()
        {
            if (Handle) { agon_world_free(Handle); Handle = nullptr; }
        }

        AgonStepSummary Tick(double DeltaSeconds, FContinuousPose& OutPose)
        {
            const double Dt = 1.0 / static_cast<double>(SimHz);
            Accum += (DeltaSeconds > 0.1 ? 0.1 : (DeltaSeconds < 0.0 ? 0.0 : DeltaSeconds));
            AgonStepSummary Summary{};
            uint32_t Steps = 0;
            while (Accum >= Dt && Steps < 16)
            {
                Summary = agon_world_step(Handle, 1);
                Accum -= Dt;
                ++Steps;
            }
            agon_world_eval_continuous(Handle, Accum / Dt, OutPose.Pos, OutPose.Vel);
            return Summary;
        }

    private:
        AgonHardwareProfile Hardware;
        uint32_t SimHz;
        double Accum = 0.0;
        AgonWorldHandle* Handle = nullptr;
    };
}

#endif /* AGON_WORLD_SUBSYSTEM_H */
