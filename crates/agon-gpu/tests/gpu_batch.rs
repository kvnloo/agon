//! Exhaustive integration, Determinism Firewall, SPIR-V/shader integrity, Q32.32 oracle accuracy,
//! multi-sport collider, and Apple M5 Max Metal GPU throughput verification tests for `agon-gpu`.

use core::mem::{align_of, offset_of, size_of};

use agon::{
    AcceleratorKind, ExecutionRoute, HardwareProfile, PHYSICS_HZ, SimdTier, SportId, SurfaceKind,
    Vec3Fixed, WorkloadRequest, WorldBatch, WorldState, select_execution_plan,
};
use agon_gpu::{
    AGON_BATCH_CUDA, AGON_BATCH_GLSL, AGON_BATCH_MSL, AGON_BATCH_SPIRV_BYTES, AGON_BATCH_WGSL,
    FirewallViolation, GpuBackendKind, GpuBatchEngine, GpuBatchSession, GpuSportParams,
    GpuWorldState, RolloutAuthorization, SPIRV_MAGIC, canonical_launch_for_sport,
    compare_against_q32_oracle, validate_spirv,
};

#[test]
fn determinism_firewall_blocks_authoritative_rollback_and_empty_workloads() {
    let m5 = HardwareProfile {
        arch_id: 1,
        simd_tier: SimdTier::ArmNeonDotProd,
        accelerator: AcceleratorKind::AppleMetal,
        unified_memory: true,
        logical_cores: 18,
        cache_line_bytes: 128,
        preferred_soa_tile: 32,
    };

    // Negative control / sabotage test: authoritative GGPO rollback MUST be rejected by the Firewall!
    let auth_req = WorkloadRequest {
        world_count: 65_536,
        steps_per_call: 240,
        require_bit_exact_rollback: true,
        frame_budget_us: 0,
    };
    let err = RolloutAuthorization::authorize(&m5, &auth_req)
        .expect_err("Determinism Firewall MUST reject require_bit_exact_rollback=true!");
    assert_eq!(
        err,
        FirewallViolation::RollbackRequiresBitExactQ32 {
            recommended_route: ExecutionRoute::CpuParallelSoa,
            world_count: 65_536,
            steps_per_call: 240,
        }
    );

    // Confirm router also guarantees bit-exact CPU route for rollback
    let plan = select_execution_plan(&m5, &auth_req);
    assert_eq!(plan.route, ExecutionRoute::CpuParallelSoa);
    assert!(plan.bit_exact_guaranteed);

    // Empty workload rejected
    assert_eq!(
        RolloutAuthorization::non_authoritative_rl(&m5, 0, 240),
        Err(FirewallViolation::EmptyWorkload)
    );
    assert_eq!(
        RolloutAuthorization::non_authoritative_rl(&m5, 1024, 0),
        Err(FirewallViolation::EmptyWorkload)
    );

    // Non-authoritative RL workload passes Firewall and unlocks GPU compute routing
    let ok = RolloutAuthorization::non_authoritative_rl(&m5, 4_096, 240)
        .expect("non-authoritative RL rollout must pass Firewall");
    assert!(ok.router_prefers_gpu());
    assert_eq!(ok.router_plan().route, ExecutionRoute::GpuComputeBatch);
    assert!(!ok.router_plan().bit_exact_guaranteed);
    assert!(!RolloutAuthorization::BIT_EXACT_ROLLBACK_SAFE);
    assert!(!GpuWorldState::BIT_EXACT_ROLLBACK_SAFE);
    assert!(!GpuBatchSession::BIT_EXACT_ROLLBACK_SAFE);
    assert!(GpuBackendKind::AppleMetal.is_hardware_gpu());
    assert!(GpuBackendKind::VulkanCompute.is_hardware_gpu());
    assert!(GpuBackendKind::NvidiaCuda.is_hardware_gpu());
    assert!(!GpuBackendKind::CpuFp32Reference.is_hardware_gpu());
}

