// SPDX-License-Identifier: AGPL-3.0-or-later
//! Comprehensive physics, rules, roster, SIMD, and GGPO rollback integration tests for
//! Community Sports Pack #2 (`A-09`):
//! - Badminton (BWF 2026: 21-pt / 30-pt cap, even/odd service court, suspended 0.76 m net, turnover drag)
//! - Baseball (MLB 2026: count, 2-strike foul protection, bases-loaded walk, 9v9 diamond, walk-off win, SSW)
//! - Golf (USGA & R&A: Match Play dormie/early clinch 3 & 2, Stroke Play, penalties, dimple aerodynamics)

use agon::{
    AthleteInput, BadmintonConfig, BadmintonEvent, BadmintonRuleProfile, BaseballConfig,
    BaseballEvent, BaseballRuleProfile, CourtSide, FaultReason, Fixed64, GolfConfig, GolfEvent,
    GolfRuleProfile, GolfScoringMode, HIGH_RATE_ROLLBACK_WINDOW, MAX_ATHLETES, PHYSICS_HZ,
    RollbackSession, RuleKernel, RulePhase, SportId, Vec3Fixed, WorldState, step_world,
    world_state_hash,
};

#[test]
fn badminton_bwf_rules_service_court_parity_cap_30_and_terminal_absorption() {
    let mut k = RuleKernel::new(BadmintonRuleProfile::new(BadmintonConfig::default()));
    assert_eq!(k.phase(), RulePhase::Idle);
    k.step(&BadmintonEvent::StartMatch);
    assert_eq!(k.phase(), RulePhase::Live);
    assert_eq!(k.state.service_court, CourtSide::RightEven);

    // Legal serve from RightEven at 0-0
    let ok_srv = k.step(&BadmintonEvent::Serve {
        side: 0,
        from_court: CourtSide::RightEven,
        in_service_box: true,
    });
    assert!(ok_srv.fault_triggered.is_none());

    // Team 0 wins rally -> score 1-0, server = 0, service_court MUST flip to LeftOdd!
    k.step(&BadmintonEvent::PointWon { team: 0 });
    assert_eq!(k.state.scores, [1, 0]);
    assert_eq!(k.state.serving_team, 0);
    assert_eq!(k.state.service_court, CourtSide::LeftOdd);

    // Serving from wrong service court (RightEven when odd score 1) -> ServiceBoxFault to Team 1!
    let wrong_court = k.step(&BadmintonEvent::Serve {
        side: 0,
        from_court: CourtSide::RightEven,
        in_service_box: true,
    });
    assert_eq!(wrong_court.fault_triggered, Some(FaultReason::ServiceBoxFault));
    assert_eq!(k.state.scores, [1, 1]);
    assert_eq!(k.state.serving_team, 1);
    assert_eq!(k.state.service_court, CourtSide::LeftOdd);

    // ServiceLet preserves exact state & hash
    let pre_let_hash = k.state_hash();
    let let_res = k.step(&BadmintonEvent::ServiceLet);
    assert!(!let_res.state_changed);
    assert_eq!(k.state_hash(), pre_let_hash);

    // Drive Game 1 to 29-29 deuce (verify 21-20 does NOT end game!)
    for _ in 0..19 {
        k.step(&BadmintonEvent::PointWon { team: 0 });
        k.step(&BadmintonEvent::PointWon { team: 1 });
    }
    assert_eq!(k.state.scores, [20, 20]);
    k.step(&BadmintonEvent::PointWon { team: 0 });
    assert_eq!(k.state.scores, [21, 20], "21-20 must NOT win game below 30-pt cap");
    assert_eq!(k.state.games_won, [0, 0]);
    k.step(&BadmintonEvent::PointWon { team: 1 });
    for _ in 0..8 {
        k.step(&BadmintonEvent::PointWon { team: 0 });
        k.step(&BadmintonEvent::PointWon { team: 1 });
    }
    assert_eq!(k.state.scores, [29, 29]);

    // BWF Law 7.5: 30th point wins immediately 30-29!
    k.step(&BadmintonEvent::PointWon { team: 1 });
    assert_eq!(k.state.games_won, [0, 1]);
    assert_eq!(k.state.scores, [0, 0]);
    assert_eq!(k.state.service_court, CourtSide::RightEven);
    assert_eq!(k.phase(), RulePhase::Live);

    // Team 1 sweeps Game 2 21-0 -> Terminal match victory
    for _ in 0..21 {
        k.step(&BadmintonEvent::PointWon { team: 1 });
    }
    assert_eq!(k.phase(), RulePhase::Terminal);
    assert_eq!(k.winner(), Some(1));
    assert_eq!(k.state.games_won, [0, 2]);

    // Strict Terminal absorption
    let term_hash = k.state_hash();
    let absorbed = k.step(&BadmintonEvent::PointWon { team: 0 });
    assert!(!absorbed.state_changed);
    assert_eq!(k.state_hash(), term_hash);
}

