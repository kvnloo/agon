// SPDX-License-Identifier: AGPL-3.0-or-later
//! Live native Rust determinism oracle for cross-architecture WASM parity verification.
//!
//! Runs identical physics, batch SoA, team-roster, multi-rate, GGPO rollback, and formal
//! rule scenarios natively on the host CPU (ARM64 / x86_64) and emits JSON containing exact
//! 64-bit FNV-1a hashes and raw Q32.32 `i64` state coordinates for `parity.test.mjs`.

use agon::{
    AthleteInput, CourtSide, FaultReason, Fixed64, HIGH_RATE_ROLLBACK_WINDOW, HardwareProfile,
    MAX_ATHLETES, Pickleball2026Config, Pickleball2026Event, Pickleball2026RuleProfile,
    PickleballScoringMode, PlayerId, RollbackSession, RuleKernel, ShotType, SportId, SurfaceKind,
    TennisConfig, TennisEvent, TennisRuleProfile, Vec3Fixed, WorldBatch, WorldState, step_world,
    world_state_hash,
};
use agon_wasm::simd128;

fn hex64(v: u64) -> String {
    format!("0x{:016x}", v)
}

fn bench_launch(sport: SportId) -> ([f64; 3], [f64; 3], [f64; 3]) {
    match sport {
        SportId::TennisItf => ([-10.5, 2.5, 1.0], [28.0, 2.2, -1.2], [0.0, 0.0, -240.0]),
        SportId::PickleballUsapa2026 => ([-5.8, 1.1, 0.5], [16.0, 4.5, -0.6], [0.0, 0.0, -70.0]),
        SportId::SoccerFifa => ([-22.0, 0.25, -4.0], [28.0, 7.5, 3.2], [0.0, 32.0, 0.0]),
        SportId::FootballNfl => ([-30.0, 1.8, 0.0], [24.0, 14.0, 1.5], [45.0, 0.0, 0.0]),
        SportId::BasketballNbaFiba => ([4.5, 2.2, 0.2], [6.4, 7.2, -0.1], [0.0, 0.0, 24.0]),
        SportId::PadelFip => ([-7.5, 1.4, -1.2], [22.0, 2.8, 1.5], [0.0, 0.0, -160.0]),
        SportId::TableTennisIttf => ([-1.25, 0.28, 0.1], [14.0, 1.8, -0.5], [0.0, 0.0, -520.0]),
        SportId::VolleyballFivb => ([-8.2, 2.6, 0.4], [15.5, 5.2, -0.3], [0.0, 1.5, 0.0]),
        SportId::BadmintonBwf => ([-5.8, 2.6, 0.2], [55.0, 28.0, -0.8], [35.0, 0.0, 0.0]),
        SportId::BaseballMlb => ([-18.44, 1.85, 0.0], [42.5, -1.2, 0.4], [0.0, 40.0, 240.0]),
        SportId::GolfUsga => ([-180.0, 0.05, 0.0], [73.3, 14.1, 0.0], [0.0, 0.0, 281.3]),
    }
}

/// Deterministic scripted athlete input shared verbatim between native Rust oracle and JS/WASM test.
fn scripted_input(frame: u64, athlete_idx: u8) -> AthleteInput {
    let f = frame.wrapping_mul(6364136223846793005).wrapping_add(
        (athlete_idx as u64)
            .wrapping_mul(1442695040888963407)
            .wrapping_add(0x9e3779b97f4a7c15),
    );
    let q_move_x = (((f >> 16) % 9) as i64 - 4) as f64 * 0.25; // exact dyadic steps in [-1.0, 1.0]
    let q_move_z = (((f >> 24) % 9) as i64 - 4) as f64 * 0.25;
    let q_aim_x = if (athlete_idx & 1) == 0 { 1.0 } else { -1.0 };
    let q_aim_z = (((f >> 32) % 5) as i64 - 2) as f64 * 0.25;
    let shot_type = ShotType::from_u8(((f >> 40) % 5) as u8);
    let charge_held = ((f >> 44) & 3) == 1;
    let strike_pressed = ((f >> 48) & 15) == 3;
    let dive_pressed = ((f >> 52) & 31) == 7;
    AthleteInput {
        move_x: Fixed64::from_f64(q_move_x),
        move_z: Fixed64::from_f64(q_move_z),
        aim_x: Fixed64::from_f64(q_aim_x),
        aim_z: Fixed64::from_f64(q_aim_z),
        shot_type,
        charge_held,
        strike_pressed,
        dive_pressed,
    }
}