#[test]
fn pod_abi_layout_and_multi_target_shader_integrity() {
    // Exact POD ABI invariants shared identically across Rust, MSL, GLSL std430, CUDA, WGSL
    assert_eq!(size_of::<GpuSportParams>(), 288);
    assert_eq!(align_of::<GpuSportParams>(), 16);
    assert_eq!(offset_of!(GpuSportParams, dt), 16);
    assert_eq!(offset_of!(GpuSportParams, mass_kg), 32);
    assert_eq!(offset_of!(GpuSportParams, surface_cor), 80);
    assert_eq!(offset_of!(GpuSportParams, net_present), 112);
    assert_eq!(offset_of!(GpuSportParams, hoop_present), 144);
    assert_eq!(offset_of!(GpuSportParams, goal_present), 200);

    assert_eq!(size_of::<GpuWorldState>(), 96);
    assert_eq!(align_of::<GpuWorldState>(), 16);
    assert_eq!(offset_of!(GpuWorldState, vx), 16);
    assert_eq!(offset_of!(GpuWorldState, wx), 32);
    assert_eq!(offset_of!(GpuWorldState, ox), 48);
    assert_eq!(offset_of!(GpuWorldState, shot_ox), 64);
    assert_eq!(offset_of!(GpuWorldState, net_crossings), 80);

    // Validate compiled SPIR-V 1.0 compute module header
    let hdr = validate_spirv(AGON_BATCH_SPIRV_BYTES).expect("embedded SPIR-V must validate");
    assert_eq!(hdr.magic, SPIRV_MAGIC);
    assert_eq!(hdr.version_major, 1);
    assert!(hdr.word_count > 100);

    // Sabotage check: corrupting SPIR-V magic must fail validation
    let mut bad = AGON_BATCH_SPIRV_BYTES[..32].to_vec();
    bad[0] ^= 0xFF;
    assert!(validate_spirv(&bad).is_err());

    // Confirm all 4 target shader sources embed the expected entry points
    assert!(AGON_BATCH_MSL.contains("kernel void agon_batch_step"));
    assert!(AGON_BATCH_GLSL.contains("#version 450") && AGON_BATCH_GLSL.contains("void main()"));
    assert!(AGON_BATCH_CUDA.contains("extern \"C\" __global__ void agon_batch_step"));
    assert!(AGON_BATCH_WGSL.contains("@compute") && AGON_BATCH_WGSL.contains("fn agon_batch_step"));
}

#[cfg(target_vendor = "apple")]
#[test]
fn apple_silicon_initializes_real_metal_hardware_gpu() {
    let engine = GpuBatchEngine::try_new_hardware()
        .expect("Apple Silicon host MUST initialize real Metal GPU without xcrun metal");
    assert_eq!(engine.backend_kind(), GpuBackendKind::AppleMetal);
    assert!(engine.is_hardware_gpu());
    assert!(
        !engine.device_name().is_empty(),
        "Metal GPU device name must be non-empty"
    );
    let (max_tg, simd_w) = engine
        .metal_limits()
        .expect("Metal limits must be reported on Apple Metal");
    assert!(max_tg >= 256);
    assert!(simd_w >= 16);
}

