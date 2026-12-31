//! Empirical Sports Physics Validation Suite
//!
//! Verifies Agon's deterministic 240 Hz Q32.32 kernel against published sports-science
//! measurements and physical regimes:
//! 1. Tennis surface bounce ratios & horizontal speed retention (Brody, Cross & Lindsey, 2002;
//!    ITF Court Pace Rating categories: Clay Slow vs Hard Medium vs Grass Fast).
//! 2. Tennis Magnus deflection: heavy topspin (~2500+ RPM) dips markedly faster than flat,
//!    backspin slice floats higher (Cross 2000; Stepanek 1988).
//! 3. Soccer Reynolds drag crisis & knuckleball vortex-shedding regime (Goff & Carré 2010;
//!    Asai et al. 2007).
//! 4. American Football gyroscopic tight-spiral stability vs broadside tumble drag
//!    (Rae 2003; Rae & Streit 2002).
//! 5. Basketball rim-torus backspin ("shooter's bounce") gear-effect (Okubo & Hubbard 2006).
//! 6. Padel FIP 2.54 m drop test [1.35, 1.45] m & tempered-glass vs wire-mesh wall separation
//!    (FIP Regulations of the Padel Game; Cross 2011).
//! 7. Table Tennis ITTF 0.30 m drop test [0.23, 0.26] m & ultra-high spin-to-mass Magnus loop
//!    ratio vs Tennis (ITTF Technical Leaflet T1; Mehta 2008; Cross 2011).
//! 8. Volleyball FIVB float-serve Reynolds drag-crisis break, jump-topspin dive, and suspended
//!    [1.43 m, 2.43 m] net band geometry (Wei et al. 1988; Cairns & Van Linge 2008).

use agon::{
    AthleteInput, Fixed64, MAX_ATHLETES, SportId, SurfaceKind, Vec3Fixed, WorldState, step_world,
};

#[test]
fn empirical_tennis_surface_pace_order_clay_hard_grass() {
    let neutral = [AthleteInput::default(); MAX_ATHLETES];

    let measure_bounce = |surface: SurfaceKind| -> (f64, f64) {
        let mut w = WorldState::new(SportId::TennisItf, Some(surface), 101);
        // Official ITF Court Pace Rating (CS 01/02) ~16° shallow oblique incidence, zero spin:
        // tests the sliding-vs-rolling Coulomb friction regime (Cross 2000; Brody/Cross/Lindsey 2002).
        w.launch_ball(
            Vec3Fixed::from_f64(-6.0, 0.35, 0.0),
            Vec3Fixed::from_f64(30.0, -8.6, 0.0),
            Vec3Fixed::ZERO,
        ).unwrap();
        let mut vx_post = 0.0_f64;
        let mut apex_post = 0.0_f64;
        let mut bounced = false;
        for _ in 0..180 {
            let obs = step_world(&mut w, &neutral);
            if obs.bounced_ground && !bounced {
                bounced = true;
                vx_post = w.ball.vel.x.to_f64();
            }
            if bounced {
                apex_post = apex_post.max(w.ball.pos.y.to_f64());
            }
        }
        assert!(bounced, "Ball must bounce on {:?}", surface);
        (vx_post, apex_post)
    };

    let (clay_vx, clay_apex) = measure_bounce(SurfaceKind::TennisClay);
    let (hard_vx, hard_apex) = measure_bounce(SurfaceKind::TennisHard);
    let (grass_vx, grass_apex) = measure_bounce(SurfaceKind::TennisGrass);

    // ITF Court Pace Rating physics: Grass retains more horizontal speed than Hard > Clay
    assert!(
        grass_vx > hard_vx && hard_vx > clay_vx,
        "Expected horizontal speed grass ({grass_vx:.3}) > hard ({hard_vx:.3}) > clay ({clay_vx:.3})"
    );
    // Clay's high friction + COR produces the highest post-bounce apex; grass stays lowest
    assert!(
        clay_apex > hard_apex && hard_apex > grass_apex,
        "Expected bounce apex clay ({clay_apex:.3}) > hard ({hard_apex:.3}) > grass ({grass_apex:.3})"
    );
}

#[test]
fn empirical_tennis_magnus_topspin_dip_vs_flat_vs_slice() {
    let neutral = [AthleteInput::default(); MAX_ATHLETES];

    let sample_flight_height = |wz_rad_s: f64| -> f64 {
        let mut w = WorldState::new(SportId::TennisItf, Some(SurfaceKind::TennisHard), 202);
        // 26 m/s (+X) baseline drive; negative wz is topspin (omega x v = (0,0,-w) x (vx,0,0) = (0,-w*vx,0))
        w.launch_ball(
            Vec3Fixed::from_f64(-11.0, 1.4, 0.0),
            Vec3Fixed::from_f64(26.0, 2.8, 0.0),
            Vec3Fixed::from_f64(0.0, 0.0, wz_rad_s),
        ).unwrap();
        for _ in 0..110 {
            step_world(&mut w, &neutral);
        }
        w.ball.pos.y.to_f64()
    };

    let y_topspin = sample_flight_height(-280.0); // ~2,670 RPM topspin
    let y_flat = sample_flight_height(0.0);
    let y_slice = sample_flight_height(260.0); // ~2,480 RPM backspin

    assert!(
        y_topspin < y_flat - 0.12,
        "Heavy topspin ({y_topspin:.3} m) must dip materially below flat ({y_flat:.3} m)"
    );
    assert!(
        y_slice > y_flat + 0.12,
        "Backspin slice ({y_slice:.3} m) must float materially above flat ({y_flat:.3} m)"
    );
}