fn run_five_sport_trajectories() -> String {
    struct Scenario {
        name: &'static str,
        sport: SportId,
        surface: Option<SurfaceKind>,
        seed: u64,
    }
    let scenarios = [
        Scenario {
            name: "tennis_hard",
            sport: SportId::TennisItf,
            surface: Some(SurfaceKind::TennisHard),
            seed: 0x1001,
        },
        Scenario {
            name: "tennis_clay",
            sport: SportId::TennisItf,
            surface: Some(SurfaceKind::TennisClay),
            seed: 0x1002,
        },
        Scenario {
            name: "tennis_grass",
            sport: SportId::TennisItf,
            surface: Some(SurfaceKind::TennisGrass),
            seed: 0x1003,
        },
        Scenario {
            name: "pickleball_usapa_2026",
            sport: SportId::PickleballUsapa2026,
            surface: None,
            seed: 0x2001,
        },
        Scenario {
            name: "soccer_fifa",
            sport: SportId::SoccerFifa,
            surface: None,
            seed: 0x3001,
        },
        Scenario {
            name: "football_nfl",
            sport: SportId::FootballNfl,
            surface: None,
            seed: 0x4001,
        },
        Scenario {
            name: "basketball_nba_fiba",
            sport: SportId::BasketballNbaFiba,
            surface: None,
            seed: 0x5001,
        },
        Scenario {
            name: "padel_fip",
            sport: SportId::PadelFip,
            surface: None,
            seed: 0x6001,
        },
        Scenario {
            name: "table_tennis_ittf",
            sport: SportId::TableTennisIttf,
            surface: None,
            seed: 0x7001,
        },
        Scenario {
            name: "volleyball_fivb",
            sport: SportId::VolleyballFivb,
            surface: None,
            seed: 0x8001,
        },
        Scenario {
            name: "badminton_bwf",
            sport: SportId::BadmintonBwf,
            surface: None,
            seed: 0x9001,
        },
        Scenario {
            name: "baseball_mlb",
            sport: SportId::BaseballMlb,
            surface: None,
            seed: 0xA001,
        },
        Scenario {
            name: "golf_usga",
            sport: SportId::GolfUsga,
            surface: None,
            seed: 0xB001,
        },
    ];

    let checkpoints: [u64; 5] = [1, 60, 240, 1200, 10_000];
    let alphas: [f64; 5] = [0.0, 0.25, 0.5, 0.75, 1.0];
    let mut entries = Vec::new();

    for sc in &scenarios {
        let mut world = WorldState::with_team_roster(sc.sport, sc.surface, sc.seed, 240, 1);
        let (p, v, w) = bench_launch(sc.sport);
        let launch_p = Vec3Fixed::from_f64(p[0], p[1], p[2]);
        let launch_v = Vec3Fixed::from_f64(v[0], v[1], v[2]);
        let launch_w = Vec3Fixed::from_f64(w[0], w[1], w[2]);
        world.launch_ball(launch_p, launch_v, launch_w).unwrap();

        let mut cp_hashes = Vec::new();
        let mut controls = [AthleteInput::default(); MAX_ATHLETES];

        for tick in 1..=10_000_u64 {
            controls[0] = scripted_input(tick, 0);
            controls[1] = scripted_input(tick, 1);
            step_world(&mut world, &controls);
            if tick % 480 == 0 && tick < 10_000 {
                world.launch_ball(launch_p, launch_v, launch_w).unwrap();
            }
            if checkpoints.contains(&tick) {
                cp_hashes.push(format!("\"{}\": \"{}\"", tick, hex64(world_state_hash(&world))));
            }
        }

        let mut cont_entries = Vec::new();
        for &a in &alphas {
            let pose = world.evaluate_continuous(Fixed64::from_f64(a));
            let cp = pose.pos.to_f64_array();
            let cv = pose.vel.to_f64_array();
            cont_entries.push(format!(
                "{{\"alpha\": {}, \"pos\": [{}, {}, {}], \"vel\": [{}, {}, {}]}}",
                a, cp[0], cp[1], cp[2], cv[0], cv[1], cv[2]
            ));
        }

        let surface_u8 = sc.surface.map(|s| s as u8).unwrap_or(255);
        entries.push(format!(
            concat!(
                "    {{\n",
                "      \"name\": \"{}\",\n",
                "      \"sport_id\": {},\n",
                "      \"surface_id\": {},\n",
                "      \"seed\": {},\n",
                "      \"launch_pos\": [{}, {}, {}],\n",
                "      \"launch_vel\": [{}, {}, {}],\n",
                "      \"launch_omega\": [{}, {}, {}],\n",
                "      \"checkpoints\": {{ {} }},\n",
                "      \"ball_pos_q32\": [\"{}\", \"{}\", \"{}\"],\n",
                "      \"ball_vel_q32\": [\"{}\", \"{}\", \"{}\"],\n",
                "      \"continuous\": [{}]\n",
                "    }}"
            ),
            sc.name,
            sc.sport as u8,
            surface_u8,
            sc.seed,
            p[0],
            p[1],
            p[2],
            v[0],
            v[1],
            v[2],
            w[0],
            w[1],
            w[2],
            cp_hashes.join(", "),
            world.ball.pos.x.raw(),
            world.ball.pos.y.raw(),
            world.ball.pos.z.raw(),
            world.ball.vel.x.raw(),
            world.ball.vel.y.raw(),
            world.ball.vel.z.raw(),
            cont_entries.join(", ")
        ));
    }

    format!("[\n{}\n  ]", entries.join(",\n"))
}

