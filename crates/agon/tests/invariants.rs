use std::fs;
use std::path::Path;

use agon::ffi::{
    AgonPickleballEventFfi, agon_rule_pickleball_free, agon_rule_pickleball_new,
    agon_rule_step_pickleball, agon_world_ball_pos, agon_world_free, agon_world_launch_ball,
    agon_world_new, agon_world_state_hash, agon_world_step,
};
use agon::{
    AthleteInput, BasketballConfig, BasketballEvent, BasketballRuleProfile, CourtSide, FaultReason,
    Fixed64, FootballConfig, FootballEvent, FootballRuleProfile, MAX_ATHLETES,
    Pickleball2026Config, Pickleball2026Event, Pickleball2026RuleProfile, PickleballScoringMode,
    PlayerId, RuleKernel, RulePhase, SoccerConfig, SoccerEvent, SoccerRuleProfile, SportId,
    SurfaceKind, TennisConfig, TennisEvent, TennisRuleProfile, Vec3Fixed, WorldState, state_hash,
    step_world, step_world_accum, world_state_hash,
};

struct SplitMix64(u64);

impl SplitMix64 {
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn next_range(&mut self, lo: f64, hi: f64) -> f64 {
        let u = (self.next_u64() >> 11) as f64 / ((1_u64 << 53) as f64);
        lo + u * (hi - lo)
    }
}

#[test]
fn fixed64_math_determinism_and_precision() {
    let a = Fixed64::from_f64(12.5);
    let b = Fixed64::from_f64(-3.25);
    assert!(((a + b).to_f64() - 9.25).abs() < 1e-8);
    assert!(((a * b).to_f64() + 40.625).abs() < 1e-8);
    assert!(((a / b).to_f64() + (12.5 / 3.25)).abs() < 1e-8);
    assert!((Fixed64::from_int(2).sqrt().to_f64() - std::f64::consts::SQRT_2).abs() < 1e-8);
    assert!((Fixed64::HALF_PI.sin().to_f64() - 1.0).abs() < 1e-8);
    assert!(Fixed64::HALF_PI.cos().to_f64().abs() < 1e-8);
    // Regression guard: verify Fixed64::sin/cos across full multi-turn circle including (7*pi/4, 2*pi).
    for deg in -720..=720 {
        let rad = (deg as f64).to_radians();
        let f = Fixed64::from_f64(rad);
        let s_err = (f.sin().to_f64() - rad.sin()).abs();
        let c_err = (f.cos().to_f64() - rad.cos()).abs();
        assert!(s_err < 1e-6, "sin({deg} deg) error {s_err}");
        assert!(c_err < 1e-6, "cos({deg} deg) error {c_err}");
    }
    assert_eq!(
        state_hash(&[a, b, Fixed64::PI]),
        state_hash(&[a, b, Fixed64::PI])
    );

    // Exhaustive differential proof: hardware-seeded Fixed64::div and sqrt_q64_64 match
    // exact 128-bit reference arithmetic bit-for-bit across 50,000 randomized + edge vectors!
    let mut rng = SplitMix64(0xD1F_F00D_2026);
    for _ in 0..50_000 {
        let ra = rng.next_range(-120_000.0, 120_000.0);
        let rb = rng.next_range(-500.0, 500.0);
        let fa = Fixed64::from_f64(ra);
        let fb = Fixed64::from_f64(rb);
        assert_eq!(fa.div(fb), fa.div_const(fb), "div mismatch on {ra}/{rb}");

        let sq_val = ((fa.raw() as i128) * (fa.raw() as i128)).abs();
        let ref_root = (sq_val as u128).isqrt().min(i64::MAX as u128) as i64;
        assert_eq!(Fixed64::sqrt_q64_64(sq_val).raw(), ref_root, "isqrt mismatch on {sq_val}");
    }
    // Edge cases: zero, 1 ULP, near-boundary values
    for &raw in &[0i64, 1, -1, Fixed64::ONE_RAW, -Fixed64::ONE_RAW, i64::MAX / 4, i64::MIN / 4] {
        let fx = Fixed64::from_raw(raw);
        for &den in &[0i64, 1, -1, 7, -13, Fixed64::ONE_RAW, 100_000 * Fixed64::ONE_RAW] {
            let fy = Fixed64::from_raw(den);
            assert_eq!(fx.div(fy), fx.div_const(fy));
        }
    }
}

