//! Community Sports Pack #1 Integration Tests (Milestone A-06)
//!
//! Covers end-to-end physics, regulation rosters, GGPO rollback zero-desync, and
//! full deterministic RuleKernel<P> state machines for:
//!   - Padel (FIP: tempered glass + wire mesh enclosure, Golden Point & Advantage, 2v2)
//!   - Table Tennis (ITTF: high-spin 40 mm ABS ball, own-half serve bounce, no-volley, 11-pt deuce)
//!   - Volleyball (FIVB: 3-touch limit, Rule 14.4.1/14.4.2 block exemption, 25/15 sets, 6v6)

use agon::{
    AthleteInput, FaultReason, Fixed64, MAX_ATHLETES, PHYSICS_HZ, PadelConfig, PadelEvent,
    PadelRuleProfile, PlayerId, RollbackSession, RuleKernel, RulePhase, SportId, SurfaceKind,
    TableTennisConfig, TableTennisEvent, TableTennisRuleProfile, TableTennisServePhase, Vec3Fixed,
    VolleyballConfig, VolleyballEvent, VolleyballRuleProfile, WorldState, step_world,
    world_state_hash,
};

#[test]
fn padel_fip_rules_golden_point_wall_laws_and_terminal_absorption() {
    // 1. Golden Point (Punto de Oro): 40-40 decides game immediately with zero Advantage
    let mut gp = RuleKernel::new(PadelRuleProfile::new(PadelConfig {
        best_of_sets: 1,
        tiebreak_target: 7,
        golden_point: true,
    }));
    gp.step(&PadelEvent::StartMatch);
    assert_eq!(gp.phase(), RulePhase::Live);

    // Build 40-40 deuce: A wins 3, B wins 3
    for _ in 0..3 {
        gp.step(&PadelEvent::PointWon { team: 0 });
    }
    for _ in 0..3 {
        gp.step(&PadelEvent::PointWon { team: 1 });
    }
    assert_eq!(gp.state.points, [3, 3]);

    // Next point wins Game 1 immediately under Punto de Oro (never enters Advantage = 4)
    let res = gp.step(&PadelEvent::PointWon { team: 1 });
    assert_eq!(res.point_awarded_to, Some(1));
    assert_eq!(gp.state.games, [0, 1]);
    assert_eq!(gp.state.points, [0, 0]);

    // Win 5 more love games (20 points) to complete 6-0 set and reach Terminal
    for _ in 0..20 {
        gp.step(&PadelEvent::PointWon { team: 1 });
    }
    assert_eq!(gp.phase(), RulePhase::Terminal);
    assert_eq!(gp.winner(), Some(1));

    // Terminal absorption: further events are strict no-ops
    let hash_before = gp.state_hash();
    let absorbed = gp.step(&PadelEvent::PointWon { team: 0 });
    assert!(!absorbed.state_changed);
    assert_eq!(gp.state_hash(), hash_before);

    // 2. Advantage mode + FIP wall & serve rules
    let mut adv = RuleKernel::new(PadelRuleProfile::new(PadelConfig {
        best_of_sets: 3,
        tiebreak_target: 7,
        golden_point: false,
    }));
    adv.step(&PadelEvent::StartMatch);

    // Legal serve -> net cord let replays serve with 0 fault and 0 score change
    let let_res = adv.step(&PadelEvent::ServeAttempt {
        in_service_box: true,
        hit_wire_mesh_after_bounce: false,
        touched_net_cord: true,
        waist_or_foot_fault: false,
    });
    assert!(let_res.fault_triggered.is_none());
    assert_eq!(adv.state.serve_faults, 0);
    assert_eq!(adv.state.serve_let_count, 1);
    assert_eq!(adv.state.points, [0, 0]);

    // Serve into box then hits wire mesh -> FIP Rule 6.k Serve FAULT!
    let mesh_serve_fault = adv.step(&PadelEvent::ServeAttempt {
        in_service_box: true,
        hit_wire_mesh_after_bounce: true,
        touched_net_cord: false,
        waist_or_foot_fault: false,
    });
    assert_eq!(mesh_serve_fault.fault_triggered, Some(FaultReason::WallMeshFault));
    assert_eq!(adv.state.serve_faults, 1);
    assert_eq!(adv.state.points, [0, 0]);

    // Second serve legal -> enters live rally!
    let legal_serve = adv.step(&PadelEvent::ServeAttempt {
        in_service_box: true,
        hit_wire_mesh_after_bounce: false,
        touched_net_cord: false,
        waist_or_foot_fault: false,
    });
    assert!(legal_serve.fault_triggered.is_none());
    assert!(adv.state.serve_in_play);
    assert!(adv.state.bounced_on_receiver_court);

    // Post-bounce opponent glass wall is LIVE!
    let live_glass = adv.step(&PadelEvent::WallHit {
        wall_is_glass: true,
        on_team_side: 1,
    });
    assert!(live_glass.fault_triggered.is_none());
    assert!(live_glass.point_awarded_to.is_none());

    // Team 1 plays legal own-glass boast back over net -> rally stays LIVE!
    adv.step(&PadelEvent::PlayerHit { team: 1 });
    let own_boast = adv.step(&PadelEvent::WallHit {
        wall_is_glass: true,
        on_team_side: 1,
    });
    assert!(own_boast.fault_triggered.is_none());
    assert!(own_boast.point_awarded_to.is_none());

    // Team 1 hits opponent's glass DIRECTLY before bounce -> DirectWallBeforeBounce FAULT!
    let direct_fault = adv.step(&PadelEvent::WallHit {
        wall_is_glass: true,
        on_team_side: 0,
    });
    assert_eq!(
        direct_fault.fault_triggered,
        Some(FaultReason::DirectWallBeforeBounce)
    );
    assert_eq!(direct_fault.point_awarded_to, Some(0));
    assert_eq!(adv.state.points, [1, 0]);

    // Own-mesh boast before crossing net -> WallMeshFault!
    adv.step(&PadelEvent::ServeAttempt {
        in_service_box: true,
        hit_wire_mesh_after_bounce: false,
        touched_net_cord: false,
        waist_or_foot_fault: false,
    });
    adv.step(&PadelEvent::PlayerHit { team: 1 });
    let own_mesh = adv.step(&PadelEvent::WallHit {
        wall_is_glass: false,
        on_team_side: 1,
    });
    assert_eq!(own_mesh.fault_triggered, Some(FaultReason::WallMeshFault));
    assert_eq!(own_mesh.point_awarded_to, Some(0));
    assert_eq!(adv.state.points, [2, 0]);
}