fn run_bench_100k() -> String {
    let mut controls = [AthleteInput::default(); MAX_ATHLETES];
    controls[0].move_x = Fixed64::from_f64(0.45);
    controls[0].move_z = Fixed64::from_f64(-0.25);
    controls[1].move_x = Fixed64::from_f64(-0.35);

    let mut entries = Vec::new();
    for &sport in &SportId::ALL {
        let mut world = WorldState::new(sport, None, 0xA60_2026_u64);
        let (p, v, w) = bench_launch(sport);
        let lp = Vec3Fixed::from_f64(p[0], p[1], p[2]);
        let lv = Vec3Fixed::from_f64(v[0], v[1], v[2]);
        let lw = Vec3Fixed::from_f64(w[0], w[1], w[2]);
        world.launch_ball(lp, lv, lw).unwrap();

        for i in 0..100_000usize {
            let _obs = step_world(&mut world, &controls);
            if i % 600 == 599 {
                world.launch_ball(lp, lv, lw).unwrap();
            }
        }
        entries.push(format!(
            "    {{\"sport\": \"{}\", \"sport_id\": {}, \"hash_100k\": \"{}\"}}",
            sport.slug(),
            sport as u8,
            hex64(world_state_hash(&world))
        ));
    }
    format!("[\n{}\n  ]", entries.join(",\n"))
}