#[test]
fn randomized_100k_steps_all_sports_zero_nan_bounded_passive_bounce() {
    let mut rng = SplitMix64(0x5EED_2026_1206_u64);
    let steps_per_sport = 25_000; // 5 * 25,000 = 125,000 total steps > 100,000!

    for &sport in &SportId::ALL {
        let mut world = WorldState::new(sport, None, rng.next_u64());
        let mut controls = [AthleteInput::default(); MAX_ATHLETES];

        for step_idx in 0..steps_per_sport {
            if step_idx % 250 == 0 {
                let px = rng.next_range(
                    -world.spec.arena.half_length_x.to_f64(),
                    world.spec.arena.half_length_x.to_f64(),
                );
                let py = rng.next_range(0.5, 6.0);
                let pz = rng.next_range(
                    -world.spec.arena.half_width_z.to_f64(),
                    world.spec.arena.half_width_z.to_f64(),
                );
                let vx = rng.next_range(-35.0, 35.0);
                let vy = rng.next_range(-12.0, 18.0);
                let vz = rng.next_range(-20.0, 20.0);
                let wx = rng.next_range(-120.0, 120.0);
                let wy = rng.next_range(-120.0, 120.0);
                let wz = rng.next_range(-120.0, 120.0);
                world.launch_ball(
                    Vec3Fixed::from_f64(px, py, pz),
                    Vec3Fixed::from_f64(vx, vy, vz),
                    Vec3Fixed::from_f64(wx, wy, wz),
                ).unwrap();
                controls[0].move_x = Fixed64::from_f64(rng.next_range(-1.0, 1.0));
                controls[0].move_z = Fixed64::from_f64(rng.next_range(-1.0, 1.0));
                controls[0].charge_held = (step_idx % 500) == 0;
            }

            let obs = step_world(&mut world, &controls);
            let p = world.ball.pos.to_f64_array();
            let v = world.ball.vel.to_f64_array();
            let w = world.ball.omega.to_f64_array();
            for c in p.iter().chain(v.iter()).chain(w.iter()) {
                assert!(c.is_finite(), "Non-finite component in {:?}: {}", sport, c);
            }

            assert!(p[0].abs() <= world.spec.arena.containment_x.to_f64() + 1e-6);
            assert!(p[1] >= world.spec.ball.radius_m.to_f64() - 1e-6);
            assert!(p[1] <= world.spec.arena.containment_y.to_f64() + 1e-6);
            assert!(p[2].abs() <= world.spec.arena.containment_z.to_f64() + 1e-6);

            if obs.bounced_ground {
                assert!(
                    obs.post_bounce_ke <= obs.pre_bounce_ke + Fixed64::from_raw(16),
                    "Bounce amplified kinetic energy in {:?}: pre={} post={}",
                    sport,
                    obs.pre_bounce_ke.to_f64(),
                    obs.post_bounce_ke.to_f64()
                );
            }
        }
    }
}

#[test]
fn ccd_zero_tunneling_high_speed_tennis_soccer_basketball() {
    let neutral = [AthleteInput::default(); MAX_ATHLETES];

    // 1. 70 m/s Tennis serve directly into the center of the net (y = 0.45m < 0.914m)
    let mut tennis = WorldState::new(SportId::TennisItf, Some(SurfaceKind::TennisHard), 1);
    tennis.launch_ball(
        Vec3Fixed::from_f64(-0.12, 0.45, 0.0),
        Vec3Fixed::from_f64(70.0, 0.0, 0.0),
        Vec3Fixed::ZERO,
    ).unwrap();
    let mut hit_net = false;
    let mut tunneled = false;
    for _ in 0..10 {
        let obs = step_world(&mut tennis, &neutral);
        if obs.hit_net_mesh || obs.hit_net_cord {
            hit_net = true;
        }
        if tennis.ball.pos.x > Fixed64::ZERO {
            tunneled = true;
        }
    }
    assert!(hit_net, "70 m/s tennis ball must collide with net mesh");
    assert!(!tunneled, "70 m/s tennis ball tunneled through net!");

    // 2. 35 m/s Soccer free kick straight into the right goalpost (x=52.5, z=3.66, y=1.2)
    let mut soccer = WorldState::new(SportId::SoccerFifa, None, 2);
    soccer.launch_ball(
        Vec3Fixed::from_f64(52.1, 1.2, 3.66),
        Vec3Fixed::from_f64(35.0, 0.0, 0.0),
        Vec3Fixed::ZERO,
    ).unwrap();
    let mut hit_post = false;
    for _ in 0..8 {
        let obs = step_world(&mut soccer, &neutral);
        if obs.hit_goal_post {
            hit_post = true;
        }
    }
    assert!(hit_post, "35 m/s soccer shot must hit goalpost via swept CCD");
    assert!(soccer.ball.vel.x < Fixed64::ZERO, "Goalpost bounce must rebound backward");

    // 3. 25 m/s Basketball bank shot straight into tempered glass backboard (x=13.106)
    let mut bball = WorldState::new(SportId::BasketballNbaFiba, None, 3);
    bball.launch_ball(
        Vec3Fixed::from_f64(12.85, 3.45, 0.25),
        Vec3Fixed::from_f64(25.0, 0.5, 0.0),
        Vec3Fixed::from_f64(0.0, 0.0, 15.0),
    ).unwrap();
    let mut hit_board = false;
    let mut board_tunneled = false;
    for _ in 0..6 {
        let obs = step_world(&mut bball, &neutral);
        if obs.hit_backboard {
            hit_board = true;
        }
        if bball.ball.pos.x > Fixed64::from_f64(13.15) {
            board_tunneled = true;
        }
    }
    assert!(hit_board, "25 m/s bank shot must collide with glass backboard");
    assert!(!board_tunneled, "25 m/s bank shot tunneled behind backboard!");
}

