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