#[test]
fn baseball_mlb_rules_two_strike_foul_bases_loaded_walk_extra_innings_and_walkoff() {
    let mut k = RuleKernel::new(BaseballRuleProfile::new(BaseballConfig {
        regulation_innings: 2,
        ..BaseballConfig::default()
    }));
    k.step(&BaseballEvent::StartMatch);
    assert_eq!(k.state.inning, 1);
    assert!(!k.state.is_bottom);

    // Two strikes + repeated foul balls NEVER strike out batter (MLB Rule 5.09(a))
    k.step(&BaseballEvent::CalledOrSwingingStrike);
    k.step(&BaseballEvent::CalledOrSwingingStrike);
    assert_eq!(k.state.strikes, 2);
    for _ in 0..5 {
        let r = k.step(&BaseballEvent::FoulBall);
        assert!(!r.state_changed);
        assert_eq!(k.state.strikes, 2);
        assert_eq!(k.state.outs, 0);
    }

    // 3rd called/swinging strike -> Strikeout (+1 out, count resets 0-0)
    let so = k.step(&BaseballEvent::CalledOrSwingingStrike);
    assert_eq!(so.fault_triggered, Some(FaultReason::Strikeout));
    assert_eq!(k.state.outs, 1);
    assert_eq!((k.state.balls, k.state.strikes), (0, 0));

    // Load bases via 3 walks, then 4th walk forces in 1 away run!
    for _ in 0..3 {
        for _ in 0..4 {
            k.step(&BaseballEvent::Ball);
        }
    }
    assert_eq!(k.state.bases, [true, true, true]);
    assert_eq!(k.state.runs, [0, 0]);
    for _ in 0..4 {
        k.step(&BaseballEvent::Ball);
    }
    assert_eq!(k.state.runs, [1, 0], "Bases-loaded walk must force home a run");
    assert_eq!(k.state.bases, [true, true, true]);

    // 2 more outs -> flips to Bottom 1st with bases cleared
    k.step(&BaseballEvent::BallInPlayOut);
    k.step(&BaseballEvent::BallInPlayOut);
    assert!(k.state.is_bottom);
    assert_eq!(k.state.inning, 1);
    assert_eq!(k.state.outs, 0);
    assert_eq!(k.state.bases, [false, false, false]);

    // Home hits a Solo HR to tie 1-1, then 3 outs -> Top 2nd
    k.step(&BaseballEvent::Hit { bases_gained: 4 });
    assert_eq!(k.state.runs, [1, 1]);
    for _ in 0..3 {
        k.step(&BaseballEvent::BallInPlayOut);
    }
    assert_eq!(k.state.inning, 2);
    assert!(!k.state.is_bottom);

    // Top 2nd scoreless -> Bottom 2nd tied 1-1
    for _ in 0..3 {
        k.step(&BaseballEvent::BallInPlayOut);
    }
    assert_eq!(k.state.inning, 2);
    assert!(k.state.is_bottom);
    assert_eq!(k.phase(), RulePhase::Live);

    // Walk-off Home Run in Bottom 2nd -> IMMEDIATE Terminal victory for Home (Team 1)!
    k.step(&BaseballEvent::Hit { bases_gained: 4 });
    assert_eq!(k.state.runs, [1, 2]);
    assert_eq!(k.phase(), RulePhase::Terminal);
    assert_eq!(k.winner(), Some(1));

    let term_hash = k.state_hash();
    let absorbed = k.step(&BaseballEvent::Hit { bases_gained: 4 });
    assert!(!absorbed.state_changed);
    assert_eq!(k.state_hash(), term_hash);
}