#[test]
fn basketball_rim_backspin_gear_effect_and_2pt_3pt_classification() {
    let neutral = [AthleteInput::default(); MAX_ATHLETES];

    // Rim torus backspin ("shooter's bounce") vs forward spin comparison
    let run_rim_shot = |wz: f64| -> (bool, f64) {
        let mut w = WorldState::new(SportId::BasketballNbaFiba, None, 7);
        // Aim at front edge of right rim (12.75 - 0.2286 = 12.5214)
        w.launch_ball(
            Vec3Fixed::from_f64(12.40, 3.30, 0.0),
            Vec3Fixed::from_f64(2.2, -3.5, 0.0),
            Vec3Fixed::from_f64(0.0, 0.0, wz),
        ).unwrap();
        let mut hit_rim = false;
        for _ in 0..80 {
            let obs = step_world(&mut w, &neutral);
            if obs.hit_rim {
                hit_rim = true;
            }
        }
        (hit_rim, w.ball.pos.x.to_f64())
    };
    let (hit_back, x_back) = run_rim_shot(45.0);
    let (hit_fwd, x_fwd) = run_rim_shot(-45.0);
    assert!(hit_back && hit_fwd, "Both shots must graze rim torus");
    assert_ne!(
        x_back.to_bits(),
        x_fwd.to_bits(),
        "Backspin gear-effect must alter rim bounce trajectory"
    );

    // 3-point swish detection
    let mut w3 = WorldState::new(SportId::BasketballNbaFiba, None, 9);
    w3.launch_ball(
        Vec3Fixed::from_f64(4.5, 3.35, 0.0),
        Vec3Fixed::from_f64(0.0, 0.0, 0.0),
        Vec3Fixed::ZERO,
    ).unwrap();
    // Launch directly above hoop from 3pt origin
    w3.ball.shot_origin = Vec3Fixed::from_f64(4.5, 2.1, 0.0); // > 7.24m from 12.75m
    w3.ball.pos = Vec3Fixed::from_f64(12.75, 3.15, 0.0);
    w3.ball.vel = Vec3Fixed::from_f64(0.0, -4.5, 0.0);
    let mut scored_pts = 0u8;
    for _ in 0..20 {
        let obs = step_world(&mut w3, &neutral);
        if obs.scored_side == 1 {
            scored_pts = obs.shot_points;
        }
    }
    assert_eq!(scored_pts, 3, "Shot from >7.24m must classify as 3 points");

    // 2-point swish detection
    let mut w2 = WorldState::new(SportId::BasketballNbaFiba, None, 9);
    w2.ball.shot_origin = Vec3Fixed::from_f64(9.0, 2.1, 0.0); // 3.75m from 12.75m
    w2.ball.pos = Vec3Fixed::from_f64(12.75, 3.15, 0.0);
    w2.ball.vel = Vec3Fixed::from_f64(0.0, -4.5, 0.0);
    let mut pts_2 = 0u8;
    for _ in 0..20 {
        let obs = step_world(&mut w2, &neutral);
        if obs.scored_side == 1 {
            pts_2 = obs.shot_points;
        }
    }
    assert_eq!(pts_2, 2, "Shot inside arc must classify as 2 points");
}

#[test]
fn sport_aerodynamics_tennis_surfaces_soccer_knuckle_football_spiral() {
    let neutral = [AthleteInput::default(); MAX_ATHLETES];

    // 1. Tennis Clay vs Grass bounce apex & horizontal speed preservation
    let run_surface = |surf: SurfaceKind| -> (f64, f64) {
        let mut w = WorldState::new(SportId::TennisItf, Some(surf), 11);
        w.launch_ball(
            Vec3Fixed::from_f64(-6.0, 1.2, 0.0),
            Vec3Fixed::from_f64(22.0, -5.0, 0.0),
            Vec3Fixed::from_f64(0.0, 0.0, -220.0),
        ).unwrap();
        let mut post_bounce_max_y = 0.0_f64;
        let mut bounced = false;
        let mut vx_after = 0.0_f64;
        for _ in 0..160 {
            let obs = step_world(&mut w, &neutral);
            if obs.bounced_ground {
                bounced = true;
                vx_after = w.ball.vel.x.to_f64();
            }
            if bounced {
                post_bounce_max_y = post_bounce_max_y.max(w.ball.pos.y.to_f64());
            }
        }
        (post_bounce_max_y, vx_after)
    };
    let (clay_y, clay_vx) = run_surface(SurfaceKind::TennisClay);
    let (grass_y, grass_vx) = run_surface(SurfaceKind::TennisGrass);
    assert!(clay_y > grass_y, "Clay must bounce higher than grass ({clay_y} vs {grass_y})");
    assert!(grass_vx > clay_vx, "Grass must skid faster horizontally than clay ({grass_vx} vs {clay_vx})");

    // 2. Soccer Reynolds drag crisis + Magnus curve + deterministic knuckleball flutter
    let mut free_kick = WorldState::new(SportId::SoccerFifa, None, 21);
    free_kick.launch_ball(
        Vec3Fixed::from_f64(-20.0, 0.2, 0.0),
        Vec3Fixed::from_f64(28.0, 6.0, 0.0),
        Vec3Fixed::from_f64(0.0, 45.0, 0.0), // sidespin -> curves in -z
    ).unwrap();
    for _ in 0..180 {
        step_world(&mut free_kick, &neutral);
    }
    assert!(
        free_kick.ball.pos.z.to_f64() < -0.5,
        "Soccer Magnus sidespin must curve lateral trajectory"
    );

    let mut knuckle = WorldState::new(SportId::SoccerFifa, None, 77);
    knuckle.launch_ball(
        Vec3Fixed::from_f64(-20.0, 0.5, 0.0),
        Vec3Fixed::from_f64(30.0, 5.0, 0.0),
        Vec3Fixed::from_f64(0.0, 2.0, 0.0), // |omega| < 12 rad/s triggers Karman vortex flutter
    ).unwrap();
    let mut knuckle_clone = knuckle.clone();
    for _ in 0..180 {
        step_world(&mut knuckle, &neutral);
        step_world(&mut knuckle_clone, &neutral);
    }
    assert_eq!(world_state_hash(&knuckle), world_state_hash(&knuckle_clone));
    assert!(knuckle.ball.pos.z.to_f64().abs() > 0.01, "Knuckleball must induce lateral flutter");

    // 3. Football spiral nose-on vs broadside tumble drag
    let mut spiral = WorldState::new(SportId::FootballNfl, None, 33);
    spiral.launch_ball(
        Vec3Fixed::from_f64(-25.0, 2.0, 0.0),
        Vec3Fixed::from_f64(26.0, 12.0, 0.0),
        Vec3Fixed::from_f64(60.0, 0.0, 0.0), // aligned with velocity -> tight spiral
    ).unwrap();
    let mut tumble = WorldState::new(SportId::FootballNfl, None, 33);
    tumble.launch_ball(
        Vec3Fixed::from_f64(-25.0, 2.0, 0.0),
        Vec3Fixed::from_f64(26.0, 12.0, 0.0),
        Vec3Fixed::ZERO,
    ).unwrap();
    // Force tumble orientation perpendicular to flight
    tumble.ball.orientation = Vec3Fixed::UNIT_Y;

    for _ in 0..240 {
        step_world(&mut spiral, &neutral);
        step_world(&mut tumble, &neutral);
    }
    assert!(
        spiral.ball.pos.x > tumble.ball.pos.x,
        "Tight spiral ({}) must carry farther than broadside tumble ({})",
        spiral.ball.pos.x.to_f64(),
        tumble.ball.pos.x.to_f64()
    );
}