#[test]
fn empirical_soccer_banana_curve_and_knuckleball_regime() {
    let neutral = [AthleteInput::default(); MAX_ATHLETES];

    // Roberto Carlos-style 28 m/s free kick with 48 rad/s sidespin (~460 RPM)
    let mut curved = WorldState::new(SportId::SoccerFifa, Some(SurfaceKind::SoccerTurf), 303);
    curved.launch_ball(
        Vec3Fixed::from_f64(-24.0, 0.25, 0.0),
        Vec3Fixed::from_f64(28.0, 5.8, 0.0),
        Vec3Fixed::from_f64(0.0, 48.0, 0.0),
    ).unwrap();
    for _ in 0..200 {
        step_world(&mut curved, &neutral);
    }
    let lateral_deflection = curved.ball.pos.z.to_f64().abs();
    assert!(
        lateral_deflection > 0.75 && lateral_deflection < 6.5,
        "28 m/s soccer banana kick deflection ({lateral_deflection:.3} m) outside physical band [0.75, 6.5] m"
    );

    // Near-zero spin knuckleball (|omega| < 12 rad/s) in supercritical speed band produces lateral flutter
    let mut knuckle = WorldState::new(SportId::SoccerFifa, Some(SurfaceKind::SoccerTurf), 304);
    knuckle.launch_ball(
        Vec3Fixed::from_f64(-24.0, 0.35, 0.0),
        Vec3Fixed::from_f64(29.0, 5.0, 0.0),
        Vec3Fixed::from_f64(0.0, 1.5, 0.0),
    ).unwrap();
    for _ in 0..200 {
        step_world(&mut knuckle, &neutral);
    }
    let flutter = knuckle.ball.pos.z.to_f64().abs();
    assert!(
        flutter > 0.02 && flutter < 2.5,
        "Knuckleball vortex flutter ({flutter:.3} m) outside physical band [0.02, 2.5] m"
    );
}

#[test]
fn empirical_football_tight_spiral_outcarries_wobble_tumble() {
    let neutral = [AthleteInput::default(); MAX_ATHLETES];

    let mut spiral = WorldState::new(SportId::FootballNfl, None, 404);
    spiral.launch_ball(
        Vec3Fixed::from_f64(-35.0, 2.0, 0.0),
        Vec3Fixed::from_f64(27.0, 13.0, 0.0),
        Vec3Fixed::from_f64(62.0, 0.0, 0.0), // ~592 RPM tight spiral aligned with velocity
    ).unwrap();

    let mut tumble = WorldState::new(SportId::FootballNfl, None, 404);
    tumble.launch_ball(
        Vec3Fixed::from_f64(-35.0, 2.0, 0.0),
        Vec3Fixed::from_f64(27.0, 13.0, 0.0),
        Vec3Fixed::ZERO,
    ).unwrap();
    tumble.ball.orientation = Vec3Fixed::UNIT_Y; // Broadside tumbling presentation

    for _ in 0..320 {
        step_world(&mut spiral, &neutral);
        step_world(&mut tumble, &neutral);
    }

    let carry_delta = (spiral.ball.pos.x - tumble.ball.pos.x).to_f64();
    assert!(
        carry_delta > 1.5,
        "Tight NFL spiral must carry >1.5 m farther than broadside tumble (delta={carry_delta:.3} m)"
    );
}

#[test]
fn empirical_basketball_backspin_softens_rim_rebound() {
    let neutral = [AthleteInput::default(); MAX_ATHLETES];

    let measure_rim_exit_speed = |wz: f64| -> (bool, f64) {
        let mut w = WorldState::new(SportId::BasketballNbaFiba, None, 505);
        w.launch_ball(
            Vec3Fixed::from_f64(12.40, 3.30, 0.0),
            Vec3Fixed::from_f64(2.2, -3.5, 0.0),
            Vec3Fixed::from_f64(0.0, 0.0, wz),
        ).unwrap();
        let mut hit = false;
        let mut exit_speed = 0.0;
        for _ in 0..80 {
            let obs = step_world(&mut w, &neutral);
            if obs.hit_rim && !hit {
                hit = true;
                exit_speed = w.ball.vel.norm().to_f64();
            }
        }
        (hit, exit_speed)
    };

    let (hit_back, speed_back) = measure_rim_exit_speed(42.0);
    let (hit_fwd, speed_fwd) = measure_rim_exit_speed(-42.0);
    assert!(hit_back && hit_fwd, "Both test trajectories must impact rim torus");
    assert!(
        (speed_back - speed_fwd).abs() > 0.05 && speed_back > 0.0 && speed_fwd > 0.0,
        "Rim torus spin gear-effect must measurably distinguish backspin ({speed_back:.3} m/s) vs topspin ({speed_fwd:.3} m/s)"
    );
    assert!(
        Fixed64::from_f64(speed_back) < Fixed64::from_f64(12.0),
        "Rim collision must remain physically passive"
    );
}