fn run_team_rosters_and_rates() -> String {
    let cases: [(&str, SportId, u32, u8, u64, u32); 4] = [
        ("tennis_2v2_240hz", SportId::TennisItf, 240, 2, 0x7001, 240),
        ("basketball_5v5_240hz", SportId::BasketballNbaFiba, 240, 5, 0x7002, 240),
        ("soccer_11v11_60hz", SportId::SoccerFifa, 60, 11, 0x7003, 180),
        ("football_11v11_1000hz", SportId::FootballNfl, 1000, 11, 0x7004, 500),
    ];

    let mut entries = Vec::new();
    for &(name, sport, sim_hz, per_team, seed, steps) in &cases {
        let mut world = WorldState::with_team_roster(sport, None, seed, sim_hz, per_team);
        let (p, v, w) = bench_launch(sport);
        world.launch_ball(
            Vec3Fixed::from_f64(p[0], p[1], p[2]),
            Vec3Fixed::from_f64(v[0], v[1], v[2]),
            Vec3Fixed::from_f64(w[0], w[1], w[2]),
        ).unwrap();

        let active = world.active_athlete_count as usize;
        let mut controls = [AthleteInput::default(); MAX_ATHLETES];
        for tick in 1..=(steps as u64) {
            for idx in 0..active {
                controls[idx] = scripted_input(tick, idx as u8);
            }
            step_world(&mut world, &controls);
        }

        let last_idx = active - 1;
        let p0 = world.athletes[0].pos.to_f64_array();
        let plast = world.athletes[last_idx].pos.to_f64_array();

        entries.push(format!(
            concat!(
                "    {{\n",
                "      \"name\": \"{}\",\n",
                "      \"sport_id\": {},\n",
                "      \"sim_hz\": {},\n",
                "      \"athletes_per_team\": {},\n",
                "      \"active_athletes\": {},\n",
                "      \"seed\": {},\n",
                "      \"steps\": {},\n",
                "      \"hash\": \"{}\",\n",
                "      \"athlete0_pos\": [{}, {}, {}],\n",
                "      \"athlete_last_pos\": [{}, {}, {}]\n",
                "    }}"
            ),
            name,
            sport as u8,
            sim_hz,
            per_team,
            active,
            seed,
            steps,
            hex64(world_state_hash(&world)),
            p0[0],
            p0[1],
            p0[2],
            plast[0],
            plast[1],
            plast[2]
        ));
    }
    format!("[\n{}\n  ]", entries.join(",\n"))
}

fn run_batch_soa_simd() -> String {
    let cases: [(&str, SportId, usize, u32, u64); 6] = [
        ("tennis_64w", SportId::TennisItf, 64, 120, 0xB001),
        ("pickleball_64w", SportId::PickleballUsapa2026, 64, 120, 0xB002),
        ("soccer_64w", SportId::SoccerFifa, 64, 120, 0xB003),
        ("football_64w", SportId::FootballNfl, 64, 120, 0xB004),
        ("basketball_64w", SportId::BasketballNbaFiba, 64, 120, 0xB005),
        ("tennis_odd_33w", SportId::TennisItf, 33, 120, 0xB006),
    ];

    let mut entries = Vec::new();
    for &(name, sport, count, steps, seed) in &cases {
        let mut batch = WorldBatch::new(sport, None, count, seed);
        let (p, v, w) = bench_launch(sport);
        batch.launch_fan(
            Vec3Fixed::from_f64(p[0], p[1], p[2]),
            Vec3Fixed::from_f64(v[0], v[1], v[2]),
            Vec3Fixed::from_f64(w[0], w[1], w[2]),
        ).unwrap();
        batch.step_soa_tiled(steps, 16);

        let batch_hash = batch.batch_state_hash();
        let w0_hash = world_state_hash(&batch.worlds[0]);
        let wlast_hash = world_state_hash(&batch.worlds[count - 1]);
        let soa_digest = simd128::soa_kinematics_digest_i64(&batch.soa);
        let speed_sq = simd128::soa_sum_translational_speed_sq_f64(&batch.soa);

        entries.push(format!(
            concat!(
                "    {{\n",
                "      \"name\": \"{}\",\n",
                "      \"sport_id\": {},\n",
                "      \"world_count\": {},\n",
                "      \"steps\": {},\n",
                "      \"seed\": {},\n",
                "      \"batch_hash\": \"{}\",\n",
                "      \"world0_hash\": \"{}\",\n",
                "      \"world_last_hash\": \"{}\",\n",
                "      \"soa_digest_i64\": \"{}\",\n",
                "      \"sum_speed_sq\": {}\n",
                "    }}"
            ),
            name,
            sport as u8,
            count,
            steps,
            seed,
            hex64(batch_hash),
            hex64(w0_hash),
            hex64(wlast_hash),
            hex64(soa_digest),
            speed_sq
        ));
    }
    format!("[\n{}\n  ]", entries.join(",\n"))
}