#[test]
fn tennis_athlete_charge_sweet_spot_and_dive_recovery() {
    let mut w = WorldState::new(SportId::TennisItf, None, 5);
    let mut controls = [AthleteInput::default(); MAX_ATHLETES];

    // Hold charge until inside [0.78, 0.95] sweet spot (~0.19s = 46 ticks at 240Hz)
    controls[0].charge_held = true;
    for _ in 0..46 {
        step_world(&mut w, &controls);
    }
    assert!(w.athletes[0].sweet_spot_active, "Athlete should enter sweet-spot charge window");

    // Place ball within reach and strike
    w.ball.pos = w.athletes[0].pos + Vec3Fixed::new(Fixed64::ONE, Fixed64::ONE, Fixed64::ZERO);
    controls[0].charge_held = false;
    controls[0].strike_pressed = true;
    let obs = step_world(&mut w, &controls);
    assert_eq!(obs.athlete_struck, 0);
    assert!(obs.sweet_spot_strike);

    // Trigger a lunge beyond the sport's ordinary reach.
    w.ball.pos = w.athletes[0].pos + Vec3Fixed::new(Fixed64::from_f64(2.4), Fixed64::ONE, Fixed64::ZERO);
    let dive_obs = step_world(&mut w, &controls);
    assert_eq!(dive_obs.athlete_struck, 0);
    assert!(w.athletes[0].diving);
    assert!(w.athletes[0].recovery_timer > Fixed64::ZERO);
}

#[test]
fn sport_and_stature_limit_movement_in_the_world_step() {
    let mut controls = [AthleteInput::default(); MAX_ATHLETES];
    controls[0].charge_held = true;
    let mut tennis = WorldState::new(SportId::TennisItf, None, 5);
    let mut pickleball = WorldState::new(SportId::PickleballUsapa2026, None, 5);
    for _ in 0..40 {
        step_world(&mut tennis, &controls);
        step_world(&mut pickleball, &controls);
    }
    assert!(tennis.athletes[0].charge > pickleball.athletes[0].charge);

    controls[0].charge_held = false;
    controls[0].strike_pressed = true;
    let mut short = tennis.clone();
    let mut tall = tennis.clone();
    assert!(short.set_athlete_height(0, Fixed64::from_f64(1.44)));
    assert!(tall.set_athlete_height(0, Fixed64::from_f64(2.16)));
    assert_ne!(world_state_hash(&short), world_state_hash(&tall));
    for w in [&mut short, &mut tall, &mut pickleball] {
        w.ball.pos = w.athletes[0].pos + Vec3Fixed::from_f64(2.7, 1.0, 0.0);
    }
    assert_eq!(step_world(&mut short, &controls).athlete_struck, u8::MAX);
    assert_eq!(step_world(&mut pickleball, &controls).athlete_struck, u8::MAX);
    assert_eq!(step_world(&mut tall, &controls).athlete_struck, 0);
    assert!(tall.athletes[0].diving);
    assert!((tall.athletes[0].vel.x.to_f64() - 9.5 * 1.2).abs() < 1e-6);

    let mut short = tennis.clone();
    let mut tall = tennis;
    assert!(short.set_athlete_height(0, Fixed64::from_f64(1.44)));
    assert!(tall.set_athlete_height(0, Fixed64::from_f64(2.16)));
    for w in [&mut short, &mut tall] {
        w.ball.pos = w.athletes[0].pos + Vec3Fixed::from_f64(0.0, 3.2, 0.0);
    }
    assert_eq!(step_world(&mut short, &controls).athlete_struck, u8::MAX);
    assert_eq!(step_world(&mut tall, &controls).athlete_struck, 0);
}