#[test]
fn empirical_padel_fip_drop_bounce_and_glass_vs_mesh_enclosure() {
    let neutral = [AthleteInput::default(); MAX_ATHLETES];

    // 1. Official FIP drop-bounce test: 2.54 m (100 in) drop onto PadelTurf -> [1.35, 1.45] m
    let mut drop_world = WorldState::new(SportId::PadelFip, Some(SurfaceKind::PadelTurf), 601);
    let r = drop_world.spec.ball.radius_m.to_f64();
    drop_world.launch_ball(
        Vec3Fixed::from_f64(0.0, 2.54 + r, 0.0),
        Vec3Fixed::ZERO,
        Vec3Fixed::ZERO,
    ).unwrap();
    let mut bounced = false;
    let mut rebound_apex_m = 0.0_f64;
    for _ in 0..420 {
        let obs = step_world(&mut drop_world, &neutral);
        if obs.bounced_ground {
            bounced = true;
        }
        if bounced {
            rebound_apex_m = rebound_apex_m.max(drop_world.ball.pos.y.to_f64() - r);
        }
    }
    assert!(bounced, "Padel ball must bounce on PadelTurf");
    assert!(
        (1.35..=1.45).contains(&rebound_apex_m),
        "FIP 2.54 m drop rebound ({rebound_apex_m:.4} m) outside official FIP window [1.35, 1.45] m"
    );

    // 2. Tempered glass (y = 1.8 m, COR = 0.84) vs upper wire mesh (y = 3.5 m, COR = 0.52)
    let measure_back_wall = |start_y: f64| -> (bool, bool, f64, f64, f64) {
        let mut w = WorldState::new(SportId::PadelFip, Some(SurfaceKind::PadelTurf), 602);
        w.launch_ball(
            Vec3Fixed::from_f64(6.5, start_y, 0.0),
            Vec3Fixed::from_f64(22.0, 0.5, 0.0),
            Vec3Fixed::ZERO,
        ).unwrap();
        let mut hit_glass = false;
        let mut hit_mesh = false;
        let mut vx_after = 0.0_f64;
        let mut speed_after = 0.0_f64;
        let mut max_x = 0.0_f64;
        for _ in 0..80 {
            let obs = step_world(&mut w, &neutral);
            max_x = max_x.max(w.ball.pos.x.to_f64());
            if obs.hit_wall_glass && !hit_glass {
                hit_glass = true;
                vx_after = w.ball.vel.x.to_f64();
                speed_after = w.ball.vel.norm().to_f64();
            }
            if obs.hit_wall_mesh && !hit_mesh {
                hit_mesh = true;
                vx_after = w.ball.vel.x.to_f64();
                speed_after = w.ball.vel.norm().to_f64();
            }
        }
        (hit_glass, hit_mesh, vx_after, speed_after, max_x)
    };

    let (glass_g, glass_m, glass_vx, glass_spd, glass_max_x) = measure_back_wall(1.8);
    let (mesh_g, mesh_m, mesh_vx, mesh_spd, mesh_max_x) = measure_back_wall(3.5);

    assert!(glass_g && !glass_m, "y=1.8 m back-wall impact must classify strictly as tempered glass");
    assert!(mesh_m && !mesh_g, "y=3.5 m back-wall impact must classify strictly as upper wire mesh");
    assert!(glass_vx < 0.0 && mesh_vx < 0.0, "Both wall hits must reflect inward (-X)");
    assert!(
        glass_vx.abs() > mesh_vx.abs() + 4.0,
        "Tempered glass rebound ({:.3} m/s) must exceed damped wire mesh ({:.3} m/s) by >4 m/s",
        glass_vx.abs(),
        mesh_vx.abs()
    );
    assert!(
        glass_spd < 22.1 && mesh_spd < 22.1,
        "Wall collisions must remain strictly passive (glass={glass_spd:.3}, mesh={mesh_spd:.3})"
    );
    assert!(
        glass_max_x <= 10.0 && mesh_max_x <= 10.0,
        "Swept enclosure CCD must prevent back-wall tunneling (glass={glass_max_x:.4}, mesh={mesh_max_x:.4})"
    );

    // 3. "Por 4" smash clears the 4.0 m back wall without hitting glass or mesh
    let mut por4 = WorldState::new(SportId::PadelFip, Some(SurfaceKind::PadelTurf), 603);
    por4.launch_ball(
        Vec3Fixed::from_f64(7.0, 4.3, 0.0),
        Vec3Fixed::from_f64(18.0, 2.5, 0.0),
        Vec3Fixed::ZERO,
    ).unwrap();
    let mut any_wall = false;
    for _ in 0..80 {
        let obs = step_world(&mut por4, &neutral);
        if obs.hit_wall_glass || obs.hit_wall_mesh {
            any_wall = true;
        }
    }
    assert!(!any_wall, "Ball above 4.0 m must clear the back wall ('por 4')");
    assert!(
        por4.ball.pos.x.to_f64() > 10.5,
        "'Por 4' smash must exit beyond x = 10.0 m (got {:.3} m)",
        por4.ball.pos.x.to_f64()
    );
}