fn run_ggpo_cross_arch() -> String {
    let total_frames: u64 = 1200;
    let seed: u64 = 0x6690_1337;
    let (p, v, w) = bench_launch(SportId::TennisItf);

    let mut base_world = WorldState::with_team_roster(SportId::TennisItf, None, seed, 240, 1);
    base_world.launch_ball(
        Vec3Fixed::from_f64(p[0], p[1], p[2]),
        Vec3Fixed::from_f64(v[0], v[1], v[2]),
        Vec3Fixed::from_f64(w[0], w[1], w[2]),
    ).unwrap();

    // 1. Canonical lockstep ground truth (zero network delay)
    let mut truth = base_world.clone();
    let mut truth_checkpoints = Vec::new();
    let cp_frames: [u64; 6] = [100, 300, 600, 900, 1150, 1200];
    let mut controls = [AthleteInput::default(); MAX_ATHLETES];
    for f in 0..total_frames {
        controls[0] = scripted_input(f, 0);
        controls[1] = scripted_input(f, 1);
        step_world(&mut truth, &controls);
        let post_frame = f + 1;
        if cp_frames.contains(&post_frame) {
            truth_checkpoints.push(format!(
                "\"{}\": \"{}\"",
                post_frame,
                hex64(world_state_hash(&truth))
            ));
        }
    }

    // 2. Native Peer A (local athlete 0) experiencing jittered delivery of remote athlete 1
    let mut peer_a =
        RollbackSession::<HIGH_RATE_ROLLBACK_WINDOW>::new_boxed(base_world, 1_u32 << 0);
    let mut pending_b_to_a: Vec<(u64, u64, AthleteInput)> = Vec::new();
    for f in 0..total_frames {
        let in0 = scripted_input(f, 0);
        let in1 = scripted_input(f, 1);
        let delay = 2 + ((f.wrapping_mul(17) ^ (f >> 2)) % 15); // 2..=16 frame jitter (~70ms @ 240Hz)
        let deliver_at = (f + delay).min(total_frames - 1);
        pending_b_to_a.push((deliver_at, f, in1));

        peer_a.advance_local(&[(0, in0)]);

        let mut i = 0;
        while i < pending_b_to_a.len() {
            if pending_b_to_a[i].0 <= f {
                let (_, pkt_frame, pkt_in) = pending_b_to_a.swap_remove(i);
                peer_a.receive_remote_input(pkt_frame, 1, pkt_in);
            } else {
                i += 1;
            }
        }
    }
    // Flush any remaining packets
    for (_, pkt_frame, pkt_in) in pending_b_to_a {
        peer_a.receive_remote_input(pkt_frame, 1, pkt_in);
    }

    let (conf_frame, conf_hash) = peer_a.confirmed_state_hash();
    let final_hash = peer_a.state_hash();
    assert_eq!(conf_frame, total_frames);
    assert_eq!(final_hash, world_state_hash(&truth));
    assert_eq!(conf_hash, final_hash);

    format!(
        concat!(
            "{{\n",
            "    \"total_frames\": {},\n",
            "    \"seed\": {},\n",
            "    \"truth_checkpoints\": {{ {} }},\n",
            "    \"native_peer_a_confirmed_frame\": {},\n",
            "    \"native_peer_a_confirmed_hash\": \"{}\",\n",
            "    \"native_peer_a_rollbacks\": {}\n",
            "  }}"
        ),
        total_frames,
        seed,
        truth_checkpoints.join(", "),
        conf_frame,
        hex64(conf_hash),
        peer_a.stats().total_rollbacks
    )
}