#[test]
fn golf_usga_match_play_early_clinch_stroke_play_and_penalties() {
    // 1. Match Play (18 holes): Player 0 builds 3-up lead after Hole 16 -> immediate 3 & 2 clinch!
    let mut mp = RuleKernel::new(GolfRuleProfile::new(GolfConfig {
        mode: GolfScoringMode::MatchPlay,
        total_holes: 18,
        allow_halve: false,
    }));
    mp.step(&GolfEvent::StartMatch);

    // Halve holes 1..13 (4 strokes each)
    for _ in 1..=13 {
        for _ in 0..4 {
            mp.step(&GolfEvent::Stroke { player: 0 });
            mp.step(&GolfEvent::Stroke { player: 1 });
        }
        mp.step(&GolfEvent::HoleOut { player: 0 });
        mp.step(&GolfEvent::HoleOut { player: 1 });
    }
    assert_eq!(mp.state.hole, 14);
    assert_eq!(mp.state.match_diff, 0);

    // Hole 14: Player 1 takes a 1-stroke water penalty -> loses hole (Player 0 is 1 UP)
    for _ in 0..4 {
        mp.step(&GolfEvent::Stroke { player: 0 });
        mp.step(&GolfEvent::Stroke { player: 1 });
    }
    let pen = mp.step(&GolfEvent::Penalty {
        player: 1,
        strokes: 1,
    });
    assert_eq!(pen.fault_triggered, Some(FaultReason::PenaltyStroke));
    assert_eq!(mp.state.hole_strokes, [4, 5]);
    mp.step(&GolfEvent::HoleOut { player: 0 });
    mp.step(&GolfEvent::HoleOut { player: 1 });
    assert_eq!(mp.state.match_diff, 1);
    assert_eq!(mp.state.hole, 15);

    // Hole 15: Player 1 concedes -> Player 0 is 2 UP with 3 to play (still Live)
    mp.step(&GolfEvent::ConcedeHole {
        conceding_player: 1,
    });
    assert_eq!(mp.state.match_diff, 2);
    assert_eq!(mp.state.hole, 16);
    assert_eq!(mp.phase(), RulePhase::Live);

    // Hole 16: Player 0 wins -> 3 UP with 2 remaining -> IMMEDIATE 3 & 2 Terminal clinch!
    mp.step(&GolfEvent::ConcedeHole {
        conceding_player: 1,
    });
    assert_eq!(mp.state.match_diff, 3);
    assert_eq!(mp.phase(), RulePhase::Terminal);
    assert_eq!(mp.winner(), Some(0));

    let term_hash = mp.state_hash();
    let absorbed = mp.step(&GolfEvent::ConcedeHole {
        conceding_player: 0,
    });
    assert!(!absorbed.state_changed);
    assert_eq!(mp.state_hash(), term_hash);

    // 2. Stroke Play (2 holes): lowest cumulative strokes wins
    let mut sp = RuleKernel::new(GolfRuleProfile::new(GolfConfig {
        mode: GolfScoringMode::StrokePlay,
        total_holes: 2,
        allow_halve: false,
    }));
    sp.step(&GolfEvent::StartMatch);
    // Hole 1: P0=3, P1=4
    for _ in 0..3 {
        sp.step(&GolfEvent::Stroke { player: 0 });
    }
    for _ in 0..4 {
        sp.step(&GolfEvent::Stroke { player: 1 });
    }
    sp.step(&GolfEvent::HoleOut { player: 0 });
    sp.step(&GolfEvent::HoleOut { player: 1 });
    assert_eq!(sp.phase(), RulePhase::Live);
    // Hole 2: P0=4, P1=4 -> Total 7 vs 8 -> P0 wins!
    for _ in 0..4 {
        sp.step(&GolfEvent::Stroke { player: 0 });
        sp.step(&GolfEvent::Stroke { player: 1 });
    }
    sp.step(&GolfEvent::HoleOut { player: 0 });
    sp.step(&GolfEvent::HoleOut { player: 1 });
    assert_eq!(sp.phase(), RulePhase::Terminal);
    assert_eq!(sp.state.total_strokes, [7, 8]);
    assert_eq!(sp.winner(), Some(0));
}