#[test]
fn table_tennis_ittf_rules_serve_sequence_no_volley_and_deuce_alternation() {
    let mut tt = RuleKernel::new(TableTennisRuleProfile::new(TableTennisConfig {
        best_of_games: 3,
        target_points: 11,
        win_by: 2,
        serves_per_turn: 2,
    }));
    tt.step(&TableTennisEvent::StartMatch);

    // 1. Legal serve: own half bounce -> net cord let -> replays without score/server change
    tt.step(&TableTennisEvent::ServeStruck { server_team: 0 });
    tt.step(&TableTennisEvent::BallBounced {
        on_team_side: 0,
        in_bounds: true,
    });
    assert_eq!(tt.state.serve_phase, TableTennisServePhase::BouncedOwnHalf);
    let let_res = tt.step(&TableTennisEvent::BallCrossedNet {
        touched_net_cord: true,
    });
    assert!(let_res.point_awarded_to.is_none());
    assert_eq!(tt.state.let_count, 1);
    assert_eq!(tt.state.scores, [0, 0]);
    assert_eq!(tt.state.serving_team, 0);

    // 2. Legal serve -> receiver half bounce -> rally -> ITTF Law 2.7 NO VOLLEY fault!
    tt.step(&TableTennisEvent::ServeStruck { server_team: 0 });
    tt.step(&TableTennisEvent::BallBounced {
        on_team_side: 0,
        in_bounds: true,
    });
    tt.step(&TableTennisEvent::BallBounced {
        on_team_side: 1,
        in_bounds: true,
    });
    assert_eq!(tt.state.serve_phase, TableTennisServePhase::InRally);
    // Team 1 returns legally after bounce
    let ret = tt.step(&TableTennisEvent::PlayerHit { team: 1 });
    assert!(ret.fault_triggered.is_none());
    // Team 0 tries to volley before bounce on own half -> VolleyFault -> point to Team 1!
    let volley = tt.step(&TableTennisEvent::PlayerHit { team: 0 });
    assert_eq!(volley.fault_triggered, Some(FaultReason::VolleyFault));
    assert_eq!(volley.point_awarded_to, Some(1));
    assert_eq!(tt.state.scores, [0, 1]);
    assert_eq!(tt.state.serving_team, 0); // 1 point played -> still server 0

    // 3. After 2nd point -> server rotates to team 1!
    tt.step(&TableTennisEvent::PointWon { team: 0 });
    assert_eq!(tt.state.scores, [1, 1]);
    assert_eq!(tt.state.serving_team, 1);

    // 4. Advance to 10-10 deuce and verify 1-serve alternation every single point
    for _ in 0..9 {
        tt.step(&TableTennisEvent::PointWon { team: 0 });
        tt.step(&TableTennisEvent::PointWon { team: 1 });
    }
    assert_eq!(tt.state.scores, [10, 10]);
    assert_eq!(tt.state.serving_team, 0);

    // 11-10 does NOT win game (must win by 2) AND immediately flips server!
    tt.step(&TableTennisEvent::PointWon { team: 0 });
    assert_eq!(tt.state.scores, [11, 10]);
    assert_eq!(tt.state.games_won, [0, 0]);
    assert_eq!(tt.state.serving_team, 1);

    // 11-11 flips server back to 0!
    tt.step(&TableTennisEvent::PointWon { team: 1 });
    assert_eq!(tt.state.scores, [11, 11]);
    assert_eq!(tt.state.serving_team, 0);

    // 12-11 flips server to 1, then 13-11 wins Game 1 & flips game starting server to 1!
    tt.step(&TableTennisEvent::PointWon { team: 0 });
    assert_eq!(tt.state.serving_team, 1);
    tt.step(&TableTennisEvent::PointWon { team: 0 });
    assert_eq!(tt.state.games_won, [1, 0]);
    assert_eq!(tt.state.scores, [0, 0]);
    assert_eq!(tt.state.game_starting_server, 1);
    assert_eq!(tt.state.serving_team, 1);

    // Win Game 2 11-0 -> Terminal match win + strict absorption
    for _ in 0..11 {
        tt.step(&TableTennisEvent::PointWon { team: 0 });
    }
    assert_eq!(tt.phase(), RulePhase::Terminal);
    assert_eq!(tt.winner(), Some(0));
    let hash_done = tt.state_hash();
    assert!(!tt.step(&TableTennisEvent::PointWon { team: 1 }).state_changed);
    assert_eq!(tt.state_hash(), hash_done);
}