#[test]
fn gpu_vs_cpu_fp32_differential_shader_parity_all_5_sports() {
    let hw = HardwareProfile::detect();
    let engine = GpuBatchEngine::new_auto();
    let cpu_ref = GpuBatchEngine::new_cpu_fp32_reference();

    #[cfg(target_vendor = "apple")]
    assert_eq!(engine.backend_kind(), GpuBackendKind::AppleMetal);

    let worlds = 1_024usize;
    let steps = 240u32;
    let auth = RolloutAuthorization::non_authoritative_rl(&hw, worlds as u32, steps).unwrap();

    for &sport in &SportId::ALL {
        let (p0, v0, w0) = canonical_launch_for_sport(sport);
        let mut gpu_sess = engine
            .create_session(auth, sport, None, PHYSICS_HZ, worlds, 0xA60_4444)
            .expect("gpu session");
        let mut ref_sess = cpu_ref
            .create_session(auth, sport, None, PHYSICS_HZ, worlds, 0xA60_4444)
            .expect("cpu ref session");

        gpu_sess.launch_fan(p0, v0, w0).unwrap();
        ref_sess.launch_fan(p0, v0, w0).unwrap();

        let _ = gpu_sess.step(steps).expect("gpu step");
        let _ = ref_sess.step(steps).expect("cpu ref step");

        let mut max_diff_mm = 0.0_f64;
        for (g, r) in gpu_sess.states().iter().zip(ref_sess.states().iter()) {
            assert!(g.is_finite(), "non-finite GPU state in {:?}", sport);
            assert_eq!(g.passivity_violations, 0, "GPU passivity violation in {:?}", sport);
            assert_eq!(g.tick, steps);
            assert_eq!(g.bounce_count, r.bounce_count, "bounce count mismatch in {:?}", sport);
            assert_eq!(g.net_crossings, r.net_crossings, "net crossing mismatch in {:?}", sport);

            let dx = (g.px - r.px) as f64;
            let dy = (g.py - r.py) as f64;
            let dz = (g.pz - r.pz) as f64;
            let diff_mm = (dx * dx + dy * dy + dz * dz).sqrt() * 1_000.0;
            if diff_mm > max_diff_mm {
                max_diff_mm = diff_mm;
            }
        }
        assert!(
            max_diff_mm < 0.5,
            "GPU shader diverged from CPU FP32 reference in {:?}: max_diff={:.4} mm",
            sport,
            max_diff_mm
        );
    }
}

#[test]
fn gpu_vs_q32_oracle_bounded_trajectory_accuracy_all_5_sports() {
    let hw = HardwareProfile::detect();
    let engine = GpuBatchEngine::new_auto();
    let worlds = 512usize;
    let steps = 240u32;
    let auth = RolloutAuthorization::non_authoritative_rl(&hw, worlds as u32, steps).unwrap();

    // Test all 11 sports AND all 3 Tennis surfaces (Hard, Clay, Grass)
    let cases: &[(SportId, Option<SurfaceKind>, f64)] = &[
        (SportId::TennisItf, Some(SurfaceKind::TennisHard), 2.0),
        (SportId::TennisItf, Some(SurfaceKind::TennisClay), 2.0),
        (SportId::TennisItf, Some(SurfaceKind::TennisGrass), 2.0),
        (SportId::PickleballUsapa2026, None, 2.0),
        (SportId::SoccerFifa, None, 3.0),
        (SportId::FootballNfl, None, 3.0),
        (SportId::BasketballNbaFiba, None, 5.0),
        (SportId::PadelFip, None, 3.0),
        (SportId::TableTennisIttf, None, 3.0),
        (SportId::VolleyballFivb, None, 3.0),
        (SportId::BadmintonBwf, None, 3.0),
        (SportId::BaseballMlb, None, 3.0),
        (SportId::GolfUsga, None, 5.0),
    ];

    for &(sport, surface, max_allowed_mm) in cases {
        let (p0, v0, w0) = canonical_launch_for_sport(sport);
        let mut oracle = WorldBatch::new(sport, surface, worlds, 0xA60_9001);
        oracle.launch_fan(p0, v0, w0).unwrap();

        let mut sess = engine
            .create_session(auth, sport, surface, PHYSICS_HZ, worlds, 0xA60_9001)
            .expect("create session");
        sess.upload_from_world_batch(&oracle);

        oracle.step_parallel(steps, hw.logical_cores as usize);
        let _ = sess.step(steps).expect("gpu step");

        let report = compare_against_q32_oracle(sess.states(), &oracle.worlds);
        assert_eq!(report.non_finite_count, 0, "NaN/Inf in {:?}", sport);
        assert_eq!(report.passivity_violations, 0, "Passivity breach in {:?}", sport);
        assert!(
            report.max_pos_err_mm < max_allowed_mm,
            "Q32.32 oracle accuracy bound exceeded for {:?} ({:?}): max={:.4} mm (limit {:.2} mm), mean={:.4} mm",
            sport,
            surface,
            report.max_pos_err_mm,
            max_allowed_mm,
            report.mean_pos_err_mm
        );
        assert!(
            report.max_vel_err_mps < 0.05,
            "Velocity error too high for {:?}: {:.5} m/s",
            sport,
            report.max_vel_err_mps
        );
    }
}

