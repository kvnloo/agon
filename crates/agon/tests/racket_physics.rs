use agon::{
    AthleteInput, BallSpec, Fixed64, ImplementContact, MAX_ATHLETES, PickleballBall, SportId,
    SportSpec, SurfaceKind, Vec3Fixed, WorldState, contact_paddle, contact_racket, step_world,
};

#[test]
fn tennis_bounce_loses_more_energy_at_match_speed_and_grips_oblique_spin() {
    for surface in [
        SurfaceKind::RigidPlate,
        SurfaceKind::TennisHard,
        SurfaceKind::TennisClay,
        SurfaceKind::TennisGrass,
    ] {
        let bounce = |speed: f64, forward, spin| {
            let mut world = WorldState::with_sim_hz(SportId::TennisItf, Some(surface), 1, 1000);
            let radius = world.spec.ball.radius_m.to_f64();
            world
                .launch_ball(
                    Vec3Fixed::from_f64(-5.0, radius + 0.001, 0.0),
                    Vec3Fixed::from_f64(forward, -speed, 0.0),
                    Vec3Fixed::from_f64(0.0, 0.0, spin),
                )
                .unwrap();
            let obs = step_world(&mut world, &[AthleteInput::default(); MAX_ATHLETES]);
            assert!(obs.bounced_ground);
            (
                obs.post_bounce_ke.to_f64() / obs.pre_bounce_ke.to_f64(),
                world.ball.vel,
            )
        };
        let low_min = bounce(5.0, 0.0, 0.0).0.min(bounce(7.0, 0.0, 0.0).0);
        let high_max = bounce(20.0, 0.0, 0.0).0.max(bounce(25.0, 0.0, 0.0).0);
        assert!(high_max < low_min, "{surface:?}: {high_max} >= {low_min}");
        if surface == SurfaceKind::RigidPlate {
            continue;
        }
        let (_, top) = bounce(8.0, 12.0, -200.0);
        let (_, back) = bounce(8.0, 12.0, 200.0);
        assert!(
            top.x > back.x && back.x > Fixed64::ZERO,
            "{surface:?}: {top:?} vs {back:?}"
        );
        assert!(top.y / top.x < back.y / back.x, "{surface:?}");
    }
}

#[test]
fn pickleball_topspin_dips_and_backspin_rises_less_than_symmetric_lift() {
    for variant in [PickleballBall::Outdoor, PickleballBall::Indoor] {
        for direction in [-1.0, 1.0] {
            let flight = |spin, backspin_scale, magnus_scale| {
                let mut world =
                    WorldState::with_sim_hz(SportId::PickleballUsapa2026, None, 1, 1000);
                world.spec.ball = BallSpec::pickleball(variant);
                if let Some(scale) = backspin_scale {
                    world.spec.ball.backspin_cl_scale = Fixed64::from_f64(scale);
                }
                world.spec.ball.magnus_k_r =
                    world.spec.ball.magnus_k_r * Fixed64::from_f64(magnus_scale);
                world
                    .launch_ball(
                        Vec3Fixed::from_f64(-4.0 * direction, 2.5, 0.0),
                        Vec3Fixed::from_f64(13.0 * direction, 1.0, 0.0),
                        Vec3Fixed::from_f64(0.0, 0.0, spin * direction),
                    )
                    .unwrap();
                for _ in 0..200 {
                    step_world(&mut world, &[AthleteInput::default(); MAX_ATHLETES]);
                }
                (world.ball.pos.y.to_f64(), world.ball.vel.y.to_f64())
            };
            let top = flight(-130.0, None, 1.0);
            let symmetric_top = flight(-130.0, Some(1.0), 0.65);
            let back = flight(130.0, None, 1.0);
            let symmetric_back = flight(130.0, Some(1.0), 0.65);
            let no_lift = flight(130.0, Some(1.0), 0.0);
            assert!(top.0 < symmetric_top.0 && top.1 < symmetric_top.1);
            assert!(no_lift.0 < back.0 && back.0 < symmetric_back.0);
            assert!(no_lift.1 < back.1 && back.1 < symmetric_back.1);
        }
    }
}