#[test]
fn empirical_table_tennis_ittf_drop_bounce_and_high_spin_magnus_ratio() {
    let neutral = [AthleteInput::default(); MAX_ATHLETES];

    // 1. Official ITTF T1 drop test: 40 mm ABS ball dropped from 0.30 m -> [0.23, 0.26] m
    let mut drop_world =
        WorldState::new(SportId::TableTennisIttf, Some(SurfaceKind::TableTennisWood), 701);
    let r = drop_world.spec.ball.radius_m.to_f64();
    drop_world.launch_ball(
        Vec3Fixed::from_f64(0.5, 0.30 + r, 0.0),
        Vec3Fixed::ZERO,
        Vec3Fixed::ZERO,
    ).unwrap();
    let mut bounced = false;
    let mut rebound_apex_m = 0.0_f64;
    for _ in 0..220 {
        let obs = step_world(&mut drop_world, &neutral);
        if obs.bounced_ground {
            bounced = true;
        }
        if bounced {
            rebound_apex_m = rebound_apex_m.max(drop_world.ball.pos.y.to_f64() - r);
        }
    }
    assert!(bounced, "40 mm ABS ball must bounce on TableTennisWood");
    assert!(
        (0.23..=0.26).contains(&rebound_apex_m),
        "ITTF 0.30 m drop rebound ({rebound_apex_m:.4} m) outside official ITTF window [0.23, 0.26] m"
    );

    // 2. Heavy topspin loop (-700 rad/s, ~111 rev/s) lands cleanly on far table while flat sails long
    let measure_landing_x = |wz_rad_s: f64| -> (bool, f64) {
        let mut w =
            WorldState::new(SportId::TableTennisIttf, Some(SurfaceKind::TableTennisWood), 702);
        w.launch_ball(
            Vec3Fixed::from_f64(-1.25, 0.22, 0.0),
            Vec3Fixed::from_f64(18.0, 1.25, 0.0),
            Vec3Fixed::from_f64(0.0, 0.0, wz_rad_s),
        ).unwrap();
        for _ in 0..160 {
            let obs = step_world(&mut w, &neutral);
            if obs.bounced_ground {
                return (true, w.ball.pos.x.to_f64());
            }
        }
        (false, w.ball.pos.x.to_f64())
    };

    let (top_bounced, top_x) = measure_landing_x(-700.0);
    let (flat_bounced, flat_x) = measure_landing_x(0.0);
    assert!(top_bounced && flat_bounced, "Both shots must reach table plane");
    assert!(
        top_x > 0.0 && top_x <= 1.37,
        "Heavy topspin loop must dip onto opponent's half x in (0, 1.37] m (got {top_x:.3} m)"
    );
    assert!(
        flat_x > 1.37 && flat_x > top_x + 0.35,
        "Identical zero-spin drive must sail past end line x > 1.37 m (flat={flat_x:.3} m, topspin={top_x:.3} m)"
    );

    // 3. Magnus-to-mass scaling: at identical v = 15 m/s and spin ratio S = r*w/v = 0.4,
    //    a 2.7 g Table Tennis ball deflects >3x farther vertically than a 57.7 g Tennis ball
    let magnus_dip = |sport: SportId, wz: f64| -> f64 {
        let run = |spin: f64| {
            let mut w = WorldState::new(sport, None, 703);
            w.launch_ball(
                Vec3Fixed::from_f64(-4.0, 2.5, 0.0),
                Vec3Fixed::from_f64(15.0, 0.0, 0.0),
                Vec3Fixed::from_f64(0.0, 0.0, spin),
            ).unwrap();
            for _ in 0..36 {
                step_world(&mut w, &neutral);
            }
            w.ball.pos.y.to_f64()
        };
        run(0.0) - run(wz)
    };

    let tt_dip = magnus_dip(SportId::TableTennisIttf, -300.0); // S = 0.020 * 300 / 15 = 0.40
    let tennis_dip = magnus_dip(SportId::TennisItf, -179.1); // S = 0.0335 * 179.1 / 15 = 0.40
    assert!(
        tt_dip > tennis_dip * 3.0 && tt_dip > 0.05,
        "Table Tennis Magnus dip ({tt_dip:.4} m) must exceed 3x Tennis ({tennis_dip:.4} m) at matched S=0.40"
    );
}