#[test]
fn gpu_colliders_scoring_sensors_and_aerodynamic_regimes_match_q32_oracle() {
    let hw = HardwareProfile::detect();
    let engine = GpuBatchEngine::new_auto();
    let auth = RolloutAuthorization::non_authoritative_rl(&hw, 8, 360).unwrap();

    // 1. Tennis net mesh strike vs clean net crossing
    {
        let mut w_net = WorldState::new(SportId::TennisItf, None, 101);
        w_net.launch_ball(
            Vec3Fixed::from_f64(-6.0, 0.55, 0.0),
            Vec3Fixed::from_f64(24.0, 0.2, 0.0),
            Vec3Fixed::ZERO,
        ).unwrap();
        let mut w_clear = WorldState::new(SportId::TennisItf, None, 102);
        w_clear.launch_ball(
            Vec3Fixed::from_f64(-6.0, 1.4, 0.0),
            Vec3Fixed::from_f64(24.0, 3.0, 0.0),
            Vec3Fixed::from_f64(0.0, 0.0, -180.0),
        ).unwrap();

        let mut states = [
            GpuWorldState::from_world_state(&w_net),
            GpuWorldState::from_world_state(&w_clear),
        ];
        let params = GpuSportParams::from_sport(SportId::TennisItf, None, PHYSICS_HZ, 2, 260);
        let _ = engine.step_batch(auth, &params, &mut states).unwrap();
        assert!(states[0].hit_net(), "low drive must hit tennis net mesh");
        assert!(states[0].px < 0.0, "ball blocked by net must remain on x < 0 side");
        assert!(!states[1].hit_net(), "high topspin drive must clear net");
        assert!(states[1].net_crossings >= 1);
        assert!(states[1].bounce_count >= 1);
    }

    // 2. Basketball 3-point swish scoring sensor
    {
        let mut w_swish = WorldState::new(SportId::BasketballNbaFiba, None, 202);
        // Aim straight down into the +x hoop at (12.75, 3.048, 0.0) from 3pt range (shot_origin x = 4.5 -> dist = 8.25 m >= 7.24 m)
        w_swish.launch_ball(
            Vec3Fixed::from_f64(4.5, 2.2, 0.0),
            Vec3Fixed::from_f64(0.0, -4.0, 0.0),
            Vec3Fixed::ZERO,
        ).unwrap();
        // Set ball above rim while keeping shot_origin outside 3pt arc
        w_swish.ball.pos = Vec3Fixed::from_f64(12.75, 3.35, 0.0);
        let mut states = [GpuWorldState::from_world_state(&w_swish)];
        let params =
            GpuSportParams::from_sport(SportId::BasketballNbaFiba, None, PHYSICS_HZ, 1, 60);
        let _ = engine.step_batch(auth, &params, &mut states).unwrap();
        assert_eq!(states[0].scored_side(), 1, "ball dropping through +x rim must score");
        assert_eq!(states[0].shot_points(), 3, "shot from x=4.5 must classify as 3 points");
    }

    // 3. Soccer goal sensor + knuckleball vortex flutter parity against Q32.32 oracle
    {
        let mut w_goal = WorldState::new(SportId::SoccerFifa, None, 303);
        w_goal.launch_ball(
            Vec3Fixed::from_f64(44.0, 1.1, 0.0),
            Vec3Fixed::from_f64(24.0, 1.2, 0.0),
            Vec3Fixed::from_f64(0.0, 3.0, 0.0), // low spin -> triggers knuckleball flutter!
        ).unwrap();
        let mut states = [GpuWorldState::from_world_state(&w_goal)];
        let params = GpuSportParams::from_sport(SportId::SoccerFifa, None, PHYSICS_HZ, 1, 140);
        let _ = engine.step_batch(auth, &params, &mut states).unwrap();

        let neutral = [agon::AthleteInput::default(); agon::MAX_ATHLETES];
        for _ in 0..140 {
            agon::step_world(&mut w_goal, &neutral);
        }
        assert_eq!(states[0].scored_side(), 1, "soccer drive must trigger +x goal sensor");
        assert_eq!(states[0].shot_points(), 1);
        let rep = compare_against_q32_oracle(&states, &[w_goal.clone()]);
        assert!(
            rep.max_pos_err_mm < 5.0,
            "Soccer knuckleball + drag crisis GPU vs Q32.32 error too high: {:.4} mm | gpu=({:.4},{:.4},{:.4}) v=({:.4},{:.4},{:.4}) bounces={} | q32=({:.4},{:.4},{:.4}) v=({:.4},{:.4},{:.4}) carrier={}",
            rep.max_pos_err_mm,
            states[0].px, states[0].py, states[0].pz,
            states[0].vx, states[0].vy, states[0].vz,
            states[0].bounce_count,
            w_goal.ball.pos.x.to_f64(), w_goal.ball.pos.y.to_f64(), w_goal.ball.pos.z.to_f64(),
            w_goal.ball.vel.x.to_f64(), w_goal.ball.vel.y.to_f64(), w_goal.ball.vel.z.to_f64(),
            w_goal.ball.carrier_id
        );
    }
}