#[test]
fn volleyball_fivb_rules_three_touch_block_exemption_rotation_and_deciding_set() {
    let mut vb = RuleKernel::new(VolleyballRuleProfile::new(VolleyballConfig::default()));
    vb.step(&VolleyballEvent::StartMatch);

    // 1. Serve from Team 0 -> Team 1 takes 3 legal touches, 4th touch triggers FourHits!
    vb.step(&VolleyballEvent::Serve { team: 0 });
    assert!(
        vb.step(&VolleyballEvent::TeamTouch {
            player: PlayerId(7),
            team: 1
        })
        .fault_triggered
        .is_none()
    );
    assert!(
        vb.step(&VolleyballEvent::TeamTouch {
            player: PlayerId(8),
            team: 1
        })
        .fault_triggered
        .is_none()
    );
    assert!(
        vb.step(&VolleyballEvent::TeamTouch {
            player: PlayerId(9),
            team: 1
        })
        .fault_triggered
        .is_none()
    );
    assert_eq!(vb.state.team_touches, 3);
    let four_hits = vb.step(&VolleyballEvent::TeamTouch {
        player: PlayerId(10),
        team: 1,
    });
    assert_eq!(four_hits.fault_triggered, Some(FaultReason::FourHits));
    assert_eq!(four_hits.point_awarded_to, Some(0));
    assert_eq!(vb.state.scores, [1, 0]);

    // 2. FIVB Rule 14.4.1 & 14.4.2: Block touch does NOT count toward 3 hits AND blocker can take Touch #1!
    vb.step(&VolleyballEvent::Serve { team: 0 });
    vb.step(&VolleyballEvent::BlockTouch {
        player: PlayerId(7),
        team: 1,
    });
    assert_eq!(vb.state.team_touches, 0);
    assert!(vb.state.last_touch_was_block);
    // Same player (PlayerId(7)) legally makes Touch #1 right after own block!
    let blocker_followup = vb.step(&VolleyballEvent::TeamTouch {
        player: PlayerId(7),
        team: 1,
    });
    assert!(blocker_followup.fault_triggered.is_none());
    assert_eq!(vb.state.team_touches, 1);

    // Same player touching AGAIN without a block -> DoubleContact fault!
    let dbl = vb.step(&VolleyballEvent::TeamTouch {
        player: PlayerId(7),
        team: 1,
    });
    assert_eq!(dbl.fault_triggered, Some(FaultReason::DoubleContact));
    assert_eq!(dbl.point_awarded_to, Some(0));
    assert_eq!(vb.state.scores, [2, 0]);

    // 3. Side-out rotates receiving team clockwise by 1 (mod 6)
    let rot1_before = vb.state.rotation[1];
    vb.step(&VolleyballEvent::PointWon { team: 1 });
    assert_eq!(vb.state.serving_team, 1);
    assert_eq!(vb.state.rotation[1], (rot1_before + 1) % 6);

    // 4. Play to 2-2 sets (25-pt regular sets), verify 5th deciding set ends at 15-0!
    for _ in 0..23 {
        vb.step(&VolleyballEvent::PointWon { team: 0 });
    }
    assert_eq!(vb.state.sets_won, [1, 0]);
    for _ in 0..25 {
        vb.step(&VolleyballEvent::PointWon { team: 1 });
    }
    assert_eq!(vb.state.sets_won, [1, 1]);
    for _ in 0..25 {
        vb.step(&VolleyballEvent::PointWon { team: 0 });
    }
    for _ in 0..25 {
        vb.step(&VolleyballEvent::PointWon { team: 1 });
    }
    assert_eq!(vb.state.sets_won, [2, 2]);
    assert_eq!(vb.phase(), RulePhase::Live);

    // Deciding 5th set target = 15 points (win by 2)
    for _ in 0..14 {
        vb.step(&VolleyballEvent::PointWon { team: 1 });
    }
    assert_eq!(vb.phase(), RulePhase::Live);
    assert_eq!(vb.state.scores, [0, 14]);
    vb.step(&VolleyballEvent::PointWon { team: 1 });
    assert_eq!(vb.phase(), RulePhase::Terminal);
    assert_eq!(vb.winner(), Some(1));
    assert_eq!(vb.state.sets_won, [2, 3]);

    // Terminal absorption
    let hash_done = vb.state_hash();
    assert!(!vb.step(&VolleyballEvent::PointWon { team: 0 }).state_changed);
    assert_eq!(vb.state_hash(), hash_done);
}

