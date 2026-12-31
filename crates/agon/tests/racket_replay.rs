use agon::{
    AthleteInput, CourtSide, FaultReason, Fixed64, MAX_ATHLETES, Pickleball2026Config,
    Pickleball2026Event as Pickleball, Pickleball2026RuleProfile, PickleballClaim,
    PickleballEdition, PickleballRole, PickleballScoringMode, PlayerId, RacketObservation,
    RuleKernel, RuleProfile, SportId, TennisConfig, TennisEvent, TennisRuleProfile, Vec3Fixed,
    WorldState, racket_observations, step_world, world_state_hash,
};

fn ground(x: f64, z: f64) -> RacketObservation {
    RacketObservation::Ground {
        x: Fixed64::from_f64(x),
        z: Fixed64::from_f64(z),
    }
}

fn strike(team: u8, x: f64, z: f64) -> RacketObservation {
    RacketObservation::Strike {
        player: PlayerId(team * 2),
        team,
        foot_x: Fixed64::from_f64(x),
        foot_z: Fixed64::from_f64(z),
    }
}

fn flight(
    world: &mut WorldState,
    team: u8,
    foot: (f64, f64),
    y: f64,
    velocity: (f64, f64, f64),
) -> Vec<RacketObservation> {
    world
        .launch_ball(
            Vec3Fixed::from_f64(foot.0, y, foot.1),
            Vec3Fixed::from_f64(velocity.0, velocity.1, velocity.2),
            Vec3Fixed::ZERO,
        )
        .unwrap();
    let mut log = vec![strike(team, foot.0, foot.1)];
    let mut bounces = 0;
    for _ in 0..720 {
        let obs = step_world(world, &[AthleteInput::default(); MAX_ATHLETES]);
        log.extend(
            racket_observations(world, &obs)
                .filter(|event| !matches!(event, RacketObservation::Feet { .. })),
        );
        bounces += u8::from(obs.bounced_ground);
        if bounces >= 2 || obs.left_arena {
            break;
        }
    }
    assert!(bounces >= 2, "{log:?}");
    log
}

#[test]
fn athlete_contact_records_the_striking_player_and_feet() {
    let mut world = WorldState::new(SportId::TennisItf, None, 5);
    let feet = Vec3Fixed::from_f64(-12.2, 0.0, 1.0);
    world.athletes[0].pos = feet;
    world
        .launch_ball(
            feet + Vec3Fixed::from_f64(1.0, 1.0, 0.0),
            Vec3Fixed::ZERO,
            Vec3Fixed::ZERO,
        )
        .unwrap();
    let mut controls = [AthleteInput::default(); MAX_ATHLETES];
    controls[0].strike_pressed = true;
    let tick = step_world(&mut world, &controls);
    assert_eq!(
        racket_observations(&world, &tick).next(),
        Some(strike(0, -12.2, 1.0))
    );
}

#[test]
fn tennis_physics_replay_scores_games_and_a_set() {
    let mut world = WorldState::new(SportId::TennisItf, None, 7);
    let mut log = vec![TennisEvent::StartMatch];
    // Team 0 serves winners; team 1 double-faults into its own end. Service alternates per game.
    for game in 0..6 {
        for point in 0..4 {
            let side = if point % 2 == 0 { 1.0 } else { -1.0 };
            if game % 2 == 0 {
                log.extend(
                    flight(&mut world, 0, (-12.2, side), 2.8, (25.0, 0.0, -4.0 * side))
                        .into_iter()
                        .map(TennisEvent::Observation),
                );
            } else {
                for _ in 0..2 {
                    log.extend(
                        flight(&mut world, 1, (12.2, -side), 2.8, (-5.0, 0.0, 0.0))
                            .into_iter()
                            .map(TennisEvent::Observation),
                    );
                }
            }
        }
    }
    let mut rules = RuleKernel::new(TennisRuleProfile::new(TennisConfig {
        best_of_sets: 1,
        ..TennisConfig::default()
    }));
    let mut awarded = Vec::new();
    for event in log {
        let result = rules.step(&event);
        awarded.extend(result.point_awarded_to);
    }
    assert_eq!(awarded, [0; 24], "{:?}", rules.state);
    assert_eq!(rules.state.sets, [1, 0]);
    assert_eq!(rules.winner(), Some(0));
}

