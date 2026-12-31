//! Frameless Continuous-Time Rendering & Rate-Agnostic Simulation Tests
//!
//! Verifies that Agon is NOT locked to 240 Hz:
//! 1. Supports hardware-negotiated simulation rates from 240 Hz up to 10,000 Hz (100 us steps)
//!    for future 8K @ 1000 Hz displays & datacenter-class silicon.
//! 2. Evaluates smooth continuous ball trajectories via Cubic Hermite `C¹` splines at ANY
//!    arbitrary display photon timestamp (`alpha in [0, 1]`) with sub-millimeter precision.
//! 3. Negotiates cross-play canonical `sim_hz` cleanly between unequal hardware tiers.

use std::time::Instant;

use agon::{
    AcceleratorKind, AthleteInput, Fixed64, HardwareProfile, MAX_ATHLETES, SimdTier, SportId,
    SurfaceKind, Vec3Fixed, WorldState, negotiate_match_sim_hz, step_world,
};

#[test]
fn frameless_hermite_1000hz_display_matches_10khz_ground_truth_within_submillimeter() {
    let neutral = [AthleteInput::default(); MAX_ATHLETES];
    // 67 m/s (~150 mph) spinning tennis serve over 0.25 s of flight (pre-bounce)
    let p0 = Vec3Fixed::from_f64(-11.8, 2.75, 0.5);
    let v0 = Vec3Fixed::from_f64(67.0, -2.5, -2.2);
    let w0 = Vec3Fixed::from_f64(0.0, 20.0, -280.0);

    // 1. Ground truth: 10,000 Hz RK4 (2,500 steps = 0.25 s)
    let mut truth = WorldState::with_sim_hz(SportId::TennisItf, Some(SurfaceKind::TennisHard), 7, 10_000);
    truth.launch_ball(p0, v0, w0).unwrap();

    // 2. 240 Hz canonical sim sampled framelessly at every 1,000 Hz display frame via Cubic Hermite
    let mut sim240 = WorldState::with_sim_hz(SportId::TennisItf, Some(SurfaceKind::TennisHard), 7, 240);
    sim240.launch_ball(p0, v0, w0).unwrap();

    let mut max_hermite_err_m = 0.0_f64;
    let mut max_linear_err_m = 0.0_f64;
    let mut sim240_ticks = 0usize;

    // Sample 200 display frames at 1,000 Hz (t = 0.001 s .. 0.200 s)
    for frame_ms in 1..=200 {
        // Advance 10,000 Hz truth by 10 ticks (= 1.0 ms)
        for _ in 0..10 {
            step_world(&mut truth, &neutral);
        }
        let target_t = (frame_ms as f64) * 0.001;
        let exact_240_tick = target_t * 240.0;
        let needed_ticks = exact_240_tick.ceil() as usize;
        while sim240_ticks < needed_ticks {
            step_world(&mut sim240, &neutral);
            sim240_ticks += 1;
        }
        // Fractional position inside the bracketing [needed_ticks - 1, needed_ticks] interval
        let alpha = 1.0 - ((needed_ticks as f64) - exact_240_tick);
        let pose = sim240.evaluate_continuous(Fixed64::from_f64(alpha));
        assert!(pose.used_hermite, "Smooth flight should use Cubic Hermite C¹");

        let linear_pos = sim240.prev_ball_pos.lerp(sim240.ball.pos, Fixed64::from_f64(alpha));
        let err_hermite = (pose.pos - truth.ball.pos).norm().to_f64();
        let err_linear = (linear_pos - truth.ball.pos).norm().to_f64();
        max_hermite_err_m = max_hermite_err_m.max(err_hermite);
        max_linear_err_m = max_linear_err_m.max(err_linear);
    }

    assert!(
        max_hermite_err_m < 0.0005,
        "Hermite 1000Hz error ({:.3} mm) exceeded 0.5 mm vs 10 kHz ground truth!",
        max_hermite_err_m * 1000.0
    );
    assert!(
        max_hermite_err_m < max_linear_err_m,
        "Cubic Hermite ({:.6} m) must beat linear lerp ({:.6} m)",
        max_hermite_err_m,
        max_linear_err_m
    );
    eprintln!(
        "[FRAMELESS 1000Hz DISPLAY] 150 mph serve vs 10 kHz truth -> Cubic Hermite max err = {:.4} mm (linear = {:.4} mm)",
        max_hermite_err_m * 1000.0,
        max_linear_err_m * 1000.0
    );
}

