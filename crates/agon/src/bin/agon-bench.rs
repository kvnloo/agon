use std::fs::File;
use std::io::Write;
use std::path::Path;
use std::time::Instant;

use agon::{
    AthleteInput, Fixed64, HardwareProfile, MAX_ATHLETES, SportId, Vec3Fixed, WorkloadRequest,
    WorldBatch, WorldState, active_simd_q32_backend, select_execution_plan, step_world,
    world_state_hash,
};

const STEPS_PER_SPORT: usize = 100_000;
const FRAME_BUDGET_120HZ_NS: f64 = 8_333_333.333_333_334;

fn initial_launch_for_sport(sport: SportId) -> (Vec3Fixed, Vec3Fixed, Vec3Fixed) {
    match sport {
        SportId::TennisItf => (
            Vec3Fixed::from_f64(-10.5, 2.5, 1.0),
            Vec3Fixed::from_f64(28.0, 2.2, -1.2),
            Vec3Fixed::from_f64(0.0, 0.0, -240.0),
        ),
        SportId::PickleballUsapa2026 => (
            Vec3Fixed::from_f64(-5.8, 1.1, 0.5),
            Vec3Fixed::from_f64(16.0, 4.5, -0.6),
            Vec3Fixed::from_f64(0.0, 0.0, -70.0),
        ),
        SportId::SoccerFifa => (
            Vec3Fixed::from_f64(-22.0, 0.25, -4.0),
            Vec3Fixed::from_f64(28.0, 7.5, 3.2),
            Vec3Fixed::from_f64(0.0, 32.0, 0.0),
        ),
        SportId::FootballNfl => (
            Vec3Fixed::from_f64(-30.0, 1.8, 0.0),
            Vec3Fixed::from_f64(24.0, 14.0, 1.5),
            Vec3Fixed::from_f64(45.0, 0.0, 0.0),
        ),
        SportId::BasketballNbaFiba => (
            Vec3Fixed::from_f64(4.5, 2.2, 0.2),
            Vec3Fixed::from_f64(6.4, 7.2, -0.1),
            Vec3Fixed::from_f64(0.0, 0.0, 24.0),
        ),
        SportId::PadelFip => (
            Vec3Fixed::from_f64(-7.5, 1.4, -1.2),
            Vec3Fixed::from_f64(22.0, 2.8, 1.5),
            Vec3Fixed::from_f64(0.0, 0.0, -160.0),
        ),
        SportId::TableTennisIttf => (
            Vec3Fixed::from_f64(-1.25, 0.28, 0.1),
            Vec3Fixed::from_f64(14.0, 1.8, -0.5),
            Vec3Fixed::from_f64(0.0, 0.0, -520.0),
        ),
        SportId::VolleyballFivb => (
            Vec3Fixed::from_f64(-8.2, 2.6, 0.4),
            Vec3Fixed::from_f64(15.5, 5.2, -0.3),
            Vec3Fixed::from_f64(0.0, 1.5, 0.0),
        ),
        SportId::BadmintonBwf => (
            Vec3Fixed::from_f64(-5.8, 2.6, 0.2),
            Vec3Fixed::from_f64(55.0, 28.0, -0.8),
            Vec3Fixed::from_f64(35.0, 0.0, 0.0),
        ),
        SportId::BaseballMlb => (
            Vec3Fixed::from_f64(-18.44, 1.85, 0.0),
            Vec3Fixed::from_f64(42.5, -1.2, 0.4),
            Vec3Fixed::from_f64(0.0, 40.0, 240.0),
        ),
        SportId::GolfUsga => (
            Vec3Fixed::from_f64(-180.0, 0.05, 0.0),
            Vec3Fixed::from_f64(73.3, 14.1, 0.0),
            Vec3Fixed::from_f64(0.0, 0.0, 281.3),
        ),
    }
}