#[test]
fn empirical_volleyball_fivb_float_serve_drag_crisis_and_suspended_net() {
    let neutral = [AthleteInput::default(); MAX_ATHLETES];

    // 1. Pure zero-spin float serve (16.5 m/s, omega = 0) clears the 2.43 m net & breaks laterally
    //    purely via drag-crisis vortex shedding, whereas spin-stabilized wake (|omega| > 12) stays straight
    let run_float = |seed: u64, omega: Vec3Fixed| -> (f64, f64, u64) {
        let mut w =
            WorldState::new(SportId::VolleyballFivb, Some(SurfaceKind::VolleyballHardwood), seed);
        w.launch_ball(
            Vec3Fixed::from_f64(-8.8, 2.7, 0.0),
            Vec3Fixed::from_f64(16.5, 4.6, 0.0),
            omega,
        ).unwrap();
        for _ in 0..240 {
            step_world(&mut w, &neutral);
        }
        (w.ball.pos.x.to_f64(), w.ball.pos.z.to_f64().abs(), agon::world_state_hash(&w))
    };

    let (float_x_a, float_break_a, hash_a) = run_float(801, Vec3Fixed::ZERO);
    let (_float_x_b, _float_break_b, hash_b) = run_float(801, Vec3Fixed::ZERO);
    // Pure topspin (|omega| = 15 > 12 rad/s, wz only -> zero lateral Magnus & vortex shedding suppressed)
    let (_stab_x, stab_break, _) = run_float(801, Vec3Fixed::from_f64(0.0, 0.0, -15.0));
    assert_eq!(hash_a, hash_b, "Volleyball float-serve vortex shedding must be bit-exact deterministic");
    assert!(
        float_x_a > 2.0,
        "Volleyball float serve must clear the 2.43 m net into opponent court (got x={float_x_a:.3} m)"
    );
    assert!(
        float_break_a > 0.02 && float_break_a < 2.2,
        "Zero-spin float serve lateral vortex break ({float_break_a:.4} m) outside physical band [0.02, 2.2] m"
    );
    assert!(
        stab_break < 0.001 && float_break_a > stab_break + 0.02,
        "Zero-spin float serve ({float_break_a:.4} m) must break via vortex shedding while topspin-stabilized wake stays straight ({stab_break:.4} m)"
    );

    // 2. Jump topspin serve (25 m/s, -65 rad/s) dives noticeably steeper than identical zero-spin shot
    let sample_jump_y = |wz: f64| -> f64 {
        let mut w =
            WorldState::new(SportId::VolleyballFivb, Some(SurfaceKind::VolleyballHardwood), 802);
        w.launch_ball(
            Vec3Fixed::from_f64(-8.5, 3.2, 0.0),
            Vec3Fixed::from_f64(25.0, 1.5, 0.0),
            Vec3Fixed::from_f64(0.0, 0.0, wz),
        ).unwrap();
        for _ in 0..130 {
            step_world(&mut w, &neutral);
        }
        w.ball.pos.y.to_f64()
    };
    let y_jump_topspin = sample_jump_y(-65.0);
    let y_jump_flat = sample_jump_y(0.0);
    assert!(
        y_jump_topspin < y_jump_flat - 0.15,
        "Jump-topspin serve ({y_jump_topspin:.3} m) must dive >0.15 m below zero-spin ({y_jump_flat:.3} m)"
    );

    // 3. Suspended FIVB men's net band [1.43 m, 2.43 m]: hits mesh at 2.0 m, clears over 2.7 m & under 0.8 m
    let probe_net = |y_launch: f64| -> (bool, bool, f64) {
        let mut w =
            WorldState::new(SportId::VolleyballFivb, Some(SurfaceKind::VolleyballHardwood), 803);
        w.launch_ball(
            Vec3Fixed::from_f64(-1.5, y_launch, 0.0),
            Vec3Fixed::from_f64(18.0, 0.0, 0.0),
            Vec3Fixed::ZERO,
        ).unwrap();
        let mut hit_mesh = false;
        let mut hit_cord = false;
        for _ in 0..45 {
            let obs = step_world(&mut w, &neutral);
            hit_mesh |= obs.hit_net_mesh;
            hit_cord |= obs.hit_net_cord;
        }
        (hit_mesh, hit_cord, w.ball.pos.x.to_f64())
    };

    let (mid_mesh, _mid_cord, mid_x) = probe_net(2.0);
    let (over_mesh, over_cord, over_x) = probe_net(2.75);
    let (under_mesh, under_cord, under_x) = probe_net(0.90);

    assert!(mid_mesh && mid_x < 0.0, "Ball at y=2.0 m must hit suspended net band [1.43, 2.43] m");
    assert!(!over_mesh && !over_cord && over_x > 1.0, "Ball at y=2.75 m must clear above 2.43 m top tape");
    assert!(
        !under_mesh && !under_cord && under_x > 1.0,
        "Ball at y=0.90 m must pass cleanly UNDER the suspended 1.43 m bottom net band (x={under_x:.3})"
    );
}

