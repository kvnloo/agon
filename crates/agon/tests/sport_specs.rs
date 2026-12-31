use agon::{
    AthleteInput, BallSpec, MAX_ATHLETES, PickleballBall, SportId, SurfaceKind, SurfaceSpec,
    Vec3Fixed, WorldState, step_world, world_state_hash,
};

const CASES: [(SportId, SurfaceKind, Option<PickleballBall>); 5] = [
    (SportId::TennisItf, SurfaceKind::TennisHard, None),
    (SportId::PadelFip, SurfaceKind::PadelTurf, None),
    (
        SportId::PickleballUsapa2026,
        SurfaceKind::PickleballOutdoor,
        Some(PickleballBall::Outdoor),
    ),
    (
        SportId::PickleballUsapa2026,
        SurfaceKind::PickleballIndoor,
        Some(PickleballBall::Indoor),
    ),
    (
        SportId::BasketballNbaFiba,
        SurfaceKind::BasketballHardwood,
        None,
    ),
];

fn drop_height(sport: SportId, surface: SurfaceKind, variant: Option<PickleballBall>) -> f64 {
    let protocol = sport
        .official_drop_test()
        .expect("missing official drop protocol");
    let mut world = WorldState::with_sim_hz(sport, Some(surface), 1, 1000);
    if let Some(variant) = variant {
        world.spec.ball = BallSpec::pickleball(variant);
    }
    let radius = world.spec.ball.radius_m.to_f64();
    let inputs = [AthleteInput::default(); MAX_ATHLETES];
    let release_offset = if protocol.release_to_top {
        -radius
    } else {
        radius
    };
    let rebound_offset = if protocol.rebound_to_top {
        radius
    } else {
        -radius
    };
    world.launch_ball(
        Vec3Fixed::from_f64(-0.8, protocol.release_height_m + release_offset, 0.0),
        Vec3Fixed::ZERO,
        Vec3Fixed::ZERO,
    ).unwrap();
    let mut rebounding = false;
    let mut apex = 0.0_f64;
    for _ in 0..4_000 {
        let observation = step_world(&mut world, &inputs);
        if observation.bounced_ground {
            assert!(
                !rebounding,
                "ball touched twice before measuring its first apex"
            );
            rebounding = true;
        }
        if rebounding {
            apex = apex.max(world.ball.pos.y.to_f64() + rebound_offset);
            if world.ball.vel.y.raw() < 0 {
                return apex;
            }
        }
    }
    panic!("no first-bounce apex for {sport:?} on {surface:?}");
}

#[test]
fn governing_body_drops_and_playing_surfaces_pass() {
    for (sport, court, variant) in CASES {
        let protocol = sport.official_drop_test().unwrap();
        let range = protocol.rebound_min_m..=protocol.rebound_max_m;
        let official = drop_height(sport, protocol.surface, variant);
        let playing = drop_height(sport, court, variant);
        let unit = if protocol.units == "in" { 0.0254 } else { 1.0 };
        println!(
            "{court:?}: official {:.6}, court {:.6} {}",
            official / unit,
            playing / unit,
            protocol.units
        );
        for (surface, height) in [(protocol.surface, official), (court, playing)] {
            assert!(
                height > *range.start() && height < *range.end(),
                "{sport:?} {variant:?} {surface:?}: {height:.6} m outside {range:?}"
            );
        }
    }
}

#[test]
fn pickleball_equipment_and_court_are_independent() {
    let mut world = WorldState::with_sim_hz(
        SportId::PickleballUsapa2026,
        Some(SurfaceKind::PickleballIndoor),
        1,
        240,
    );
    assert_eq!(
        world.spec.ball,
        BallSpec::pickleball(PickleballBall::Indoor)
    );
    world.spec.ball = BallSpec::pickleball(PickleballBall::Outdoor);
    assert_eq!(world.spec.surface.kind, SurfaceKind::PickleballIndoor);
    assert!((world.spec.ball.cd_base.to_f64() - 0.33).abs() < 1e-9);
    let first = world.spec.ground_restitution();
    world.spec.surface = SurfaceSpec::preset(SurfaceKind::RigidPlate);
    assert!(world.spec.ground_restitution() > first);
    assert_eq!(world.spec.ground_restitution(), world.spec.ball.restitution);
    world.spec.ball = BallSpec::pickleball(PickleballBall::Indoor);
    assert!((world.spec.ball.cd_base.to_f64() - 0.45).abs() < 1e-9);
}

#[test]
fn sport_spec_generation_matches_rust_and_js() {
    let output = std::process::Command::new("python3")
        .arg("../../tools/sync_sport_specs.py")
        .arg("--check")
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("run the sport-spec parity check with Python 3.11+");
    assert!(
        output.status.success(),
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
}

#[test]
fn deterministic_state_hashes() {
    let inputs = [AthleteInput::default(); MAX_ATHLETES];
    for sport in SportId::ALL {
        let surfaces: &[Option<SurfaceKind>] = if sport == SportId::PickleballUsapa2026 {
            &[
                Some(SurfaceKind::PickleballOutdoor),
                Some(SurfaceKind::PickleballIndoor),
            ]
        } else {
            &[None]
        };
        for &surface in surfaces {
            let simulate = || {
                let mut world = WorldState::with_sim_hz(sport, surface, 1, 240);
                world.launch_ball(
                    Vec3Fixed::from_f64(-0.8, 2.0, 0.0),
                    Vec3Fixed::from_f64(-3.0, -0.5, 0.25),
                    Vec3Fixed::from_f64(0.0, 0.0, 18.0),
                ).unwrap();
                for _ in 0..240 {
                    step_world(&mut world, &inputs);
                }
                world_state_hash(&world)
            };
            let hash = simulate();
            assert_eq!(hash, simulate());
            println!("{sport:?} {surface:?} {hash:016x}");
        }
    }
}