fn run_abab_route_benchmark(hw: &HardwareProfile) {
    println!("\nAgon — Hardware-Agnostic ABAB Paired-Block Route Benchmark");
    println!(
        "Host HardwareProfile: arch={} | simd={} | simd_q32={} | accel={} | unified_mem={} | cores={} | cache_line={}B | tile={}",
        hw.arch_slug(),
        hw.simd_tier.slug(),
        active_simd_q32_backend(),
        hw.accelerator.slug(),
        hw.unified_memory,
        hw.logical_cores,
        hw.cache_line_bytes,
        hw.preferred_soa_tile
    );
    println!("{:-<108}", "");
    println!(
        "{:<10} | {:<18} | {:>13} | {:>13} | {:>13} | {:>9} | {:>14}",
        "Worlds", "Router Choice", "Scalar ns/ws", "Simd4 ns/ws", "ParSoA ns/ws", "Speedup", "Bit-Exact"
    );
    println!("{:-<108}", "");

    let steps = 240u32; // 1.0 second of 240 Hz gameplay per world
    let (pos, vel, omega) = initial_launch_for_sport(SportId::TennisItf);

    for &worlds in &[64usize, 512, 2048] {
        let plan = select_execution_plan(
            hw,
            &WorkloadRequest {
                world_count: worlds as u32,
                steps_per_call: steps,
                require_bit_exact_rollback: true,
                frame_budget_us: 0,
            },
        );

        let mut base = WorldBatch::new(SportId::TennisItf, None, worlds, 0xA60_ABAB);
        base.launch_fan(pos, vel, omega).unwrap();

        // ABAB paired-block interleaving (Mytkowicz et al., ASPLOS 2009) across 2 full cycles
        let mut scalar_ns = Vec::new();
        let mut tiled_ns = Vec::new();
        let mut par_ns = Vec::new();
        let mut exact = true;

        for _pair in 0..2 {
            // Block A: Scalar
            let mut b_s = base.clone();
            let t0 = Instant::now();
            b_s.step_scalar(steps);
            scalar_ns.push(t0.elapsed().as_nanos() as f64);

            // Block B1: Tiled SoA
            let mut b_t = base.clone();
            let t1 = Instant::now();
            b_t.step_soa_tiled(steps, hw.preferred_soa_tile as usize);
            tiled_ns.push(t1.elapsed().as_nanos() as f64);

            // Block B2: Multi-core Parallel SoA
            let mut b_p = base.clone();
            let t2 = Instant::now();
            b_p.step_parallel(steps, hw.logical_cores as usize);
            par_ns.push(t2.elapsed().as_nanos() as f64);

            let hs = b_s.batch_state_hash();
            let ht = b_t.batch_state_hash();
            let hp = b_p.batch_state_hash();
            if hs != ht || hs != hp {
                exact = false;
            }

            // Reverse order B2 -> B1 -> A for drift cancellation
            let mut b_p2 = base.clone();
            let t3 = Instant::now();
            b_p2.step_parallel(steps, hw.logical_cores as usize);
            par_ns.push(t3.elapsed().as_nanos() as f64);

            let mut b_t2 = base.clone();
            let t4 = Instant::now();
            b_t2.step_soa_tiled(steps, hw.preferred_soa_tile as usize);
            tiled_ns.push(t4.elapsed().as_nanos() as f64);

            let mut b_s2 = base.clone();
            let t5 = Instant::now();
            b_s2.step_scalar(steps);
            scalar_ns.push(t5.elapsed().as_nanos() as f64);

            if b_s2.batch_state_hash() != b_p2.batch_state_hash() {
                exact = false;
            }
        }

        let mean = |v: &[f64]| v.iter().sum::<f64>() / (v.len() as f64);
        let ws = (worlds as f64) * (steps as f64);
        let ns_s = mean(&scalar_ns) / ws;
        let ns_t = mean(&tiled_ns) / ws;
        let ns_p = mean(&par_ns) / ws;
        let speedup = ns_s / ns_p;

        println!(
            "{:<10} | {:<18} | {:>10.1} ns | {:>10.1} ns | {:>10.1} ns | {:>8.2}x | {:>14}",
            worlds,
            plan.route.slug(),
            ns_s,
            ns_t,
            ns_p,
            speedup,
            if exact { "PASS (FNV-1a)" } else { "FAIL" }
        );
        assert!(exact, "ABAB route parity failure at {} worlds!", worlds);
    }
    println!("{:-<108}", "");
}