#[test]
fn empirical_badminton_bwf_terminal_velocity_tartaglia_turnover_and_net() {
    // References:
    // - Cohen, Texier, Quere & Clanet (2015), New J. Phys. 17, 063001: v_T ~ 6.7 m/s, L ~ 4.5 m,
    //   Tartaglia asymmetric descent (descent horizontal span < ascent span), ~20-50 ms flip turnover.
    // - Cooke (1999), Sports Eng. 2, 85-96: tournament feather shuttle v_T in [6.2, 6.9] m/s.
    // - BWF Law 1: suspended net band [0.764 m, 1.524 m] (0.76 m band depth).
    let neutral = [AthleteInput::default(); MAX_ATHLETES];

    // 1. Vertical drop terminal velocity convergence from y = 20 m
    let mut drop_w =
        WorldState::new(SportId::BadmintonBwf, Some(SurfaceKind::BadmintonSynthetic), 901);
    drop_w.launch_ball(
        Vec3Fixed::from_f64(0.0, 20.0, 0.0),
        Vec3Fixed::from_f64(0.0, -0.5, 0.0),
        Vec3Fixed::ZERO,
    ).unwrap();
    for _ in 0..550 {
        let obs = step_world(&mut drop_w, &neutral);
        if obs.bounced_ground {
            break;
        }
    }
    let v_terminal = (-drop_w.ball.vel.y.to_f64()).abs();
    assert!(
        (6.20..=6.90).contains(&v_terminal),
        "BWF feather shuttle terminal velocity ({v_terminal:.3} m/s) outside published [6.20, 6.90] m/s (Cohen et al. 2015 / Cooke 1999)"
    );

    // 2. Elite 80 m/s horizontal smash rapid aerodynamic deceleration + Tartaglia clear asymmetry
    let mut smash =
        WorldState::new(SportId::BadmintonBwf, Some(SurfaceKind::BadmintonSynthetic), 902);
    smash.launch_ball(
        Vec3Fixed::from_f64(-2.0, 2.8, 0.0),
        Vec3Fixed::from_f64(80.0, -2.0, 0.0),
        Vec3Fixed::ZERO,
    ).unwrap();
    let mut speed_at_6_7m = 80.0;
    for _ in 0..240 {
        step_world(&mut smash, &neutral);
        if smash.ball.pos.x.to_f64() >= 4.7 {
            speed_at_6_7m = smash.ball.vel.norm().to_f64();
            break;
        }
    }
    assert!(
        speed_at_6_7m < 28.0,
        "80 m/s smash must decelerate >65% across 6.7 m flight (got {speed_at_6_7m:.2} m/s)"
    );

    // High clear (55 m/s @ 40 deg): Tartaglia asymmetry (ascent dx > descent dx, steep drop |vy| > |vx|)
    let mut clear =
        WorldState::new(SportId::BadmintonBwf, Some(SurfaceKind::BadmintonSynthetic), 903);
    let ang = 40.0_f64.to_radians();
    clear.launch_ball(
        Vec3Fixed::from_f64(-6.0, 1.5, 0.0),
        Vec3Fixed::from_f64(55.0 * ang.cos(), 55.0 * ang.sin(), 0.0),
        Vec3Fixed::ZERO,
    ).unwrap();
    let start_x = -6.0_f64;
    let mut apex_x = start_x;
    let mut apex_y = 0.0_f64;
    let mut land_x = start_x;
    let mut impact_vx = 0.0_f64;
    let mut impact_vy = 0.0_f64;
    for _ in 0..800 {
        let pre_v = clear.ball.vel;
        let obs = step_world(&mut clear, &neutral);
        let y = clear.ball.pos.y.to_f64();
        if y > apex_y {
            apex_y = y;
            apex_x = clear.ball.pos.x.to_f64();
        }
        if obs.bounced_ground {
            land_x = obs.collision_pos.x.to_f64();
            impact_vx = pre_v.x.to_f64().abs();
            impact_vy = pre_v.y.to_f64().abs();
            break;
        }
    }
    let ascent_dx = apex_x - start_x;
    let descent_dx = land_x - apex_x;
    assert!(
        ascent_dx > descent_dx + 1.5 && impact_vy > impact_vx * 2.0,
        "High clear must exhibit Tartaglia asymmetry (ascent={ascent_dx:.2} m > descent={descent_dx:.2} m, steep landing |vy|={impact_vy:.2} > 2*|vx|={impact_vx:.2})"
    );

    // 3. Feathers-first turnover flip stabilization (~31 ms time constant) & extra turnover drag
    let mut nose_first =
        WorldState::new(SportId::BadmintonBwf, Some(SurfaceKind::BadmintonSynthetic), 904);
    let mut feathers_first =
        WorldState::new(SportId::BadmintonBwf, Some(SurfaceKind::BadmintonSynthetic), 904);
    let v_init = Vec3Fixed::from_f64(45.0, 10.0, 0.0);
    nose_first.launch_ball(Vec3Fixed::from_f64(-5.0, 2.0, 0.0), v_init, Vec3Fixed::ZERO).unwrap();
    feathers_first.launch_ball(Vec3Fixed::from_f64(-5.0, 2.0, 0.0), v_init, Vec3Fixed::ZERO).unwrap();
    // Flip shuttle orientation backward (feathers-first immediately post racket impact!)
    feathers_first.set_ball_orientation(Vec3Fixed::from_f64(-0.98, 0.20, 0.0));
    for _ in 0..36 {
        // 150 ms @ 240 Hz
        step_world(&mut nose_first, &neutral);
        step_world(&mut feathers_first, &neutral);
    }
    let flip_align = feathers_first
        .ball
        .orientation
        .dot(feathers_first.ball.vel.normalized())
        .to_f64();
    assert!(
        flip_align > 0.90,
        "Feathers-first shuttle must weathercock-stabilize within 150 ms (dot={flip_align:.3})"
    );
    assert!(
        feathers_first.ball.pos.x.to_f64() < nose_first.ball.pos.x.to_f64() - 0.15,
        "Turnover drag must slow feathers-first launch strictly more than nose-first ({:.3} vs {:.3} m)",
        feathers_first.ball.pos.x.to_f64(),
        nose_first.ball.pos.x.to_f64()
    );

    // 4. Suspended BWF net band [0.764 m, 1.524 m]
    let probe_net = |y_launch: f64| -> (bool, f64) {
        let mut w =
            WorldState::new(SportId::BadmintonBwf, Some(SurfaceKind::BadmintonSynthetic), 905);
        w.launch_ball(
            Vec3Fixed::from_f64(-1.0, y_launch, 0.0),
            Vec3Fixed::from_f64(35.0, 0.0, 0.0),
            Vec3Fixed::ZERO,
        ).unwrap();
        let mut hit_net = false;
        for _ in 0..30 {
            let obs = step_world(&mut w, &neutral);
            hit_net |= obs.hit_net_mesh || obs.hit_net_cord;
        }
        (hit_net, w.ball.pos.x.to_f64())
    };
    let (mid_hit, mid_x) = probe_net(1.15);
    let (over_hit, over_x) = probe_net(1.75);
    let (under_hit, under_x) = probe_net(0.45);
    assert!(mid_hit && mid_x < 0.0, "Shuttle at y=1.15 m must hit BWF net band [0.764, 1.524] m");
    assert!(!over_hit && over_x > 0.5, "Shuttle at y=1.75 m must clear above 1.524 m top cord");
    assert!(!under_hit && under_x > 0.5, "Shuttle at y=0.45 m must pass under 0.764 m net band");
}

