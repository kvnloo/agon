//! Agon GPU Batch Physics Benchmark & Q32.32 Oracle Accuracy Suite.
//!
//! Usage:
//!   cargo run --release -p agon-gpu --bin agon-gpu-bench
//!   cargo run --release -p agon-gpu --bin agon-gpu-bench -- --quick

use std::time::Instant;

use agon::{HardwareProfile, PHYSICS_HZ, SportId, WorldBatch};
use agon_gpu::{
    GpuBatchEngine, RolloutAuthorization, canonical_launch_for_sport, compare_against_q32_oracle,
};

fn median(mut xs: Vec<f64>) -> f64 {
    xs.sort_by(|a, b| a.total_cmp(b));
    let m = xs.len() / 2;
    if xs.len() % 2 == 1 {
        xs[m]
    } else {
        0.5 * (xs[m - 1] + xs[m])
    }
}

fn bootstrap_ci95(samples: &[f64]) -> (f64, f64) {
    if samples.len() <= 1 {
        let v = samples.first().copied().unwrap_or(0.0);
        return (v, v);
    }
    let mut state: u32 = 42;
    let mut next_u32 = || {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        state
    };
    let iters = 1_000usize;
    let n = samples.len();
    let mut means = Vec::with_capacity(iters);
    for _ in 0..iters {
        let mut sum = 0.0;
        for _ in 0..n {
            let idx = (next_u32() as usize) % n;
            sum += samples[idx];
        }
        means.push(sum / (n as f64));
    }
    means.sort_by(|a, b| a.total_cmp(b));
    (
        means[(iters as f64 * 0.025) as usize],
        means[(iters as f64 * 0.975) as usize],
    )
}