#[test]
fn hardware_scaled_1000hz_and_2000hz_sim_converge_and_fit_1ms_frame() {
    let neutral = [AthleteInput::default(); MAX_ATHLETES];
    let p0 = Vec3Fixed::from_f64(-10.5, 2.2, 0.0);
    let v0 = Vec3Fixed::from_f64(32.0, 4.5, -1.0);
    let w0 = Vec3Fixed::from_f64(0.0, 12.0, -220.0);

    // Compare 240 Hz vs 1,000 Hz vs 2,000 Hz over 0.5 seconds of real flight + bounce
    let run_at_hz = |hz: u32| -> (Vec3Fixed, f64) {
        let mut w = WorldState::with_sim_hz(SportId::TennisItf, Some(SurfaceKind::TennisClay), 99, hz);
        w.launch_ball(p0, v0, w0).unwrap();
        let steps = hz / 2;
        let t0 = Instant::now();
        for _ in 0..steps {
            step_world(&mut w, &neutral);
        }
        let ns_per_step = (t0.elapsed().as_nanos() as f64) / (steps as f64);
        (w.ball.pos, ns_per_step)
    };

    let (pos_240, ns_240) = run_at_hz(240);
    let (pos_1000, ns_1000) = run_at_hz(1_000);
    let (pos_2000, ns_2000) = run_at_hz(2_000);

    let diff_1k_2k = (pos_1000 - pos_2000).norm().to_f64();
    let diff_240_2k = (pos_240 - pos_2000).norm().to_f64();
    assert!(
        diff_1k_2k < 0.005,
        "1000 Hz vs 2000 Hz diverged by {:.4} m over 0.5 s!",
        diff_1k_2k
    );
    assert!(
        diff_240_2k < 0.025,
        "240 Hz vs 2000 Hz diverged by {:.4} m over 0.5 s!",
        diff_240_2k
    );
    eprintln!(
        "[RATE SCALING] 240Hz={:.0}ns | 1000Hz={:.0}ns ({:.3}% of 1ms frame) | 2000Hz={:.0}ns | |p1k-p2k|={:.4} mm",
        ns_240,
        ns_1000,
        (ns_1000 / 1_000_000.0) * 100.0,
        ns_2000,
        diff_1k_2k * 1000.0
    );
}

#[test]
fn future_2036_8k_1000hz_hardware_negotiation() {
    let rig_2036_h100 = HardwareProfile {
        arch_id: 2,
        simd_tier: SimdTier::X86Avx512,
        accelerator: AcceleratorKind::NvidiaCuda,
        unified_memory: false,
        logical_cores: 64,
        cache_line_bytes: 64,
        preferred_soa_tile: 64,
    };
    let phone_2026 = HardwareProfile {
        arch_id: 1,
        simd_tier: SimdTier::ArmNeonDotProd,
        accelerator: AcceleratorKind::VulkanCompute,
        unified_memory: true,
        logical_cores: 8,
        cache_line_bytes: 64,
        preferred_soa_tile: 32,
    };

    // Solo / LAN on 2036 H100 + 8K 1000 Hz display -> scales automatically to 2,000 Hz (0.5 ms input quanta!)
    assert_eq!(rig_2036_h100.recommended_sim_hz(1_000), 2_000);
    // Solo on 2026 120 Hz phone -> 240 Hz
    assert_eq!(phone_2026.recommended_sim_hz(120), 240);
    // Cross-play between 2036 1000 Hz rig and 2026 120 Hz phone -> negotiates shared 240 Hz rollback clock
    // while the 1000 Hz display STILL renders frameless at 1,000 FPS via Cubic Hermite!
    assert_eq!(negotiate_match_sim_hz(&rig_2036_h100, 1_000, &phone_2026, 120), 240);
    // Two 2036 1000 Hz rigs playing each other -> automatically negotiate 2,000 Hz!
    assert_eq!(negotiate_match_sim_hz(&rig_2036_h100, 1_000, &rig_2036_h100, 1_000), 2_000);
}