fn run_rule_kernels() -> String {
    // ITF Tennis rule sequence including ServeLanding (in-box, net-cord let, fault, double fault) + points
    let mut tennis = RuleKernel::new(TennisRuleProfile::new(TennisConfig {
        best_of_sets: 3,
        tiebreak_target: 7,
        final_set_tiebreak: true,
    }));
    tennis.step(&TennisEvent::StartMatch);
    let mut tennis_hashes = vec![format!("\"{}\"", hex64(tennis.state_hash()))];
    // Deuce court serve let (touched net cord inside box -> preserves 1st serve)
    tennis.step(&TennisEvent::ServeLanding {
        pos_x: Fixed64::from_f64(4.5),
        pos_z: Fixed64::from_f64(2.0),
        touched_net_cord: true,
        foot_fault: false,
    });
    tennis_hashes.push(format!("\"{}\"", hex64(tennis.state_hash())));
    // 1st serve fault (long)
    tennis.step(&TennisEvent::ServeLanding {
        pos_x: Fixed64::from_f64(7.2),
        pos_z: Fixed64::from_f64(2.0),
        touched_net_cord: false,
        foot_fault: false,
    });
    tennis_hashes.push(format!("\"{}\"", hex64(tennis.state_hash())));
    // 2nd serve fault (foot fault -> double fault, point awarded to receiver)
    tennis.step(&TennisEvent::ServeLanding {
        pos_x: Fixed64::from_f64(4.5),
        pos_z: Fixed64::from_f64(2.0),
        touched_net_cord: false,
        foot_fault: true,
    });
    tennis_hashes.push(format!("\"{}\"", hex64(tennis.state_hash())));
    // Subsequent rally points
    for &team in &[0u8, 0, 1, 0, 0, 1, 1, 0] {
        tennis.step(&TennisEvent::PointWon { team });
        tennis_hashes.push(format!("\"{}\"", hex64(tennis.state_hash())));
    }

    // USAPA 2026 Pickleball doubles sequence including §9.B NVZ momentum carry-in fault
    let mut pb = RuleKernel::new(Pickleball2026RuleProfile::new(Pickleball2026Config {
        scoring_mode: PickleballScoringMode::SideOut,
        doubles: true,
        target_points: 11,
        win_by: 2,
        best_of_games: 3,
    }));
    let pb_events = [
        Pickleball2026Event::StartMatch,
        Pickleball2026Event::Serve {
            server: PlayerId(0),
            side: CourtSide::RightEven,
        },
        Pickleball2026Event::BallCrossedNet,
        Pickleball2026Event::BallBounced {
            pos_x: Fixed64::from_f64(4.5),
            pos_z: Fixed64::from_f64(-1.0),
            in_bounds: true,
        },
        Pickleball2026Event::PlayerHit {
            player: PlayerId(2),
            team: 1,
            in_nvz: false,
        },
        Pickleball2026Event::BallCrossedNet,
        Pickleball2026Event::BallBounced {
            pos_x: Fixed64::from_f64(-4.5),
            pos_z: Fixed64::from_f64(-1.0),
            in_bounds: true,
        },
        // Two-bounce rule satisfied; Player 0 hits a legal volley outside NVZ
        Pickleball2026Event::PlayerHit {
            player: PlayerId(0),
            team: 0,
            in_nvz: false,
        },
        // Momentum carries Player 0 into the NVZ (§9.B fault!)
        Pickleball2026Event::NvzMomentumEntry {
            player: PlayerId(0),
            team: 0,
        },
        // Next rally: Player 2 serves, Team 0 commits OutOfBounds fault
        Pickleball2026Event::Serve {
            server: PlayerId(2),
            side: CourtSide::RightEven,
        },
        Pickleball2026Event::Fault {
            offending_team: 0,
            reason: FaultReason::OutOfBounds,
        },
    ];
    let mut pb_hashes = Vec::new();
    for ev in &pb_events {
        pb.step(ev);
        pb_hashes.push(format!("\"{}\"", hex64(pb.state_hash())));
    }

    format!(
        concat!(
            "{{\n",
            "    \"tennis_hashes\": [{}],\n",
            "    \"pickleball_hashes\": [{}]\n",
            "  }}"
        ),
        tennis_hashes.join(", "),
        pb_hashes.join(", ")
    )
}