fn main() {
    let quick = std::env::args().any(|a| a == "--quick");
    let hw = HardwareProfile::detect();
    let engine = GpuBatchEngine::new_auto();

    println!("Agon GPU — Non-Authoritative Batch Physics Benchmark (Determinism Firewall Enforced)");
    println!(
        "Backend: {} | Device: {} | Hardware GPU: {} | Host CPU: {} ({} cores)",
        engine.backend_kind().slug(),
        engine.device_name(),
        engine.is_hardware_gpu(),
        hw.simd_tier.slug(),
        hw.logical_cores
    );
    if let Some((max_tg, simd_w)) = engine.metal_limits() {
        println!(
            "Metal Pipeline: maxTotalThreadsPerThreadgroup={} | threadExecutionWidth={}",
            max_tg, simd_w
        );
    }

    // 1. Multi-scale throughput sweep (Tennis 240 Hz, 240 steps = 1.0 s/world)
    let steps = 240u32;
    let scales: &[usize] = if quick {
        &[2_048, 65_536]
    } else {
        &[2_048, 16_384, 65_536, 262_144]
    };
    let trials = if quick { 3 } else { 5 };
    let (base_pos, base_vel, base_omega) = canonical_launch_for_sport(SportId::TennisItf);

    println!("\n[1] Multi-Scale Batch Scaling (Tennis ITF @ 240 Hz, 240 steps/world, {trials}-trial median)");
    println!("{:-<112}", "");
    println!(
        "{:<10} | {:>12} | {:>16} | {:>24} | {:>18} | {:>16}",
        "Worlds", "World-Steps", "Wall Msteps/s", "Wall 95% CI (Msteps/s)", "GPU Kernel Msteps/s", "Passivity/NaN"
    );
    println!("{:-<112}", "");

    for &worlds in scales {
        let auth = RolloutAuthorization::non_authoritative_rl(&hw, worlds as u32, steps)
            .expect("non-authoritative RL token");
        let mut session = engine
            .create_session(auth, SportId::TennisItf, None, PHYSICS_HZ, worlds, 0xA60_6000)
            .expect("create GPU session");

        // Warmup dispatch
        session.launch_fan(base_pos, base_vel, base_omega).unwrap();
        let _ = session.step(steps).expect("warmup step");

        let mut wall_msps = Vec::with_capacity(trials);
        let mut gpu_msps = Vec::with_capacity(trials);
        let mut violations = 0u64;
        let mut non_finite = 0usize;

        for _ in 0..trials {
            session.launch_fan(base_pos, base_vel, base_omega).unwrap();
            let timing = session.step(steps).expect("benchmark step");
            wall_msps.push(timing.wall_steps_per_sec() / 1.0e6);
            if let Some(g) = timing.gpu_kernel_steps_per_sec() {
                gpu_msps.push(g / 1.0e6);
            }
            for s in session.states() {
                violations += s.passivity_violations as u64;
                if !s.is_finite() {
                    non_finite += 1;
                }
            }
        }

        let med_wall = median(wall_msps.clone());
        let (ci_lo, ci_hi) = bootstrap_ci95(&wall_msps);
        let gpu_str = if !gpu_msps.is_empty() {
            format!("{:>14.2} M/s", median(gpu_msps))
        } else {
            format!("{:>18}", "n/a")
        };

        println!(
            "{:<10} | {:>12} | {:>12.2} M/s | [{:>9.2}, {:>9.2}] M/s | {:>18} | {}/{} PASS",
            worlds,
            (worlds as u64) * (steps as u64),
            med_wall,
            ci_lo,
            ci_hi,
            gpu_str,
            violations,
            non_finite
        );
        assert_eq!(violations, 0, "passivity violation detected!");
        assert_eq!(non_finite, 0, "non-finite state detected!");
    }
    println!("{:-<112}", "");

    // 2. All 5 sports GPU accuracy vs Q32.32 oracle + throughput
    let acc_worlds = if quick { 256 } else { 512 };
    let perf_worlds = if quick { 16_384 } else { 65_536 };

    println!(
        "\n[2] All-{}-Sport Accuracy vs Q32.32 Oracle ({acc_worlds} worlds x {steps} ticks) & {perf_worlds}w GPU Throughput",
        SportId::ALL.len()
    );
    println!("{:-<116}", "");
    println!(
        "{:<22} | {:>10} | {:>10} | {:>10} | {:>11} | {:>15} | {:>16}",
        "Sport", "Mean mm", "P99 mm", "Max mm", "Max |dv|", "Wall Msteps/s", "Kernel Msteps/s"
    );
    println!("{:-<116}", "");

    for &sport in &SportId::ALL {
        let (p0, v0, w0) = canonical_launch_for_sport(sport);
        let mut oracle = WorldBatch::new(sport, None, acc_worlds, 0xA60_7777);
        oracle.launch_fan(p0, v0, w0).unwrap();

        let auth_acc = RolloutAuthorization::non_authoritative_rl(&hw, acc_worlds as u32, steps)
            .expect("auth acc");
        let mut acc_sess = engine
            .create_session(auth_acc, sport, None, PHYSICS_HZ, acc_worlds, 0xA60_7777)
            .expect("acc session");
        acc_sess.upload_from_world_batch(&oracle);

        oracle.step_parallel(steps, hw.logical_cores as usize);
        let _ = acc_sess.step(steps).expect("acc step");
        let rep = compare_against_q32_oracle(acc_sess.states(), &oracle.worlds);

        let auth_perf = RolloutAuthorization::non_authoritative_rl(&hw, perf_worlds as u32, steps)
            .expect("auth perf");
        let mut perf_sess = engine
            .create_session(auth_perf, sport, None, PHYSICS_HZ, perf_worlds, 0xA60_8888)
            .expect("perf session");
        perf_sess.launch_fan(p0, v0, w0).unwrap();
        let _ = perf_sess.step(steps).expect("warm");
        let mut w_samples = Vec::with_capacity(trials);
        let mut g_samples = Vec::with_capacity(trials);
        for _ in 0..trials {
            perf_sess.launch_fan(p0, v0, w0).unwrap();
            let t = perf_sess.step(steps).expect("perf step");
            w_samples.push(t.wall_steps_per_sec() / 1.0e6);
            if let Some(g) = t.gpu_kernel_steps_per_sec() {
                g_samples.push(g / 1.0e6);
            }
        }
        let med_w = median(w_samples);
        let g_str = if !g_samples.is_empty() {
            format!("{:>12.2} M/s", median(g_samples))
        } else {
            format!("{:>16}", "n/a")
        };

        println!(
            "{:<22} | {:>7.4} mm | {:>7.4} mm | {:>7.4} mm | {:>7.4} m/s | {:>11.2} M/s | {:>16}",
            sport.slug(),
            rep.mean_pos_err_mm,
            rep.p99_pos_err_mm,
            rep.max_pos_err_mm,
            rep.max_vel_err_mps,
            med_w,
            g_str
        );
        assert_eq!(rep.passivity_violations, 0);
        assert_eq!(rep.non_finite_count, 0);
    }
    println!("{:-<116}", "");

    // 3. Direct ABAB Comparison: Bit-Exact CPU Parallel SoA (Q32.32) vs Non-Authoritative GPU (FP32)
    let cmp_worlds = if quick { 2_048 } else { 16_384 };
    let mut cpu_base = WorldBatch::new(SportId::TennisItf, None, cmp_worlds, 0xA60_ABAB);
    cpu_base.launch_fan(base_pos, base_vel, base_omega).unwrap();
    let auth_cmp = RolloutAuthorization::non_authoritative_rl(&hw, cmp_worlds as u32, steps)
        .expect("auth cmp");
    let mut gpu_sess = engine
        .create_session(auth_cmp, SportId::TennisItf, None, PHYSICS_HZ, cmp_worlds, 0xA60_ABAB)
        .expect("gpu cmp session");

    let mut cpu_msps = Vec::new();
    let mut gpu_wall_msps = Vec::new();
    let mut gpu_kern_msps = Vec::new();
    let total_ws = (cmp_worlds as f64) * (steps as f64);

    // Steady-state warmup before ABAB loop
    gpu_sess.launch_fan(base_pos, base_vel, base_omega).unwrap();
    let _ = gpu_sess.step(steps).expect("gpu abab warm");

    for _ in 0..2 {
        // A: CPU Q32.32 Parallel SoA
        let mut b1 = cpu_base.clone();
        let t0 = Instant::now();
        b1.step_parallel(steps, hw.logical_cores as usize);
        cpu_msps.push((total_ws / t0.elapsed().as_secs_f64()) / 1.0e6);

        // B: GPU FP32 (wake GPU P-state with 1 warmup dispatch, then measure)
        gpu_sess.launch_fan(base_pos, base_vel, base_omega).unwrap();
        let _ = gpu_sess.step(steps).expect("gpu pstate warm 1");
        gpu_sess.launch_fan(base_pos, base_vel, base_omega).unwrap();
        let tg1 = gpu_sess.step(steps).expect("gpu step 1");
        gpu_wall_msps.push(tg1.wall_steps_per_sec() / 1.0e6);
        if let Some(k) = tg1.gpu_kernel_steps_per_sec() {
            gpu_kern_msps.push(k / 1.0e6);
        }

        // B: GPU FP32 (reverse)
        gpu_sess.launch_fan(base_pos, base_vel, base_omega).unwrap();
        let tg2 = gpu_sess.step(steps).expect("gpu step 2");
        gpu_wall_msps.push(tg2.wall_steps_per_sec() / 1.0e6);
        if let Some(k) = tg2.gpu_kernel_steps_per_sec() {
            gpu_kern_msps.push(k / 1.0e6);
        }

        // A: CPU Q32.32 Parallel SoA (reverse)
        let mut b2 = cpu_base.clone();
        let t1 = Instant::now();
        b2.step_parallel(steps, hw.logical_cores as usize);
        cpu_msps.push((total_ws / t1.elapsed().as_secs_f64()) / 1.0e6);
    }

    let med_cpu = median(cpu_msps);
    let med_gpu_wall = median(gpu_wall_msps);
    println!(
        "\n[3] ABAB Paired-Block Comparison ({cmp_worlds} Tennis worlds x {steps} ticks):"
    );
    println!(
        "    Bit-Exact CPU Parallel SoA ({}T, Q32.32): {:>9.2} M world-steps/s",
        hw.logical_cores, med_cpu
    );
    println!(
        "    Non-Auth GPU Wall-Clock ({}): {:>9.2} M world-steps/s ({:.2}x vs CPU)",
        engine.backend_kind().slug(),
        med_gpu_wall,
        med_gpu_wall / med_cpu
    );
    if !gpu_kern_msps.is_empty() {
        let med_kern = median(gpu_kern_msps);
        println!(
            "    Non-Auth GPU Hardware Kernel Timestamp : {:>9.2} M world-steps/s ({:.2}x vs CPU)",
            med_kern,
            med_kern / med_cpu
        );
    }
}