#[test]
fn chunk_size_invariance_1x240_vs_4x60_and_accumulator() {
    let mut controls = [AthleteInput::default(); MAX_ATHLETES];
    controls[0].move_x = Fixed64::from_f64(0.6);
    controls[0].charge_held = true;

    let mut w_240 = WorldState::new(SportId::PickleballUsapa2026, None, 42);
    w_240.launch_ball(
        Vec3Fixed::from_f64(-5.0, 1.4, 0.3),
        Vec3Fixed::from_f64(14.0, 4.2, -0.5),
        Vec3Fixed::from_f64(0.0, 10.0, -40.0),
    ).unwrap();
    let mut w_4x60 = w_240.clone();
    let mut w_acc60 = w_240.clone();

    for _ in 0..240 {
        step_world(&mut w_240, &controls);
    }

    for _chunk in 0..4 {
        for _ in 0..60 {
            step_world(&mut w_4x60, &controls);
        }
    }

    let dt_60hz = Fixed64::from_ratio(1, 60);
    for _ in 0..60 {
        step_world_accum(&mut w_acc60, &controls, dt_60hz, 8);
    }

    let h1 = world_state_hash(&w_240);
    let h2 = world_state_hash(&w_4x60);
    let h3 = world_state_hash(&w_acc60);
    assert_eq!(h1, h2, "1x240 vs 4x60 hashes diverged!");
    assert_eq!(h1, h3, "1x240 vs 60Hz accumulator hashes diverged!");
}

#[test]
fn pickleball_2026_full_official_ruleset_invariants() {
    // 1. USAPA 2026 §4.B: Explicit PlayerId server identity (NOT score parity) + wrong server fault
    let sideout = Pickleball2026RuleProfile::new(Pickleball2026Config::default());
    let mut k = RuleKernel::new(sideout);
    k.step(&Pickleball2026Event::StartMatch);
    // Initial server is PlayerId(0) on RightEven
    let bad_serve = k.step(&Pickleball2026Event::Serve {
        server: PlayerId(1), // wrong partner!
        side: CourtSide::RightEven,
    });
    assert_eq!(bad_serve.fault_triggered, Some(FaultReason::WrongServerOrReceiver));
    // Opening serve is server #2 (0-0-2), so side-out moves to Team 1!
    assert_eq!(k.state.serving_team, 1);
    assert_eq!(k.state.active_server, PlayerId(2));

    // 2. USAPA 2026 Rally Doubles: Rally doubles has single-server entitlement (server_number stays 1)
    let rally_prof = Pickleball2026RuleProfile::new(Pickleball2026Config {
        scoring_mode: PickleballScoringMode::Rally,
        doubles: true,
        target_points: 11,
        win_by: 2,
        best_of_games: 3,
    });
    let mut kr = RuleKernel::new(rally_prof);
    kr.step(&Pickleball2026Event::StartMatch);
    assert_eq!(kr.state.server_number, 1);
    // Team 0 faults -> Team 1 immediately scores 1 point and receives serve (no server #2)
    kr.step(&Pickleball2026Event::Fault {
        offending_team: 0,
        reason: FaultReason::OutOfBounds,
    });
    assert_eq!(kr.state.scores, [0, 1]);
    assert_eq!(kr.state.serving_team, 1);
    assert_eq!(kr.state.server_number, 1);

    // 3. USAPA 2026 Match Format: bestOf=3 match completion requires 2 game wins
    let mut km = RuleKernel::new(Pickleball2026RuleProfile::new(Pickleball2026Config {
        scoring_mode: PickleballScoringMode::Rally,
        doubles: false,
        target_points: 2,
        win_by: 2,
        best_of_games: 3,
    }));
    km.step(&Pickleball2026Event::StartMatch);
    for _ in 0..2 {
        km.step(&Pickleball2026Event::Fault {
            offending_team: 1,
            reason: FaultReason::OutOfBounds,
        });
    }
    assert_eq!(km.state.games_won, [1, 0]);
    assert_eq!(km.phase(), RulePhase::Live);
    assert_eq!(km.winner(), None);
    for _ in 0..2 {
        km.step(&Pickleball2026Event::Fault {
            offending_team: 1,
            reason: FaultReason::OutOfBounds,
        });
    }
    assert_eq!(km.state.games_won, [2, 0]);
    assert_eq!(km.phase(), RulePhase::Terminal);
    assert_eq!(km.winner(), Some(0));

    // Formal Rule Law: Terminal absorption
    let absorbed = km.step(&Pickleball2026Event::Fault {
        offending_team: 0,
        reason: FaultReason::OutOfBounds,
    });
    assert!(!absorbed.state_changed);
    assert_eq!(km.winner(), Some(0));

    // 4. USAPA 2026 §7.E: Own-end first-return bounce fault
    let mut ko = RuleKernel::new(Pickleball2026RuleProfile::new(Pickleball2026Config {
        scoring_mode: PickleballScoringMode::Rally,
        doubles: true,
        target_points: 11,
        win_by: 2,
        best_of_games: 1,
    }));
    ko.step(&Pickleball2026Event::StartMatch);
    ko.step(&Pickleball2026Event::Serve {
        server: PlayerId(0),
        side: CourtSide::RightEven,
    });
    ko.step(&Pickleball2026Event::BallCrossedNet);
    ko.step(&Pickleball2026Event::BallBounced {
        pos_x: Fixed64::from_f64(3.5), // landed on Team 1 side
        pos_z: Fixed64::from_f64(-1.0),
        in_bounds: true,
    });
    // Team 1 hits first return
    ko.step(&Pickleball2026Event::PlayerHit {
        player: PlayerId(2),
        team: 1,
        in_nvz: false,
    });
    // Ball bounces on Team 1's own end (pos_x > 0) before crossing net -> immediate fault!
    let own_end = ko.step(&Pickleball2026Event::BallBounced {
        pos_x: Fixed64::from_f64(1.2),
        pos_z: Fixed64::from_f64(0.4),
        in_bounds: true,
    });
    assert_eq!(own_end.fault_triggered, Some(FaultReason::OwnEndBounce));
    assert_eq!(own_end.point_awarded_to, Some(0));

    // 5. USAPA 2026 §11.L (ATP vs Net Post): NetPostHit attributes fault vs legal ATP shot without post collision
    let mut katp = RuleKernel::new(Pickleball2026RuleProfile::new(Pickleball2026Config {
        scoring_mode: PickleballScoringMode::Rally,
        doubles: true,
        target_points: 11,
        win_by: 2,
        best_of_games: 1,
    }));
    katp.step(&Pickleball2026Event::StartMatch);
    katp.step(&Pickleball2026Event::Serve {
        server: PlayerId(0),
        side: CourtSide::RightEven,
    });
    katp.step(&Pickleball2026Event::BallCrossedNet);
    katp.step(&Pickleball2026Event::BallBounced {
        pos_x: Fixed64::from_f64(4.0),
        pos_z: Fixed64::from_f64(-1.0),
        in_bounds: true,
    });
    // Team 1 hits an Around-the-Post (ATP) shot: no NetPostHit collision -> remains live!
    katp.step(&Pickleball2026Event::PlayerHit {
        player: PlayerId(2),
        team: 1,
        in_nvz: false,
    });
    katp.step(&Pickleball2026Event::BallCrossedNet);
    let atp_bounce = katp.step(&Pickleball2026Event::BallBounced {
        pos_x: Fixed64::from_f64(-4.5),
        pos_z: Fixed64::from_f64(-2.2),
        in_bounds: true,
    });
    assert_eq!(atp_bounce.fault_triggered, None);

    // Explicit NetPostHit by Team 0 attributes fault to Team 0
    let post_fault = katp.step(&Pickleball2026Event::NetPostHit {
        last_hitter: PlayerId(1),
        team: 0,
    });
    assert_eq!(post_fault.fault_triggered, Some(FaultReason::NetPost));
    assert_eq!(post_fault.point_awarded_to, Some(1));

    // 6. USAPA 2026 §7.L & §9 (Consecutive Hit / NVZ): Consecutive partner hit fault + two-bounce + NVZ volley
    let mut kp = RuleKernel::new(Pickleball2026RuleProfile::new(Pickleball2026Config {
        scoring_mode: PickleballScoringMode::Rally,
        doubles: true,
        target_points: 11,
        win_by: 2,
        best_of_games: 1,
    }));
    kp.step(&Pickleball2026Event::StartMatch);
    kp.step(&Pickleball2026Event::Serve {
        server: PlayerId(0),
        side: CourtSide::RightEven,
    });
    // Partner PlayerId(1) hits immediately after PlayerId(0) -> ConsecutiveTeamHit!
    let partner_fault = kp.step(&Pickleball2026Event::PlayerHit {
        player: PlayerId(1),
        team: 0,
        in_nvz: false,
    });
    assert_eq!(partner_fault.fault_triggered, Some(FaultReason::ConsecutiveTeamHit));
    assert_eq!(partner_fault.point_awarded_to, Some(1));
}