#[test]
fn padel_double_wall_corner_bounce_and_regulation_rosters() {
    let neutral = [AthleteInput::default(); MAX_ATHLETES];

    // 1. Padel "doble pared" corner trajectory: bounces off back glass (+X=10) AND side glass (+Z=5)
    let mut w = WorldState::new(SportId::PadelFip, Some(SurfaceKind::PadelTurf), 901);
    w.launch_ball(
        Vec3Fixed::from_f64(7.8, 1.6, 2.8),
        Vec3Fixed::from_f64(14.0, 0.4, 12.0),
        Vec3Fixed::ZERO,
    ).unwrap();
    let mut glass_hits = 0u32;
    let mut saw_vx_flip = false;
    let mut saw_vz_flip = false;
    for _ in 0..140 {
        let obs = step_world(&mut w, &neutral);
        if obs.hit_wall_glass {
            glass_hits += 1;
        }
        if w.ball.vel.x.to_f64() < 0.0 {
            saw_vx_flip = true;
        }
        if w.ball.vel.z.to_f64() < 0.0 {
            saw_vz_flip = true;
        }
        assert!(
            w.ball.pos.x.to_f64().abs() <= 10.001 && w.ball.pos.z.to_f64().abs() <= 5.001,
            "Double-glass corner trajectory must never tunnel out of enclosure"
        );
    }
    assert!(
        glass_hits >= 2 && saw_vx_flip && saw_vz_flip,
        "Padel corner shot must rebound cleanly off both back and side glass (hits={glass_hits}, vx_flip={saw_vx_flip}, vz_flip={saw_vz_flip})"
    );

    // 2. Regulation roster counts: Padel 2v2 (4), Table Tennis 1v1 (2), Volleyball 6v6 (12)
    let padel_reg = WorldState::with_regulation_roster(SportId::PadelFip, None, 902, PHYSICS_HZ);
    assert_eq!(padel_reg.active_athlete_count, 4);
    assert_eq!(padel_reg.athletes[0].team, 0);
    assert_eq!(padel_reg.athletes[1].team, 0);
    assert_eq!(padel_reg.athletes[2].team, 1);
    assert_eq!(padel_reg.athletes[3].team, 1);

    let tt_reg = WorldState::with_regulation_roster(SportId::TableTennisIttf, None, 903, PHYSICS_HZ);
    assert_eq!(tt_reg.active_athlete_count, 2);
    assert!(
        tt_reg.athletes[0].pos.x.to_f64().abs() < 1.37,
        "Table Tennis athletes must spawn within table half-length bounds"
    );

    let vb_reg = WorldState::with_regulation_roster(SportId::VolleyballFivb, None, 904, PHYSICS_HZ);
    assert_eq!(vb_reg.active_athlete_count, 12);
    let team0 = (0..12).filter(|&i| vb_reg.athletes[i].team == 0).count();
    let team1 = (0..12).filter(|&i| vb_reg.athletes[i].team == 1).count();
    assert_eq!((team0, team1), (6, 6));

    // 3. WorldState stays compact (< 4 KB) for fast GGPO ring-buffer snapshots
    assert!(
        core::mem::size_of::<WorldState>() < 4096,
        "WorldState must remain < 4096 bytes for GGPO snapshot efficiency (got {})",
        core::mem::size_of::<WorldState>()
    );
}