fn main() {
    let hw = HardwareProfile::detect();
    let compare_routes = std::env::args().any(|a| a == "--compare-routes");

    let mut controls = [AthleteInput::default(); MAX_ATHLETES];
    controls[0].move_x = Fixed64::from_f64(0.45);
    controls[0].move_z = Fixed64::from_f64(-0.25);
    controls[1].move_x = Fixed64::from_f64(-0.35);

    let mut json_entries = Vec::new();
    println!(
        "Agon — 240 Hz Physics Kernel Benchmark ({} steps/sport | {} {} {} cores)",
        STEPS_PER_SPORT,
        hw.arch_slug(),
        hw.simd_tier.slug(),
        hw.logical_cores
    );
    println!("{:-<96}", "");
    println!(
        "{:<24} | {:>10} | {:>14} | {:>12} | {:>12} | {:>18}",
        "Sport", "ns/step", "steps/sec", "1-step %", "2-step(120Hz)%", "100k Hash"
    );
    println!("{:-<96}", "");

    for &sport in &SportId::ALL {
        let mut world = WorldState::new(sport, None, 0xA60_2026_u64);
        let (pos, vel, omega) = initial_launch_for_sport(sport);
        world.launch_ball(pos, vel, omega).unwrap();

        let mut warm = world.clone();
        for _ in 0..1_000 {
            let obs = step_world(&mut warm, &controls);
            if warm.ball.vel.norm_sq() < Fixed64::from_f64(0.25) {
                warm.launch_ball(pos, vel, omega).unwrap();
            }
            std::hint::black_box(obs);
        }

        let start = Instant::now();
        for i in 0..STEPS_PER_SPORT {
            let obs = step_world(&mut world, &controls);
            if i % 600 == 599 {
                world.launch_ball(pos, vel, omega).unwrap();
            }
            std::hint::black_box(obs);
        }
        let elapsed = start.elapsed();
        let hash_100k = world_state_hash(&world);
        let total_ns = elapsed.as_nanos() as f64;
        let ns_per_step = total_ns / (STEPS_PER_SPORT as f64);
        let steps_per_sec = (STEPS_PER_SPORT as f64) / elapsed.as_secs_f64();
        let one_step_pct = (ns_per_step / FRAME_BUDGET_120HZ_NS) * 100.0;
        let two_step_pct = ((2.0 * ns_per_step) / FRAME_BUDGET_120HZ_NS) * 100.0;

        println!(
            "{:<24} | {:>10.2} | {:>14.0} | {:>11.5}% | {:>13.5}% | 0x{:016x}",
            sport.slug(),
            ns_per_step,
            steps_per_sec,
            one_step_pct,
            two_step_pct,
            hash_100k
        );

        json_entries.push(format!(
            concat!(
                "    {{\n",
                "      \"sport\": \"{}\",\n",
                "      \"steps\": {},\n",
                "      \"ns_per_step\": {:.3},\n",
                "      \"steps_per_sec\": {:.1},\n",
                "      \"budget_pct_120hz_single_step\": {:.6},\n",
                "      \"budget_pct_120hz_two_substeps\": {:.6},\n",
                "      \"hash_100k\": \"0x{:016x}\"\n",
                "    }}"
            ),
            sport.slug(),
            STEPS_PER_SPORT,
            ns_per_step,
            steps_per_sec,
            one_step_pct,
            two_step_pct,
            hash_100k
        ));
    }

    let manifest_dir = env!("CARGO_MANIFEST_DIR");
    let bench_path = Path::new(manifest_dir).join("BENCHMARK.json");
    let json = format!(
        "{{\n  \"engine\": \"agon\",\n  \"physics_hz\": 240,\n  \"frame_budget_120hz_ns\": {:.3},\n  \"steps_per_sport\": {},\n  \"results\": [\n{}\n  ]\n}}\n",
        FRAME_BUDGET_120HZ_NS,
        STEPS_PER_SPORT,
        json_entries.join(",\n")
    );
    let mut f = File::create(&bench_path).expect("create BENCHMARK.json");
    f.write_all(json.as_bytes()).expect("write BENCHMARK.json");
    println!("{:-<96}", "");
    println!("Wrote benchmark report to crates/agon/BENCHMARK.json");

    if compare_routes {
        run_abab_route_benchmark(&hw);
    }
}