#[test]
fn pickleball_physics_replay_scores_an_eleven_point_game() {
    let mut world = WorldState::new(SportId::PickleballUsapa2026, None, 7);
    let mut log = vec![Pickleball::StartMatch];
    for point in 0..11 {
        let side = if point % 2 == 0 { 1.0 } else { -1.0 };
        log.extend(
            flight(&mut world, 0, (-7.0, side), 0.85, (15.0, 3.9, -3.0 * side))
                .into_iter()
                .map(Pickleball::Observation),
        );
    }
    let mut rules = RuleKernel::new(Pickleball2026RuleProfile::new(Pickleball2026Config {
        best_of_games: 1,
        ..Pickleball2026Config::default()
    }));
    let mut awarded = Vec::new();
    for event in &log {
        let result = rules.step(event);
        awarded.extend(result.point_awarded_to);
    }
    assert_eq!(awarded, [0; 11], "{:?}", rules.state);
    assert_eq!(rules.state.scores, [11, 0]);
    assert_eq!(rules.state.games_won, [1, 0]);
    assert_eq!(rules.winner(), Some(0));
}

#[test]
fn pickleball_serve_checks_diagonal_and_all_box_edges_without_trusting_in_bounds() {
    for (x, z, legal) in [
        (4.0, -1.0, true),
        (2.1, -1.0, false),
        (2.1336, -1.0, false),
        (4.0, 1.0, false),
        (4.0, 0.0, false),
        (6.7056, -1.0, false),
        (4.0, -3.048, false),
        (-4.0, -1.0, false),
    ] {
        let mut k = RuleKernel::new(Pickleball2026RuleProfile::default());
        k.step(&Pickleball::StartMatch);
        k.step(&Pickleball::Serve {
            server: PlayerId(0),
            side: CourtSide::RightEven,
        });
        let result = k.step(&Pickleball::BallBounced {
            pos_x: Fixed64::from_f64(x),
            pos_z: Fixed64::from_f64(z),
            in_bounds: !legal,
        });
        assert_eq!(
            result.fault_triggered,
            (!legal).then_some(FaultReason::ServiceBoxFault),
            "{x}, {z}"
        );
    }
}

#[test]
fn both_editions_replay_the_same_claim_log() {
    let log = [
        Pickleball::StartMatch,
        Pickleball::Observation(strike(0, -7.0, 1.0)),
        Pickleball::Observation(ground(4.0, -1.0)),
        Pickleball::ClaimWrongPlayer(PickleballClaim {
            claiming_team: 1,
            role: PickleballRole::Receiver,
            observed_player: PlayerId(3),
            observed_side: CourtSide::RightEven,
            late: false,
        }),
    ];
    let cfg = Pickleball2026Config {
        scoring_mode: PickleballScoringMode::Rally,
        ..Pickleball2026Config::default()
    };
    let replay = |edition| {
        let mut k = RuleKernel::new(Pickleball2026RuleProfile::with_edition(cfg, edition));
        for event in &log {
            k.step(event);
        }
        k
    };
    let old = replay(PickleballEdition::Usapa2026);
    let new = replay(PickleballEdition::Usapa2027);
    assert_eq!(old.profile.provenance().effective_from, Some("2026-01-01"));
    assert_eq!(new.profile.provenance().effective_from, Some("2027-01-01"));
    assert_eq!(old.state.scores, [0, 1]);
    assert_eq!(new.state.scores, [0, 0]);
    assert_eq!(new.state.rally_replays, 1);
    assert_eq!(new.state.active_server, PlayerId(0));
    assert_eq!(new.state.last_hitter, PlayerId::NONE);

    let short_game = Pickleball2026Config {
        target_points: 1,
        win_by: 1,
        best_of_games: 1,
        ..cfg
    };
    for (edition, winner) in [
        (PickleballEdition::Usapa2026, 1),
        (PickleballEdition::Usapa2027, 0),
    ] {
        let mut match_rules =
            RuleKernel::new(Pickleball2026RuleProfile::with_edition(short_game, edition));
        for event in log.iter().chain(&[
            Pickleball::Observation(strike(0, -7.0, 1.0)),
            Pickleball::Observation(ground(4.0, -1.0)),
            Pickleball::Observation(ground(5.0, -1.0)),
        ]) {
            match_rules.step(event);
        }
        assert_eq!(match_rules.winner(), Some(winner));
    }

    for (observed_player, late, claiming_team, score) in [
        (PlayerId(0), false, 0, [0, 1]),
        (PlayerId(1), true, 1, [1, 0]),
    ] {
        let mut k = new.clone();
        let result = k.step(&Pickleball::ClaimWrongPlayer(PickleballClaim {
            claiming_team,
            role: PickleballRole::Server,
            observed_player,
            observed_side: CourtSide::RightEven,
            late,
        }));
        assert_eq!(
            result.fault_triggered,
            Some(FaultReason::WrongServerOrReceiver)
        );
        assert_eq!(k.state.scores, score);
        assert_eq!(k.state.rally_replays, 1);
    }
}