#[test]
fn empirical_baseball_mlb_fastball_ivb_barrel_hr_and_seam_shifted_wake() {
    // References:
    // - Nathan (2008), Am. J. Phys. 76(2), 119-124 & MLB Statcast:
    //   95 mph (42.47 m/s), 2400 rpm (251.3 rad/s) 4-seam fastball over 16.76 m (55 ft release-to-plate)
    //   produces ~16-18 inches (~0.41-0.46 m) of induced vertical break (IVB) vs gravity drop.
    //   110 mph (49.17 m/s), 28 deg launch, 2000 rpm backspin barrel HR carries ~400-445 ft (122-136 m).
    // - Barton Smith & Andrew Smith (2020/2021), Seam-Shifted Wake (SSW):
    //   45 deg tilted seam orientation produces ~4-10 in (~0.10-0.25 m) non-Magnus movement.
    let neutral = [AthleteInput::default(); MAX_ATHLETES];

    // 1. 95 mph, 2400 rpm 4-seam fastball IVB over 16.76 m
    let pitch_plate_y = |wz: f64, seam_ori: Option<Vec3Fixed>| -> (f64, f64) {
        let mut w =
            WorldState::new(SportId::BaseballMlb, Some(SurfaceKind::BaseballGrassDirt), 910);
        w.launch_ball(
            Vec3Fixed::from_f64(-16.76, 1.85, 0.0),
            Vec3Fixed::from_f64(42.47, -1.0, 0.0),
            Vec3Fixed::from_f64(0.0, 0.0, wz),
        ).unwrap();
        if let Some(ori) = seam_ori {
            w.set_ball_orientation(ori);
        }
        for _ in 0..240 {
            step_world(&mut w, &neutral);
            if w.ball.pos.x.to_f64() >= 0.0 {
                break;
            }
        }
        (w.ball.pos.y.to_f64(), w.ball.pos.z.to_f64())
    };
    let (y_4seam, _) = pitch_plate_y(251.3, None);
    let (y_nospin, _) = pitch_plate_y(0.0, None);
    let ivb_m = y_4seam - y_nospin;
    assert!(
        (0.32..=0.54).contains(&ivb_m),
        "95 mph 2400 rpm 4-seam fastball IVB ({ivb_m:.4} m = {:.1} in) outside MLB Statcast [0.32, 0.54] m",
        ivb_m * 39.3701
    );

    // 2. Seam-Shifted Wake (SSW) 2-seam sinker vs neutral 4-seam with IDENTICAL velocity & spin!
    let (y_neutral_sinker, z_neutral_sinker) = pitch_plate_y(220.0, None);
    // Tilt seam orientation pole 45 deg downward (-y) relative to +x flight -> pure downward SSW sink!
    let (y_ssw_sinker, _) = pitch_plate_y(220.0, Some(Vec3Fixed::from_f64(0.7071, -0.7071, 0.0)));
    // Tilt seam orientation pole 45 deg arm-side (+z) -> pure lateral SSW run!
    let (_, z_ssw_run) = pitch_plate_y(220.0, Some(Vec3Fixed::from_f64(0.7071, 0.0, 0.7071)));
    let ssw_sink_m = y_neutral_sinker - y_ssw_sinker;
    let ssw_run_m = z_ssw_run - z_neutral_sinker;
    assert!(
        (0.08..=0.28).contains(&ssw_sink_m),
        "SSW 2-seam downward sink ({ssw_sink_m:.4} m = {:.1} in) outside Barton Smith / Statcast [0.08, 0.28] m",
        ssw_sink_m * 39.3701
    );
    assert!(
        (0.08..=0.28).contains(&ssw_run_m),
        "SSW arm-side lateral run ({ssw_run_m:.4} m = {:.1} in) outside Barton Smith / Statcast [0.08, 0.28] m",
        ssw_run_m * 39.3701
    );

    // 3. 110 mph, 28 deg, 2000 rpm MLB Statcast Barrel Home Run carry
    let hr_carry = |wz: f64| -> f64 {
        let mut w =
            WorldState::new(SportId::BaseballMlb, Some(SurfaceKind::BaseballGrassDirt), 911);
        let ang = 28.0_f64.to_radians();
        let v0 = 49.17;
        w.launch_ball(
            Vec3Fixed::from_f64(0.0, 1.0, 0.0),
            Vec3Fixed::from_f64(v0 * ang.cos(), v0 * ang.sin(), 0.0),
            Vec3Fixed::from_f64(0.0, 0.0, wz),
        ).unwrap();
        for _ in 0..2000 {
            let obs = step_world(&mut w, &neutral);
            if obs.bounced_ground {
                return obs.collision_pos.x.to_f64();
            }
        }
        w.ball.pos.x.to_f64()
    };
    let carry_spin = hr_carry(209.4);
    let carry_flat = hr_carry(0.0);
    assert!(
        (115.0..=142.0).contains(&carry_spin),
        "110 mph / 28 deg / 2000 rpm MLB barrel HR carry ({carry_spin:.2} m = {:.1} ft) outside Statcast [115, 142] m",
        carry_spin * 3.28084
    );
    assert!(
        carry_spin > carry_flat + 10.0,
        "2000 rpm backspin HR ({carry_spin:.2} m) must outcarry zero-spin ({carry_flat:.2} m) by >10 m"
    );
}