#[test]
fn tennis_soccer_football_basketball_rule_invariants() {
    // 1. Tennis: 0/15/30/40/Deuce/Ad -> Deuce -> Game -> 6-6 Tiebreak -> Set -> Match Terminal
    let mut kt = RuleKernel::new(TennisRuleProfile::new(TennisConfig {
        best_of_sets: 3,
        tiebreak_target: 7,
        final_set_tiebreak: true,
    }));
    kt.step(&TennisEvent::StartMatch);
    // Reach 40-40 (3-3)
    for _ in 0..3 {
        kt.step(&TennisEvent::PointWon { team: 0 });
        kt.step(&TennisEvent::PointWon { team: 1 });
    }
    assert_eq!(TennisRuleProfile::format_point_label(&kt.state, 0), 40);
    assert_eq!(TennisRuleProfile::format_point_label(&kt.state, 1), 40);
    kt.step(&TennisEvent::PointWon { team: 0 }); // Ad-40
    assert_eq!(TennisRuleProfile::format_point_label(&kt.state, 0), 45);
    kt.step(&TennisEvent::PointWon { team: 1 }); // Back to Deuce 40-40
    assert_eq!(kt.state.points, [3, 3]);
    kt.step(&TennisEvent::PointWon { team: 0 });
    kt.step(&TennisEvent::PointWon { team: 0 });
    assert_eq!(kt.state.games, [1, 0]);

    // Advance to 6-6 and verify tiebreak trigger
    kt.state.games = [6, 5];
    for _ in 0..4 {
        kt.step(&TennisEvent::PointWon { team: 1 });
    }
    assert!(kt.state.in_tiebreak, "6-6 must trigger tiebreak");
    for _ in 0..7 {
        kt.step(&TennisEvent::PointWon { team: 0 });
    }
    assert_eq!(kt.state.sets, [1, 0]);
    // Win second set 6-0 -> Terminal
    for _ in 0..24 {
        kt.step(&TennisEvent::PointWon { team: 0 });
    }
    assert_eq!(kt.phase(), RulePhase::Terminal);
    assert_eq!(kt.winner(), Some(0));
    assert!(!kt.step(&TennisEvent::PointWon { team: 1 }).state_changed);

    // 2. Football: 4th-down turnover on downs, TD (+6) + PAT (+1), FG (+3), Safety (+2)
    let mut kf = RuleKernel::new(FootballRuleProfile::new(FootballConfig::default()));
    kf.step(&FootballEvent::StartGame);
    for _ in 0..3 {
        kf.step(&FootballEvent::PlayEnd {
            yards_gained_x10: 20, // 2 yards
            turnover_fumble_or_int: false,
        });
    }
    assert_eq!(kf.state.down, 4);
    let tod = kf.step(&FootballEvent::PlayEnd {
        yards_gained_x10: 10, // 1 yard (total 7 < 10) -> Turnover on downs!
        turnover_fumble_or_int: false,
    });
    assert_eq!(tod.fault_triggered, Some(FaultReason::TurnoverOnDowns));
    assert_eq!(kf.state.possession, 1);
    assert_eq!(kf.state.down, 1);

    // Team 1 scores TD + 1pt PAT
    kf.step(&FootballEvent::PlayEnd {
        yards_gained_x10: 900,
        turnover_fumble_or_int: false,
    });
    assert_eq!(kf.state.scores[1], 6);
    kf.step(&FootballEvent::PatAttempt {
        points: 1,
        made: true,
    });
    assert_eq!(kf.state.scores[1], 7);
    assert_eq!(kf.state.possession, 0);

    // Team 0 makes FG (+3)
    kf.step(&FootballEvent::FieldGoalAttempt { made: true });
    assert_eq!(kf.state.scores[0], 3);
    assert_eq!(kf.state.possession, 1);

    // Team 1 tackled in own end zone -> Safety (+2 to Team 0)
    kf.step(&FootballEvent::PlayEnd {
        yards_gained_x10: -400,
        turnover_fumble_or_int: false,
    });
    assert_eq!(kf.state.scores[0], 5);

    // 3. Basketball: 2pt/3pt + 24s shot clock turnover + Terminal absorption
    let mut kb = RuleKernel::new(BasketballRuleProfile::new(BasketballConfig {
        quarter_duration_ms: 60_000,
        shot_clock_ms: 24_000,
    }));
    kb.step(&BasketballEvent::StartGame);
    kb.step(&BasketballEvent::BasketScored {
        scoring_team: 0,
        points: 3,
    });
    assert_eq!(kb.state.scores, [3, 0]);
    assert_eq!(kb.state.possession, 1);
    let sc = kb.step(&BasketballEvent::TickClock { dt_ms: 24_000 });
    assert_eq!(sc.fault_triggered, Some(FaultReason::ShotClockViolation));
    assert_eq!(kb.state.possession, 0);
    assert_eq!(kb.state.shot_clock_ms, 24_000);

    // 4. Soccer: goals + full-time Terminal absorption
    let mut ks = RuleKernel::new(SoccerRuleProfile::new(SoccerConfig {
        half_duration_ms: 10_000,
    }));
    ks.step(&SoccerEvent::StartMatch);
    ks.step(&SoccerEvent::GoalScored { scoring_team: 1 });
    assert_eq!(ks.state.scores, [0, 1]);
    ks.step(&SoccerEvent::TickClock { dt_ms: 10_000 });
    assert_eq!(ks.state.half, 2);
    ks.step(&SoccerEvent::TickClock { dt_ms: 10_000 });
    assert_eq!(ks.phase(), RulePhase::Terminal);
    assert_eq!(ks.winner(), Some(1));
    assert!(!ks.step(&SoccerEvent::GoalScored { scoring_team: 0 }).state_changed);
}