#[test]
fn ggpo_rollback_zero_desync_across_community_pack1_sports() {
    let cases = [
        (
            SportId::PadelFip,
            Vec3Fixed::from_f64(-6.0, 1.4, -1.5),
            Vec3Fixed::from_f64(18.0, 2.2, 6.5),
            Vec3Fixed::from_f64(0.0, 0.0, -90.0),
        ),
        (
            SportId::TableTennisIttf,
            Vec3Fixed::from_f64(-1.1, 0.25, 0.0),
            Vec3Fixed::from_f64(14.0, 1.8, 0.4),
            Vec3Fixed::from_f64(0.0, 0.0, -550.0),
        ),
        (
            SportId::VolleyballFivb,
            Vec3Fixed::from_f64(-8.0, 2.8, 0.0),
            Vec3Fixed::from_f64(15.5, 3.4, 0.5),
            Vec3Fixed::from_f64(0.0, 1.0, 0.0),
        ),
    ];

    for (sport, pos, vel, omega) in cases {
        let mut oracle = WorldState::new(sport, None, 950);
        oracle.launch_ball(pos, vel, omega).unwrap();

        let mut peer = RollbackSession::<16>::new_boxed(oracle.clone(), 1 << 0);
        let mut remote_schedule = Vec::new();
        for f in 0u64..48 {
            let local = AthleteInput {
                move_x: Fixed64::from_f64(if f % 8 < 4 { 0.7 } else { -0.5 }),
                move_z: Fixed64::from_f64(0.3),
                ..AthleteInput::default()
            };
            let remote = AthleteInput {
                move_x: Fixed64::from_f64(if f % 10 < 5 { -0.8 } else { 0.4 }),
                move_z: Fixed64::from_f64(-0.4),
                ..AthleteInput::default()
            };
            remote_schedule.push(remote);

            let mut frame_inputs = [AthleteInput::default(); MAX_ATHLETES];
            frame_inputs[0] = local;
            frame_inputs[1] = remote;
            step_world(&mut oracle, &frame_inputs);

            // Peer predicts remote input while true remote arrives 4 frames late
            let _ = peer.advance_local(&[(0, local)]);
            if f >= 4 {
                let late_frame = f - 4;
                peer.receive_remote_input(late_frame, 1, remote_schedule[late_frame as usize]);
            }
        }
        // Flush final 4 delayed remote packets
        for late_frame in 44u64..48 {
            peer.receive_remote_input(late_frame, 1, remote_schedule[late_frame as usize]);
        }

        assert_eq!(
            world_state_hash(&oracle),
            peer.state_hash(),
            "GGPO rollback must converge to bit-exact hash for {:?}",
            sport
        );
    }
}