fn run_team_multi_body_parity() -> String {
    // 1. 5v5 Basketball: possession + legal stationary screen + pass release & catch
    let mut bball = WorldState::with_regulation_roster(SportId::BasketballNbaFiba, None, 0xA401, 240);
    bball.set_athlete_pose(0, Vec3Fixed::from_f64(-2.0, 0.0, 0.0), Vec3Fixed::ZERO);
    bball.set_athlete_pose(1, Vec3Fixed::from_f64(-2.0, 0.0, 4.0), Vec3Fixed::ZERO);
    bball.set_athlete_pose(4, Vec3Fixed::from_f64(0.0, 0.0, 0.0), Vec3Fixed::ZERO);
    bball.set_athlete_pose(5, Vec3Fixed::from_f64(0.30, 0.0, 0.0), Vec3Fixed::from_f64(-4.0, 0.0, 0.0));
    for d in 6..10 {
        bball.set_athlete_pose(d as u8, Vec3Fixed::from_f64(8.0, 0.0, (d as f64 - 7.5) * 1.5), Vec3Fixed::ZERO);
    }
    bball.give_ball_possession(0);
    let mut b_ctrl = [AthleteInput::default(); MAX_ATHLETES];
    let obs_scr = step_world(&mut bball, &b_ctrl);
    assert!(obs_scr.screen_contact && obs_scr.screen_legal);
    b_ctrl[0] = AthleteInput {
        aim_x: Fixed64::ZERO,
        aim_z: Fixed64::ONE,
        shot_type: ShotType::Pass,
        strike_pressed: true,
        ..AthleteInput::default()
    };
    step_world(&mut bball, &b_ctrl);
    b_ctrl[0] = AthleteInput::default();
    for _ in 0..120 {
        step_world(&mut bball, &b_ctrl);
    }
    let bball_hash = world_state_hash(&bball);
    let bball_carrier = bball.ball.carrier_id;

    // 2. 11v11 Soccer: FIFA Law 11 offside mask + pass release & offside detection
    let mut soccer = WorldState::with_regulation_roster(SportId::SoccerFifa, None, 0xA402, 240);
    for d in 11..22 {
        let p = soccer.athletes[d].pos;
        if p.z.abs() < Fixed64::from_f64(3.0) && p.x < Fixed64::from_f64(45.0) {
            soccer.set_athlete_pose(d as u8, Vec3Fixed::new(p.x, Fixed64::ZERO, Fixed64::from_f64(12.0)), Vec3Fixed::ZERO);
        }
    }
    soccer.set_athlete_pose(7, Vec3Fixed::from_f64(28.0, 0.0, 0.0), Vec3Fixed::ZERO);
    soccer.give_ball_possession(7);
    soccer.set_athlete_pose(9, Vec3Fixed::from_f64(39.0, 0.0, 0.0), Vec3Fixed::ZERO);
    let offside_mask = soccer.compute_soccer_offside_mask(0, 7);
    let mut s_ctrl = [AthleteInput::default(); MAX_ATHLETES];
    s_ctrl[7] = AthleteInput {
        aim_x: Fixed64::ONE,
        aim_z: Fixed64::ZERO,
        shot_type: ShotType::Pass,
        strike_pressed: true,
        ..AthleteInput::default()
    };
    step_world(&mut soccer, &s_ctrl);
    s_ctrl[7] = AthleteInput::default();
    s_ctrl[9].move_x = Fixed64::NEG_ONE;
    let mut offside_tick = 0u64;
    for t in 1..=240u64 {
        let obs = step_world(&mut soccer, &s_ctrl);
        if obs.offside_detected && offside_tick == 0 {
            offside_tick = t;
        }
    }
    let soccer_hash = world_state_hash(&soccer);

    format!(
        concat!(
            "{{\n",
            "    \"bball_hash\": \"{}\",\n",
            "    \"bball_carrier\": {},\n",
            "    \"soccer_offside_mask\": {},\n",
            "    \"soccer_offside_tick\": {},\n",
            "    \"soccer_hash\": \"{}\"\n",
            "  }}"
        ),
        hex64(bball_hash),
        bball_carrier,
        offside_mask,
        offside_tick,
        hex64(soccer_hash),
    )
}

fn main() {
    let hw = HardwareProfile::detect();
    println!(
        concat!(
            "{{\n",
            "  \"host_arch\": \"{}\",\n",
            "  \"host_simd\": \"{}\",\n",
            "  \"five_sports\": {},\n",
            "  \"bench_100k\": {},\n",
            "  \"team_rosters\": {},\n",
            "  \"batch_soa\": {},\n",
            "  \"ggpo_cross_arch\": {},\n",
            "  \"rule_kernels\": {},\n",
            "  \"team_multi_body\": {}\n",
            "}}"
        ),
        hw.arch_slug(),
        hw.simd_tier.slug(),
        run_five_sport_trajectories(),
        run_bench_100k(),
        run_team_rosters_and_rates(),
        run_batch_soa_simd(),
        run_ggpo_cross_arch(),
        run_rule_kernels(),
        run_team_multi_body_parity()
    );
}