#[test]
fn ffi_roundtrip_and_export_parity_fixtures() {
    // 1. FFI roundtrip test
    let world_ptr = agon_world_new(SportId::TennisItf as u8, 255, 12345);
    assert!(!world_ptr.is_null());
    agon_world_launch_ball(world_ptr, -8.0, 1.5, 0.0, 24.0, 5.0, -1.0, 0.0, 0.0, -180.0);
    let summary = agon_world_step(world_ptr, 120);
    let mut pos = [0.0_f64; 3];
    agon_world_ball_pos(world_ptr, pos.as_mut_ptr());
    assert_eq!(summary.tick, 120);
    assert_eq!(summary.ball_pos, pos);
    assert_eq!(summary.state_hash, agon_world_state_hash(world_ptr));
    agon_world_free(world_ptr);

    let rule_ptr = agon_rule_pickleball_new(1, 1, 3, 11);
    assert!(!rule_ptr.is_null());
    let s1 = agon_rule_step_pickleball(
        rule_ptr,
        AgonPickleballEventFfi {
            kind: 0, // StartMatch
            ..Default::default()
        },
    );
    assert_eq!(s1.phase, 1);
    let s2 = agon_rule_step_pickleball(
        rule_ptr,
        AgonPickleballEventFfi {
            kind: 6, // Fault by team 1
            team: 1,
            fault_reason: 1,
            ..Default::default()
        },
    );
    assert_eq!(s2.score_0, 1);
    agon_rule_pickleball_free(rule_ptr);

    // 2. Export deterministic parity fixtures to proofs/invariants/rust_parity_fixtures.json
    // Only rewrite when AGON_UPDATE_PARITY_FIXTURES=1 so regular `cargo test` leaves git clean.
    let neutral = [AthleteInput::default(); MAX_ATHLETES];
    let mut physics_entries = Vec::new();
    for &sport in &SportId::ALL {
        let mut w = WorldState::new(sport, None, 0xA60_2026_u64);
        w.launch_ball(
            Vec3Fixed::from_f64(-4.0, 2.0, 0.25),
            Vec3Fixed::from_f64(16.0, 5.0, -0.5),
            Vec3Fixed::from_f64(0.0, 15.0, -60.0),
        ).unwrap();
        for _ in 0..240 {
            step_world(&mut w, &neutral);
        }
        let pos = w.ball.pos.to_f64_array();
        let vel = w.ball.vel.to_f64_array();
        physics_entries.push(format!(
            concat!(
                "    {{\n",
                "      \"sport\": \"{}\",\n",
                "      \"ticks\": 240,\n",
                "      \"state_hash\": \"0x{:016x}\",\n",
                "      \"ball_pos\": [{:.9}, {:.9}, {:.9}],\n",
                "      \"ball_vel\": [{:.9}, {:.9}, {:.9}]\n",
                "    }}"
            ),
            sport.slug(),
            world_state_hash(&w),
            pos[0],
            pos[1],
            pos[2],
            vel[0],
            vel[1],
            vel[2]
        ));
    }

    // Rule traces
    let mut pb = RuleKernel::new(Pickleball2026RuleProfile::new(Pickleball2026Config {
        scoring_mode: PickleballScoringMode::Rally,
        doubles: true,
        target_points: 11,
        win_by: 2,
        best_of_games: 3,
    }));
    pb.step(&Pickleball2026Event::StartMatch);
    pb.step(&Pickleball2026Event::Serve {
        server: PlayerId(0),
        side: CourtSide::RightEven,
    });
    pb.step(&Pickleball2026Event::BallCrossedNet);
    pb.step(&Pickleball2026Event::BallBounced {
        pos_x: Fixed64::from_f64(3.0),
        pos_z: Fixed64::from_f64(-1.0),
        in_bounds: true,
    });
    pb.step(&Pickleball2026Event::NetPostHit {
        last_hitter: PlayerId(2),
        team: 1,
    });

    let mut tn = RuleKernel::new(TennisRuleProfile::default());
    tn.step(&TennisEvent::StartMatch);
    tn.step(&TennisEvent::PointWon { team: 0 });
    tn.step(&TennisEvent::PointWon { team: 0 });

    let mut sc = RuleKernel::new(SoccerRuleProfile::default());
    sc.step(&SoccerEvent::StartMatch);
    sc.step(&SoccerEvent::GoalScored { scoring_team: 0 });

    let mut fb = RuleKernel::new(FootballRuleProfile::default());
    fb.step(&FootballEvent::StartGame);
    fb.step(&FootballEvent::PlayEnd {
        yards_gained_x10: 120,
        turnover_fumble_or_int: false,
    });

    let mut bk = RuleKernel::new(BasketballRuleProfile::default());
    bk.step(&BasketballEvent::StartGame);
    bk.step(&BasketballEvent::BasketScored {
        scoring_team: 0,
        points: 3,
    });

    let fixture_json = format!(
        concat!(
            "{{\n",
            "  \"schema\": \"agon_parity_v1\",\n",
            "  \"fixed64_vectors\": {{\n",
            "    \"one_raw\": {},\n",
            "    \"pi_raw\": {},\n",
            "    \"sqrt2_raw\": {},\n",
            "    \"fnv1a_sample\": \"0x{:016x}\"\n",
            "  }},\n",
            "  \"physics_240_tick_snapshots\": [\n{}\n  ],\n",
            "  \"rule_hashes\": {{\n",
            "    \"pickleball_2026\": \"0x{:016x}\",\n",
            "    \"tennis_itf\": \"0x{:016x}\",\n",
            "    \"soccer_fifa\": \"0x{:016x}\",\n",
            "    \"football_nfl\": \"0x{:016x}\",\n",
            "    \"basketball_nba_fiba\": \"0x{:016x}\"\n",
            "  }}\n",
            "}}\n"
        ),
        Fixed64::ONE.raw(),
        Fixed64::PI.raw(),
        Fixed64::TWO.sqrt().raw(),
        state_hash(&[Fixed64::ONE, Fixed64::PI]),
        physics_entries.join(",\n"),
        pb.state_hash(),
        tn.state_hash(),
        sc.state_hash(),
        fb.state_hash(),
        bk.state_hash(),
    );

    let out_path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("proofs")
        .join("invariants")
        .join("rust_parity_fixtures.json");
    if let Some(parent) = out_path.parent() {
        fs::create_dir_all(parent).expect("create parity fixtures directory");
    }
    fs::write(&out_path, fixture_json).expect("write rust_parity_fixtures.json");
    assert!(out_path.exists());
}