#[test]
fn invalid_launch_rejects_without_mutating_the_world() {
    let mut world = WorldState::new(SportId::PickleballUsapa2026, None, 42);
    let before = world_state_hash(&world);
    for pos in [
        (-30.0, 2.0, 0.0),
        (0.0, -1.0, 0.0),
        (0.0, 2.0, 30.0),
        (0.0, 30.0, 0.0),
    ] {
        assert!(
            world
                .launch_ball(
                    Vec3Fixed::from_f64(pos.0, pos.1, pos.2),
                    Vec3Fixed::ZERO,
                    Vec3Fixed::ZERO
                )
                .is_err()
        );
        assert_eq!(world_state_hash(&world), before);
    }
}

#[cfg(feature = "c-abi")]
#[test]
fn c_abi_routes_kitchen_entry_and_reestablishment() {
    use agon::ffi::{
        AgonPickleballEventFfi, agon_rule_pickleball_free, agon_rule_pickleball_new,
        agon_rule_step_pickleball, agon_world_free, agon_world_launch_ball, agon_world_new,
        agon_world_state_hash,
    };
    let w = agon_world_new(SportId::PickleballUsapa2026 as u8, 0, 42);
    let before = agon_world_state_hash(w);
    assert_eq!(
        agon_world_launch_ball(w, -30.0, 2.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0),
        0
    );
    assert_eq!(agon_world_state_hash(w), before);
    agon_world_free(w);

    for reestablished in [false, true] {
        let k = agon_rule_pickleball_new(0, 1, 3, 11);
        let send = |kind, player_id, team, pos_x, pos_z| {
            agon_rule_step_pickleball(
                k,
                AgonPickleballEventFfi {
                    kind,
                    player_id,
                    team,
                    pos_x,
                    pos_z,
                    in_bounds: 1,
                    ..Default::default()
                },
            )
        };
        send(0, 0, 0, 0.0, 0.0);
        send(1, 0, 0, 0.0, 0.0);
        send(4, 0, 0, 4.0, -1.0);
        send(2, 2, 1, 0.0, 0.0);
        send(4, 0, 0, -4.0, 1.0);
        send(2, 0, 0, 0.0, 0.0);
        assert_eq!(send(2, 2, 1, 0.0, 0.0).fault_triggered, 0);
        assert_eq!(send(11, 3, 1, 0.0, 0.0).fault_triggered, 0);
        send(4, 0, 0, -4.0, 1.0);
        let pending = send(4, 0, 0, -4.5, 1.0);
        assert_eq!(pending.serving_team, 0);
        if reestablished {
            let settled = send(12, 2, 1, 0.0, 0.0);
            assert_eq!(settled.fault_triggered, FaultReason::DoubleBounce as u8);
            assert_eq!(settled.serving_team, 1);
        }
        let result = send(11, 2, 1, 0.0, 0.0);
        assert_eq!(
            result.fault_triggered,
            if reestablished {
                0
            } else {
                FaultReason::NvzMomentumFault as u8
            }
        );
        assert_eq!(result.score_0, u8::from(!reestablished));
        agon_rule_pickleball_free(k);
    }
}

