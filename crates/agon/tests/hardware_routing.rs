//! Tests for Hardware Fingerprinting, Determinism Firewall, Adaptive Thermal Router,
//! and Bit-Exact Multi-Core / SoA Batch Parity across all 5 sports.

use agon::ffi::{agon_hardware_detect, agon_select_route};
use agon::{
    AcceleratorKind, AdaptiveRuntimeRouter, ExecutionRoute, HardwareProfile, RuntimeTelemetry,
    SimdTier, SportId, Vec3Fixed, WorkloadRequest, WorldBatch, select_execution_plan,
};

#[test]
fn hardware_fingerprint_and_ffi_roundtrip() {
    let hw = HardwareProfile::detect();
    let hw_ffi = agon_hardware_detect();
    assert_eq!(hw, hw_ffi);
    assert!(hw.logical_cores >= 1);
    assert!(hw.cache_line_bytes >= 64);
    assert!(hw.preferred_soa_tile >= 8);

    let req = WorkloadRequest {
        world_count: 1,
        steps_per_call: 2,
        require_bit_exact_rollback: true,
        frame_budget_us: 8_333,
    };
    let plan = agon_select_route(hw, req);
    assert_eq!(plan.route, ExecutionRoute::ScalarQ32);
    assert!(plan.bit_exact_guaranteed);
}

#[test]
fn determinism_firewall_never_routes_rollback_to_fp32_gpu() {
    let apple_m5 = HardwareProfile {
        arch_id: 1,
        simd_tier: SimdTier::ArmNeonDotProd,
        accelerator: AcceleratorKind::AppleMetal,
        unified_memory: true,
        logical_cores: 16,
        cache_line_bytes: 128,
        preferred_soa_tile: 32,
    };

    // Authoritative rollback requested with 10,000 worlds -> MUST stay on bit-exact CPU parallel SoA
    let auth_plan = select_execution_plan(
        &apple_m5,
        &WorkloadRequest {
            world_count: 10_000,
            steps_per_call: 240,
            require_bit_exact_rollback: true,
            frame_budget_us: 0,
        },
    );
    assert_eq!(auth_plan.route, ExecutionRoute::CpuParallelSoa);
    assert!(auth_plan.bit_exact_guaranteed);
    assert!(auth_plan.route.is_bit_exact_rollback_safe());

    // Non-authoritative RL training with 4,096 worlds -> unlocks GPU compute batch!
    let rl_plan = select_execution_plan(
        &apple_m5,
        &WorkloadRequest {
            world_count: 4_096,
            steps_per_call: 240,
            require_bit_exact_rollback: false,
            frame_budget_us: 0,
        },
    );
    assert_eq!(rl_plan.route, ExecutionRoute::GpuComputeBatch);
    assert!(!rl_plan.bit_exact_guaranteed);
}

#[test]
fn soa_tiled_and_parallel_batch_are_bit_exact_with_scalar_across_all_5_sports() {
    let hw = HardwareProfile::detect();
    let threads = (hw.logical_cores as usize).clamp(2, 8);

    for &sport in &SportId::ALL {
        let mut b_scalar = WorldBatch::new(sport, None, 64, 0xA60_999);
        b_scalar.launch_fan(
            Vec3Fixed::from_f64(-4.0, 2.0, 0.2),
            Vec3Fixed::from_f64(22.0, 5.0, -0.4),
            Vec3Fixed::from_f64(0.0, 18.0, -140.0),
        ).unwrap();
        let mut b_soa = b_scalar.clone();
        let mut b_par = b_scalar.clone();

        b_scalar.step_scalar(120);
        b_soa.step_soa_tiled(120, 16);
        b_par.step_parallel(120, threads);

        let h_scalar = b_scalar.batch_state_hash();
        let h_soa = b_soa.batch_state_hash();
        let h_par = b_par.batch_state_hash();

        assert_eq!(
            h_scalar, h_soa,
            "SoA tiled hash diverged from scalar in {:?}",
            sport
        );
        assert_eq!(
            h_scalar, h_par,
            "Parallel multi-core hash diverged from scalar in {:?}",
            sport
        );
        assert!(b_par.soa.sum_translational_speed_sq_f64().is_finite());
    }
}

#[test]
fn adaptive_thermal_router_sheds_without_oscillation_and_recovers() {
    let mobile_soc = HardwareProfile {
        arch_id: 1,
        simd_tier: SimdTier::ArmNeonDotProd,
        accelerator: AcceleratorKind::VulkanCompute,
        unified_memory: true,
        logical_cores: 8,
        cache_line_bytes: 64,
        preferred_soa_tile: 32,
    };

    let mut router = AdaptiveRuntimeRouter::new();

    // Nominal 120 Hz headroom: stays at Ultra (tier 3, 128 AI rollouts, 100% scale)
    let b0 = router.update(
        &mobile_soc,
        RuntimeTelemetry {
            frametime_p999_ms: 5.5,
            target_budget_ms: 8.333,
            thermal_pressure: 0.25,
        },
    );
    assert_eq!(b0.quality_tier, 3);
    assert_eq!(b0.ai_rollout_worlds, 128);
    assert_eq!(b0.render_scale_pct, 100);
    assert!(!b0.offload_ai_to_npu);

    // Thermal spike -> immediately sheds to tier 2 & offloads AI inference to NPU
    let b1 = router.update(
        &mobile_soc,
        RuntimeTelemetry {
            frametime_p999_ms: 7.9,
            target_budget_ms: 8.333,
            thermal_pressure: 0.82,
        },
    );
    assert_eq!(b1.quality_tier, 2);
    assert_eq!(b1.ai_rollout_worlds, 64);
    assert!(b1.offload_ai_to_npu);

    // Single cool window must NOT immediately thrash back up (cooldown + 4-window hysteresis)
    let b_cool1 = router.update(
        &mobile_soc,
        RuntimeTelemetry {
            frametime_p999_ms: 4.5,
            target_budget_ms: 8.333,
            thermal_pressure: 0.30,
        },
    );
    assert_eq!(b_cool1.quality_tier, 2);

    // Sustained cool windows recover cleanly back to tier 3
    let mut b_rec = b_cool1;
    for _ in 0..8 {
        b_rec = router.update(
            &mobile_soc,
            RuntimeTelemetry {
                frametime_p999_ms: 4.5,
                target_budget_ms: 8.333,
                thermal_pressure: 0.30,
            },
        );
    }
    assert_eq!(b_rec.quality_tier, 3);
}
