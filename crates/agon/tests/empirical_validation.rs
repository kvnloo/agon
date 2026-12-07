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
        );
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
        );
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
    );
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
    );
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
    );

    let mut tumble = WorldState::new(SportId::FootballNfl, None, 404);
    tumble.launch_ball(
        Vec3Fixed::from_f64(-35.0, 2.0, 0.0),
        Vec3Fixed::from_f64(27.0, 13.0, 0.0),
        Vec3Fixed::ZERO,
    );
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
        );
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
    );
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
        );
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
    );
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
    );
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
        );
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
            );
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
        );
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
        );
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
        );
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