#[test]
fn pickleball_2027_checks_volley_and_drop_serve_motion() {
    use agon::PickleballServeMotion::{Drop, Volley};
    let fx = Fixed64::from_f64;
    let volley = |arc, ball, head| Volley {
        paddle_vertical_velocity: fx(arc),
        ball_height: fx(ball),
        waist_height: fx(1.0),
        paddle_head_height: fx(head),
        wrist_height: fx(0.8),
    };
    for (motion, legal) in [
        (volley(1.0, 0.9, 0.75), true),
        (volley(0.0, 0.9, 0.75), false),
        (volley(-1.0, 0.9, 0.75), false),
        (volley(1.0, 1.0, 0.75), false),
        (volley(1.0, 0.9, 0.85), false),
        (Drop { natural_release: true, bounces_before_contact: 1 }, true),
        (Drop { natural_release: false, bounces_before_contact: 1 }, false),
        (Drop { natural_release: true, bounces_before_contact: 0 }, false),
        (Drop { natural_release: true, bounces_before_contact: 2 }, true),
        (Drop { natural_release: false, bounces_before_contact: 2 }, false),
    ] {
        let mut rules = RuleKernel::new(Pickleball2026RuleProfile::with_edition(
            Pickleball2026Config::default(), PickleballEdition::Usapa2027,
        ));
        rules.step(&Pickleball::StartMatch);
        let result = rules.step(&Pickleball::Observation(RacketObservation::PickleballServeStrike {
            player: PlayerId(0), team: 0, foot_x: fx(-7.1), foot_z: fx(1.0), motion,
        }));
        assert_eq!(result.fault_triggered, (!legal).then_some(FaultReason::IllegalServeMotion), "{motion:?}");
        if legal {
            let result = rules.step(&Pickleball::Observation(ground(4.0, -1.0)));
            assert!(result.state_changed && result.fault_triggered.is_none());
        }
    }
}

#[test]
fn pickleball_adaptive_receiver_may_return_the_second_bounce_or_fault_on_the_third() {
    let config = Pickleball2026Config { doubles: false, ..Pickleball2026Config::default() };
    let game = |adaptive| {
        let profile = Pickleball2026RuleProfile::with_edition(config, PickleballEdition::Usapa2027);
        let profile = if adaptive { profile.with_adaptive_players(&[PlayerId(2)]) } else { profile };
        let mut rules = RuleKernel::new(profile);
        rules.step(&Pickleball::StartMatch);
        assert!(rules.step(&Pickleball::Observation(strike(0, -7.1, 1.0))).fault_triggered.is_none());
        rules
    };
    let bounce = |x, z| Pickleball::Observation(ground(x, z));
    let mut adaptive = game(true);
    assert!(adaptive.step(&bounce(4.0, -1.0)).fault_triggered.is_none());
    assert!(adaptive.step(&bounce(7.5, -4.5)).fault_triggered.is_none());
    assert_eq!(adaptive.step(&bounce(-2.0, 4.5)).fault_triggered, Some(FaultReason::ThirdBounce));
    let mut returning = game(true);
    returning.step(&bounce(4.0, -1.0));
    returning.step(&bounce(7.5, -4.5));
    let result = returning.step(&Pickleball::Observation(strike(1, 7.5, -4.5)));
    assert!(result.state_changed && result.fault_triggered.is_none());
    assert_eq!(returning.step(&bounce(-4.0, 4.5)).fault_triggered, Some(FaultReason::OutOfBounds));
    let mut standing = game(false);
    standing.step(&bounce(4.0, -1.0));
    assert_eq!(standing.step(&bounce(7.5, -4.5)).fault_triggered, Some(FaultReason::DoubleBounce));
    assert_eq!(game(true).step(&bounce(7.5, -4.5)).fault_triggered, Some(FaultReason::ServiceBoxFault));
    assert_eq!(game(true).step(&Pickleball::Observation(strike(1, 4.0, -1.0))).fault_triggered,
        Some(FaultReason::TwoBounceViolation));
}