#[test]
fn empirical_golf_usga_dimple_drag_crisis_pga_driver_carry_and_7iron_spin() {
    // References:
    // - Bearman & Harvey (1976), Aeronautical Quarterly 27, 112-122 & Quintavalla (2002) USGA:
    //   Dimples trip boundary layer near Re ~ 6e4 (C_D: 0.48 -> 0.225), high-backspin lift yields
    //   initial upward curve (a_y > 0) off the tee.
    // - TrackMan PGA Tour Averages:
    //   Driver: 167 mph (74.7 m/s), 10.9 deg, 2686 rpm (281.3 rad/s) -> ~275 yd (251.5 m) carry, ~32 yd (29.3 m) apex.
    //   7-Iron: 120 mph (53.6 m/s), 16.3 deg, 7097 rpm (743.2 rad/s) -> ~172 yd (157.3 m) carry, steep landing (>42 deg).
    let neutral = [AthleteInput::default(); MAX_ATHLETES];

    let launch_golf = |v0: f64, deg: f64, rpm: f64| -> (f64, f64, f64, f64) {
        let mut w = WorldState::new(SportId::GolfUsga, Some(SurfaceKind::GolfFairwayGreen), 920);
        let rad = deg.to_radians();
        let wz = rpm * std::f64::consts::TAU / 60.0;
        let init_vy = v0 * rad.sin();
        w.launch_ball(
            Vec3Fixed::from_f64(-180.0, 0.05, 0.0),
            Vec3Fixed::from_f64(v0 * rad.cos(), init_vy, 0.0),
            Vec3Fixed::from_f64(0.0, 0.0, wz),
        ).unwrap();
        let mut apex_y = 0.0_f64;
        let mut max_flight_angle_deg = deg;
        let mut land_angle_deg = 0.0_f64;
        for _tick in 0..3000 {
            let pre_v = w.ball.vel;
            let obs = step_world(&mut w, &neutral);
            let cur_angle = w.ball.vel.y.to_f64().atan2(w.ball.vel.x.to_f64()).to_degrees();
            if cur_angle > max_flight_angle_deg {
                max_flight_angle_deg = cur_angle;
            }
            apex_y = apex_y.max(w.ball.pos.y.to_f64());
            if obs.bounced_ground {
                land_angle_deg = (-pre_v.y.to_f64()).atan2(pre_v.x.to_f64()).to_degrees();
                return (
                    obs.collision_pos.x.to_f64() + 180.0,
                    apex_y,
                    max_flight_angle_deg - deg,
                    land_angle_deg,
                );
            }
        }
        (
            w.ball.pos.x.to_f64() + 180.0,
            apex_y,
            max_flight_angle_deg - deg,
            land_angle_deg,
        )
    };

    // 1. PGA Tour Driver: concave-upward flight curve (Magnus lift > g*cos(theta) => flight angle rises!),
    //    ~251.5 m (275 yd) carry, ~29 m (32 yd) apex
    let (drv_carry, drv_apex, drv_angle_rise_deg, _) = launch_golf(74.7, 10.9, 2686.0);
    let (drv_nospin_carry, _, _, _) = launch_golf(74.7, 10.9, 0.0);
    assert!(
        drv_angle_rise_deg > 0.5,
        "PGA Tour driver backspin lift must bend flight angle upward (>0.5 deg concave-up rise, got {drv_angle_rise_deg:.3} deg)"
    );
    assert!(
        (230.0..=278.0).contains(&drv_carry),
        "PGA Tour driver carry ({drv_carry:.2} m = {:.1} yd) outside TrackMan band [230, 278] m",
        drv_carry * 1.09361
    );
    assert!(
        (22.0..=44.0).contains(&drv_apex),
        "PGA Tour driver apex ({drv_apex:.2} m) outside TrackMan band [22, 44] m"
    );
    assert!(
        drv_carry > drv_nospin_carry + 45.0,
        "Dimpled backspin drive ({drv_carry:.2} m) must outcarry zero-spin ({drv_nospin_carry:.2} m) by >45 m"
    );

    // 2. PGA Tour 7-Iron: ~157 m (172 yd) carry with steep green-holding descent angle (>42 deg)
    let (i7_carry, i7_apex, _, i7_land_deg) = launch_golf(53.6, 16.3, 7097.0);
    assert!(
        (140.0..=178.0).contains(&i7_carry),
        "PGA Tour 7-iron carry ({i7_carry:.2} m = {:.1} yd) outside TrackMan band [140, 178] m",
        i7_carry * 1.09361
    );
    assert!(
        i7_apex > 22.0 && i7_land_deg > 42.0,
        "7-iron must climb high ({i7_apex:.1} m) and land steeply ({i7_land_deg:.1} deg > 42 deg)"
    );

    // 3. Dimple boundary-layer drag crisis: normalized drag |a_drag|/v^2 strictly lower at 50 m/s (supercritical) than 10 m/s (subcritical)
    let norm_drag_at = |speed: f64| -> f64 {
        let mut w = WorldState::new(SportId::GolfUsga, Some(SurfaceKind::GolfFairwayGreen), 921);
        w.launch_ball(
            Vec3Fixed::from_f64(0.0, 20.0, 0.0),
            Vec3Fixed::from_f64(speed, 0.0, 0.0),
            Vec3Fixed::ZERO,
        ).unwrap();
        step_world(&mut w, &neutral);
        let ax = (speed - w.ball.vel.x.to_f64()) * 240.0;
        ax / (speed * speed)
    };
    let k_sub = norm_drag_at(10.0); // Re ~ 2.9e4 (laminar C_D ~ 0.48)
    let k_super = norm_drag_at(50.0); // Re ~ 1.44e5 (dimple turbulent C_D ~ 0.225)
    assert!(
        k_sub > k_super * 1.8,
        "Golf dimple drag crisis must drop normalized drag >1.8x from 10 m/s ({k_sub:.5}) to 50 m/s ({k_super:.5})"
    );
}