#[cfg(target_vendor = "apple")]
#[test]
fn apple_m5_max_metal_exceeds_100m_world_steps_per_sec() {
    let hw = HardwareProfile::detect();
    let engine = GpuBatchEngine::try_new_hardware().expect("Apple Metal GPU required");
    assert_eq!(engine.backend_kind(), GpuBackendKind::AppleMetal);

    let worlds = 65_536usize;
    let steps = 240u32;
    let auth = RolloutAuthorization::non_authoritative_rl(&hw, worlds as u32, steps).unwrap();
    let mut sess = engine
        .create_session(auth, SportId::TennisItf, None, PHYSICS_HZ, worlds, 0xA60_F00D)
        .expect("create persistent Metal session");
    let (p0, v0, w0) = canonical_launch_for_sport(SportId::TennisItf);

    // Warmup
    sess.launch_fan(p0, v0, w0).unwrap();
    let _ = sess.step(steps).expect("warmup");

    let mut best_wall_sps = 0.0_f64;
    let mut best_kernel_sps = 0.0_f64;
    for _ in 0..5 {
        sess.launch_fan(p0, v0, w0).unwrap();
        let t = sess.step(steps).expect("timed dispatch");
        best_wall_sps = best_wall_sps.max(t.wall_steps_per_sec());
        if let Some(k) = t.gpu_kernel_steps_per_sec() {
            best_kernel_sps = best_kernel_sps.max(k);
        }
    }

    for s in sess.states() {
        assert!(s.is_finite());
        assert_eq!(s.passivity_violations, 0);
        assert_eq!(s.tick, steps);
    }

    assert!(
        best_wall_sps >= 100_000_000.0,
        "Expected >= 100M wall world-steps/s on Apple Metal GPU, got {:.2}M/s",
        best_wall_sps / 1.0e6
    );
    assert!(
        best_kernel_sps >= 100_000_000.0,
        "Expected >= 100M hardware kernel world-steps/s on Apple Metal GPU, got {:.2}M/s",
        best_kernel_sps / 1.0e6
    );
}