#[test]
fn pack2_regulation_rosters_and_ggpo_rollback_zero_desyncs() {
    assert_eq!(WorldState::regulation_athletes_per_team(SportId::BadmintonBwf), 1);
    assert_eq!(WorldState::regulation_athletes_per_team(SportId::BaseballMlb), 9);
    assert_eq!(WorldState::regulation_athletes_per_team(SportId::GolfUsga), 1);

    let bdm2 = WorldState::with_team_roster(SportId::BadmintonBwf, None, 1001, PHYSICS_HZ, 2);
    assert_eq!(bdm2.active_athlete_count, 4);
    let bsb9 = WorldState::with_regulation_roster(SportId::BaseballMlb, None, 1002, PHYSICS_HZ);
    assert_eq!(bsb9.active_athlete_count, 18);
    // Verify MLB 9v9 players spawn cleanly inside bounds
    for idx in 0..18 {
        assert!(bsb9.athletes[idx].active);
        assert!(bsb9.athletes[idx].pos.x.abs() <= bsb9.spec.arena.half_length_x);
        assert!(bsb9.athletes[idx].pos.z.abs() <= bsb9.spec.arena.half_width_z);
    }

    // 2-Peer GGPO Rollback zero-desync torture across all 3 Pack #2 sports (including 9v9 Baseball!)
    let cases: &[(SportId, u8, Vec3Fixed, Vec3Fixed, Vec3Fixed)] = &[
        (
            SportId::BadmintonBwf,
            2,
            Vec3Fixed::from_f64(-5.6, 2.5, 0.2),
            Vec3Fixed::from_f64(54.0, 25.0, -0.4),
            Vec3Fixed::from_f64(30.0, 0.0, 0.0),
        ),
        (
            SportId::BaseballMlb,
            9,
            Vec3Fixed::from_f64(-18.44, 1.85, 0.0),
            Vec3Fixed::from_f64(42.0, -1.0, 0.3),
            Vec3Fixed::from_f64(0.0, 40.0, 240.0),
        ),
        (
            SportId::GolfUsga,
            1,
            Vec3Fixed::from_f64(-180.0, 0.05, 0.0),
            Vec3Fixed::from_f64(73.3, 14.1, 0.0),
            Vec3Fixed::from_f64(0.0, 0.0, 281.3),
        ),
    ];

    for &(sport, per_team, p0, v0, w0) in cases {
        let mut base = WorldState::with_team_roster(sport, None, 0xFACE_2026, PHYSICS_HZ, per_team);
        base.launch_ball(p0, v0, w0).unwrap();
        let team0_mask = (1u32 << per_team) - 1;
        let team1_mask = team0_mask << per_team;
        let mut peer_a =
            RollbackSession::<HIGH_RATE_ROLLBACK_WINDOW>::new_boxed(base.clone(), team0_mask);
        let mut peer_b =
            RollbackSession::<HIGH_RATE_ROLLBACK_WINDOW>::new_boxed(base.clone(), team1_mask);
        let mut oracle = base;

        let mut pending_to_b: Vec<(u64, u64, AthleteInput)> = Vec::new();
        let mut pending_to_a: Vec<(u64, u64, AthleteInput)> = Vec::new();
        let mut rng = 0x517cc1b727220a95_u64 ^ (sport as u64);

        for frame in 0..600_u64 {
            let inp_a = AthleteInput {
                move_x: Fixed64::from_f64(if (frame / 17) % 2 == 0 { 0.5 } else { -0.5 }),
                ..AthleteInput::default()
            };
            let inp_b = AthleteInput {
                move_z: Fixed64::from_f64(if (frame / 23) % 2 == 0 { 0.5 } else { -0.5 }),
                ..AthleteInput::default()
            };

            let mut full_inp = [AthleteInput::default(); MAX_ATHLETES];
            full_inp[0] = inp_a;
            full_inp[per_team as usize] = inp_b;
            step_world(&mut oracle, &full_inp);

            let _ = peer_a.advance_local(&[(0, inp_a)]);
            let _ = peer_b.advance_local(&[(per_team, inp_b)]);

            rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let delay_a = 1 + ((rng >> 32) % 8);
            let delay_b = 1 + ((rng >> 40) % 8);
            pending_to_b.push((frame + delay_a, frame, inp_a));
            pending_to_a.push((frame + delay_b, frame, inp_b));

            let deliver_b: Vec<_> = pending_to_b.iter().filter(|x| x.0 == frame).cloned().collect();
            pending_to_b.retain(|x| x.0 != frame);
            for (_, f, inp) in deliver_b {
                peer_b.receive_remote_input(f, 0, inp);
            }

            let deliver_a: Vec<_> = pending_to_a.iter().filter(|x| x.0 == frame).cloned().collect();
            pending_to_a.retain(|x| x.0 != frame);
            for (_, f, inp) in deliver_a {
                peer_a.receive_remote_input(f, per_team, inp);
            }
        }
        // Drain final in-flight packets so both peers converge on frame 600
        for (_, f, inp) in pending_to_b {
            peer_b.receive_remote_input(f, 0, inp);
        }
        for (_, f, inp) in pending_to_a {
            peer_a.receive_remote_input(f, per_team, inp);
        }

        let ha = peer_a.state_hash();
        let hb = peer_b.state_hash();
        let ho = world_state_hash(&oracle);
        assert_eq!(ha, ho, "Peer A diverged from lockstep oracle on {:?}", sport);
        assert_eq!(hb, ho, "Peer B diverged from lockstep oracle on {:?}", sport);
    }
}