#[test]
fn centered_implement_impact_conserves_momentum_and_dissipates_energy() {
    let velocity = Vec3Fixed::from_f64(-10.0, 0.0, 0.0);
    let swing = Vec3Fixed::from_f64(20.0, 8.0, 0.0);
    let spin = Vec3Fixed::ZERO;
    let normal = Vec3Fixed::from_f64(2.0, 0.0, 0.0);
    let mut transferred_spin = [0.0; 2];
    for (index, (sport, forward)) in [
        (SportId::TennisItf, 31.85),
        (SportId::PickleballUsapa2026, 31.25),
    ]
    .into_iter()
    .enumerate()
    {
        let spec = SportSpec::preset(sport, None);
        let face = spec.contact.unwrap();
        let ball = spec.ball;
        let contact: fn(
            &BallSpec,
            Vec3Fixed,
            Vec3Fixed,
            Vec3Fixed,
            Vec3Fixed,
        ) -> Option<ImplementContact> = if sport == SportId::TennisItf {
            contact_racket
        } else {
            contact_paddle
        };
        let result = contact(&ball, velocity, spin, swing, normal).unwrap();
        assert_eq!(Some(result), contact(&ball, velocity, spin, swing, normal));
        assert!(contact(&ball, swing, spin, velocity, normal).is_none());
        assert!(contact(&ball, velocity, spin, swing, Vec3Fixed::ZERO).is_none());
        let mv =
            |v: Vec3Fixed, f: Vec3Fixed| v.scale(ball.mass_kg) + f.scale(face.effective_mass_kg);
        assert!(
            (mv(result.velocity, result.face_velocity) - mv(velocity, swing))
                .norm()
                .to_f64()
                < 1e-5
        );
        let inertia = ball.mass_kg * ball.inertia_factor * ball.radius_m * ball.radius_m;
        let energy = |v: Vec3Fixed, w: Vec3Fixed, f: Vec3Fixed| {
            (v.dot(v) * ball.mass_kg + w.dot(w) * inertia + f.dot(f) * face.effective_mass_kg)
                .to_f64()
                / 2.0
        };
        assert!(
            energy(result.velocity, result.spin, result.face_velocity)
                < energy(velocity, spin, swing)
        );
        assert!(
            ((result.velocity.x - result.face_velocity.x).to_f64()
                - 30.0 * face.restitution.to_f64())
            .abs()
                < 1e-5
        );
        assert!(
            (result.velocity.x.to_f64() - forward).abs() < 1e-5,
            "{:?}",
            result.velocity
        );
        assert!(result.velocity.y > Fixed64::ZERO);
        transferred_spin[index] = result.spin.norm().to_f64();
    }
    assert!(transferred_spin[0] > transferred_spin[1] && transferred_spin[1] > 0.0);
}

#[test]
fn implement_impacts_match_the_shared_runtime_fixture() {
    let fixture = include_str!("fixtures/implement-contact.csv");
    for row in fixture.lines().filter(|line| !line.starts_with('#')) {
        let (sport, columns) = row.split_once(',').unwrap();
        let values: Vec<f64> = columns.split(',').map(|v| v.parse().unwrap()).collect();
        let v = |i: usize| Vec3Fixed::from_f64(values[i], values[i + 1], values[i + 2]);
        let (sport_id, contact): (_, fn(&BallSpec, _, _, _, _) -> _) = if sport == "tennis" {
            (SportId::TennisItf, contact_racket)
        } else {
            assert_eq!(sport, "pickleball");
            (SportId::PickleballUsapa2026, contact_paddle)
        };
        let ball = SportSpec::preset(sport_id, None).ball;
        let result: ImplementContact = contact(&ball, v(0), v(3), v(6), v(9)).unwrap();
        let components =
            [result.velocity, result.spin, result.face_velocity].map(|v| [v.x, v.y, v.z]);
        let rounded = components
            .into_iter()
            .flatten()
            .map(|v| (v.to_f64() * 10_000.0).round());
        assert!(
            rounded.eq(values[12..].iter().copied()),
            "{row}: {result:?}"
        );
    }
}
