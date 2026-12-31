//! Exhaustive team-sport multi-body physics & rule integration tests (A-04):
//! 1. Athlete-athlete cylindrical collision separation, exact-overlap symmetry breaking,
//!    passive momentum exchange (`KE_post <= KE_pre`), and 11v11 dense trench stability.
//! 2. Ball possession, live dribbling (Basketball harmonic bounce, Soccer pure rolling,
//!    Football tucked carry), and teammate pass handoff / interception.
//! 3. FIFA Law 11 Soccer offside detector (own-half exemption, behind-ball exemption,
//!    second-last opponent including GK rush-out, level=onside, moment-of-pass freeze,
//!    passive offside non-involvement, and RuleKernel integration).
//! 4. NFL Rules 7 & 8 Football forward pass completion, in-bounds feet check, incomplete
//!    turf bounce, interception, tackle down-by-contact exact yardage spot, and 4-down chain.
//! 5. NBA/FIBA Basketball post-rim/backboard offensive & defensive rebound sensors (14s/24s
//!    shot clock), legal stationary screen anchor vs illegal moving screen, and front steal.
//! 6. C-ABI multi-body team telemetry & `agon_world_step_all_inputs` roundtrip.

use agon::ffi::{
    AgonAthleteInputFfi, agon_world_ball_carrier, agon_world_free, agon_world_give_possession,
    agon_world_last_team_telemetry, agon_world_new_team, agon_world_set_athlete_pose,
    agon_world_set_los_x, agon_world_soccer_offside_mask, agon_world_step_all_inputs,
};
use agon::{
    AthleteInput, BasketballConfig, BasketballEvent, BasketballRuleProfile, FaultReason, Fixed64,
    FootballConfig, FootballEvent, FootballRuleProfile, MAX_ATHLETES, RuleKernel, ShotType,
    SoccerConfig, SoccerEvent, SoccerRuleProfile, SportId, Vec3Fixed, WorldState, step_world,
    world_state_hash,
};

#[test]
fn athlete_athlete_collision_separation_passive_and_dense_pile_5v5_and_11v11() {
    // WorldState stays compact (< 4 KB) for GGPO rollback snapshots even with full team physics.
    assert!(
        core::mem::size_of::<WorldState>() < 4096,
        "WorldState exceeded 4 KB budget: {} bytes",
        core::mem::size_of::<WorldState>()
    );
    // Racket sports keep team_physics disabled for zero 1v1 latency overhead.
    assert!(!WorldState::new(SportId::TennisItf, None, 1).spec.team_physics.enabled);
    assert!(!WorldState::new(SportId::PickleballUsapa2026, None, 1).spec.team_physics.enabled);

    // 1. Head-on Basketball 5v5 collision separation + passive KE bound (`KE_post <= KE_pre`).
    let mut bball = WorldState::with_regulation_roster(SportId::BasketballNbaFiba, None, 101, 240);
    let min_dist = (bball.spec.team_physics.body_radius_m * Fixed64::TWO).to_f64();
    bball.set_athlete_pose(
        0,
        Vec3Fixed::from_f64(-0.15, 0.0, 0.0),
        Vec3Fixed::from_f64(5.0, 0.0, 0.0),
    );
    bball.set_athlete_pose(
        5,
        Vec3Fixed::from_f64(0.15, 0.0, 0.0),
        Vec3Fixed::from_f64(-5.0, 0.0, 0.0),
    );
    let ke_before = bball.athletes[0].vel.norm_sq().to_f64() + bball.athletes[5].vel.norm_sq().to_f64();
    let neutral = [AthleteInput::default(); MAX_ATHLETES];
    let obs = step_world(&mut bball, &neutral);
    let dist_after = (bball.athletes[5].pos - bball.athletes[0].pos).norm().to_f64();
    let ke_after = bball.athletes[0].vel.norm_sq().to_f64() + bball.athletes[5].vel.norm_sq().to_f64();
    assert!(obs.athlete_contacts >= 1, "Head-on contact must be recorded");
    assert!(
        dist_after >= min_dist - 1e-4,
        "Athletes must separate to >= {min_dist:.3} m, got {dist_after:.4} m"
    );
    assert!(
        ke_after <= ke_before + 1e-6,
        "Athlete collision must be passive: ke_after={ke_after:.4} > ke_before={ke_before:.4}"
    );

    // 2. Degenerate exact-same-coordinate overlap breaks symmetry cleanly with zero NaN.
    let mut exact = WorldState::with_regulation_roster(SportId::SoccerFifa, None, 102, 240);
    exact.set_athlete_pose(2, Vec3Fixed::from_f64(4.0, 0.0, -3.0), Vec3Fixed::ZERO);
    exact.set_athlete_pose(13, Vec3Fixed::from_f64(4.0, 0.0, -3.0), Vec3Fixed::ZERO);
    let obs_exact = step_world(&mut exact, &neutral);
    let d_exact = (exact.athletes[13].pos - exact.athletes[2].pos).norm().to_f64();
    assert!(obs_exact.athlete_contacts >= 1);
    assert!(d_exact.is_finite() && d_exact >= 0.71, "Exact overlap must separate cleanly, got {d_exact}");

    // 3. Dense 11v11 NFL trench pile-up (OL vs DL converging simultaneously) remains bounded & bit-exact.
    let mut nfl_a = WorldState::with_regulation_roster(SportId::FootballNfl, None, 103, 240);
    let mut nfl_b = nfl_a.clone();
    let mut ctrl = [AthleteInput::default(); MAX_ATHLETES];
    for i in 0..6 {
        ctrl[i].move_x = Fixed64::ONE; // OL surges into +x
    }
    for j in 11..15 {
        ctrl[j].move_x = Fixed64::NEG_ONE; // DL surges into -x
    }
    let mut total_contacts = 0u32;
    for _ in 0..160 {
        let oa = step_world(&mut nfl_a, &ctrl);
        let ob = step_world(&mut nfl_b, &ctrl);
        assert_eq!(oa, ob);
        total_contacts += oa.athlete_contacts as u32;
    }
    assert!(total_contacts > 20, "NFL trench clash must resolve sustained multi-body contacts (got {total_contacts})");
    assert_eq!(world_state_hash(&nfl_a), world_state_hash(&nfl_b));
    for i in 0..22 {
        let p = nfl_a.athletes[i].pos.to_f64_array();
        assert!(p.iter().all(|c| c.is_finite()));
    }
}

#[test]
fn ball_possession_dribbling_and_pass_handoff_basketball_and_soccer() {
    // 1. Basketball 5v5: PG dribbles (live vertical bounce) -> chest pass to SG -> clean catch!
    let mut bball = WorldState::with_regulation_roster(SportId::BasketballNbaFiba, None, 201, 240);
    bball.set_athlete_pose(0, Vec3Fixed::from_f64(-2.0, 0.0, 0.0), Vec3Fixed::ZERO);
    bball.set_athlete_pose(1, Vec3Fixed::from_f64(-2.0, 0.0, 4.2), Vec3Fixed::ZERO);
    // Keep defenders away from the passing lane.
    for d in 5..10 {
        bball.set_athlete_pose(d, Vec3Fixed::from_f64(8.0, 0.0, (d as f64 - 7.0) * 1.5), Vec3Fixed::ZERO);
    }
    assert!(bball.give_ball_possession(0));
    assert_eq!(bball.ball.carrier_id, 0);

    let mut ctrl = [AthleteInput::default(); MAX_ATHLETES];
    ctrl[0].move_x = Fixed64::from_f64(0.5);
    let mut min_y = f64::INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for _ in 0..120 {
        let obs = step_world(&mut bball, &ctrl);
        assert_eq!(obs.ball_carrier_id, 0);
        min_y = min_y.min(bball.ball.pos.y.to_f64());
        max_y = max_y.max(bball.ball.pos.y.to_f64());
    }
    assert!(
        min_y < 0.25 && max_y > 0.80,
        "Basketball dribble must bounce live between floor and hip (min={min_y:.3}, max={max_y:.3})"
    );

    // PG passes along +Z to teammate SG (id=1).
    let to_sg = bball.athletes[1].pos - bball.athletes[0].pos;
    ctrl[0] = AthleteInput {
        aim_x: to_sg.x,
        aim_z: to_sg.z,
        shot_type: ShotType::Pass,
        strike_pressed: true,
        ..AthleteInput::default()
    };
    let rel_obs = step_world(&mut bball, &ctrl);
    assert_eq!(rel_obs.pass_released_by, 0);
    assert_eq!(bball.ball.carrier_id, u8::MAX);
    ctrl[0] = AthleteInput::default();

    let mut completed = false;
    let mut receiver = u8::MAX;
    for _ in 0..180 {
        let obs = step_world(&mut bball, &ctrl);
        if obs.pass_completed {
            completed = true;
            receiver = obs.pass_receiver_id;
            break;
        }
    }
    assert!(completed, "Basketball chest pass to open SG must complete cleanly");
    assert_eq!(receiver, 1);
    assert_eq!(bball.ball.carrier_id, 1);

    // 2. Soccer 11v11: Pure-rolling turf dribble + opponent tackle dispossession on an open flank!
    let mut soccer = WorldState::with_regulation_roster(SportId::SoccerFifa, None, 202, 240);
    // Keep other players clear of the z = 12m flank lane so #7 and #16 engage cleanly 1v1.
    for i in 0..22 {
        if i != 7 && i != 16 {
            let p = soccer.athletes[i].pos;
            if (p.z - Fixed64::from_f64(12.0)).abs() < Fixed64::from_f64(4.0) {
                soccer.set_athlete_pose(i as u8, Vec3Fixed::new(p.x, Fixed64::ZERO, Fixed64::from_f64(-15.0)), Vec3Fixed::ZERO);
            }
        }
    }
    soccer.set_athlete_pose(7, Vec3Fixed::from_f64(-5.0, 0.0, 12.0), Vec3Fixed::ZERO);
    soccer.set_athlete_pose(16, Vec3Fixed::from_f64(-1.5, 0.0, 12.0), Vec3Fixed::ZERO);
    assert!(soccer.give_ball_possession(7));

    let mut s_ctrl = [AthleteInput::default(); MAX_ATHLETES];
    s_ctrl[7].move_x = Fixed64::ONE; // Dribble forward (+x)
    for _ in 0..30 {
        step_world(&mut soccer, &s_ctrl);
    }
    let r = soccer.spec.ball.radius_m.to_f64();
    assert!((soccer.ball.pos.y.to_f64() - r).abs() < 1e-4, "Soccer dribble stays on turf at y=r");
    // Pure rolling contact: omega.z == -vx / r
    let expected_wz = -soccer.ball.vel.x.to_f64() / r;
    assert!(
        (soccer.ball.omega.z.to_f64() - expected_wz).abs() < 0.5,
        "Soccer dribble must satisfy rolling omega.z={expected_wz:.2}, got {:.2}",
        soccer.ball.omega.z.to_f64()
    );

    // Defender #16 closes in and executes a timed standing/slide tackle -> dispossesses carrier #7!
    s_ctrl[16].move_x = Fixed64::NEG_ONE;
    let mut tackled = false;
    for _ in 0..180 {
        let gap = (soccer.athletes[16].pos.x - soccer.athletes[7].pos.x).abs().to_f64();
        s_ctrl[16].dive_pressed = gap <= 1.6;
        let obs = step_world(&mut soccer, &s_ctrl);
        if obs.tackle_contact {
            assert_eq!(obs.tackler_id, 16);
            assert_eq!(obs.tackled_id, 7);
            assert_eq!(soccer.ball.carrier_id, 16);
            assert!(soccer.athletes[7].recovery_timer > Fixed64::ZERO);
            tackled = true;
            break;
        }
    }
    assert!(tackled, "Soccer defender tackle must dispossess dribbler cleanly");
}

#[test]
fn soccer_fifa_law11_offside_detector_all_clauses_and_moment_of_pass_snapshot() {
    let mut w = WorldState::with_regulation_roster(SportId::SoccerFifa, None, 301, 240);
    // Team 1 default GK is at +49.0m, deepest CBs (#13, #14) at +36.5m -> 2nd-last defender = +36.5m.
    assert!((w.soccer_second_last_defender_x(0).to_f64() - 36.5).abs() < 1e-4);

    // Clause 1: Own-half exemption (even if all opponents somehow move behind x=0).
    w.set_athlete_pose(7, Vec3Fixed::from_f64(-15.0, 0.0, 0.0), Vec3Fixed::ZERO);
    w.give_ball_possession(7);
    w.set_athlete_pose(9, Vec3Fixed::from_f64(-2.0, 0.0, 0.0), Vec3Fixed::ZERO);
    for d in 11..22 {
        w.set_athlete_pose(d, Vec3Fixed::from_f64(-20.0 - (d as f64 - 11.0), 0.0, 0.0), Vec3Fixed::ZERO);
    }
    assert!(
        !w.is_athlete_in_offside_position(9, 0, 7),
        "FIFA Law 11: attacker in own half (x <= 0) is NEVER offside"
    );

    // Reset standard 11v11 shape (Team 1 GK=+49, CB=+36.5).
    let mut w = WorldState::with_regulation_roster(SportId::SoccerFifa, None, 302, 240);
    // Clause 2: Behind-or-level-with-ball exemption (ball at +42m, attacker at +40m > +36.5m CB -> ONSIDE!).
    w.set_athlete_pose(7, Vec3Fixed::from_f64(42.0, 0.0, -5.0), Vec3Fixed::ZERO);
    w.give_ball_possession(7);
    w.set_athlete_pose(9, Vec3Fixed::from_f64(40.0, 0.0, 5.0), Vec3Fixed::ZERO);
    assert!(
        !w.is_athlete_in_offside_position(9, 0, 7),
        "FIFA Law 11: attacker behind the ball is NEVER offside even past 2nd-last defender"
    );

    // Clause 3: Level with 2nd-last opponent is ONSIDE; strictly ahead is OFFSIDE!
    w.set_athlete_pose(7, Vec3Fixed::from_f64(20.0, 0.0, 0.0), Vec3Fixed::ZERO);
    w.give_ball_possession(7);
    w.set_athlete_pose(9, Vec3Fixed::from_f64(36.5, 0.0, 0.0), Vec3Fixed::ZERO);
    assert!(!w.is_athlete_in_offside_position(9, 0, 7), "Level with 2nd-last defender is ONSIDE");
    w.set_athlete_pose(9, Vec3Fixed::from_f64(36.6, 0.0, 0.0), Vec3Fixed::ZERO);
    assert!(w.is_athlete_in_offside_position(9, 0, 7), "Strictly past 2nd-last defender is OFFSIDE");

    // Dynamic GK rush-out: GK (#11) rushes to +20m, leaving two outfield defenders at +36.5m & +35.0m.
    // 2nd-last opponent is now +36.5m (since two CBs are at +36.5m). Move CB #14 to +38.0m -> 2nd-last = +36.5m,
    // move CB #13 to +34.0m -> 2nd-last = +35.0m (LB/RB at +35.0m)!
    w.set_athlete_pose(11, Vec3Fixed::from_f64(20.0, 0.0, 0.0), Vec3Fixed::ZERO);
    w.set_athlete_pose(13, Vec3Fixed::from_f64(34.0, 0.0, -8.5), Vec3Fixed::ZERO);
    w.set_athlete_pose(14, Vec3Fixed::from_f64(38.0, 0.0, 8.5), Vec3Fixed::ZERO);
    assert!((w.soccer_second_last_defender_x(0).to_f64() - 35.0).abs() < 1e-4);

    // Clause 4: Moment-of-pass freeze (OFFSIDE striker drops back onside AFTER release -> STILL OFFSIDE!).
    let mut w_off = WorldState::with_regulation_roster(SportId::SoccerFifa, None, 303, 240);
    // Clear midfield/defenders out of z=0 pass lane.
    for d in 11..22 {
        let p = w_off.athletes[d].pos;
        if p.z.abs() < Fixed64::from_f64(3.0) && p.x < Fixed64::from_f64(45.0) {
            w_off.set_athlete_pose(d as u8, Vec3Fixed::new(p.x, Fixed64::ZERO, Fixed64::from_f64(12.0)), Vec3Fixed::ZERO);
        }
    }
    w_off.set_athlete_pose(7, Vec3Fixed::from_f64(28.0, 0.0, 0.0), Vec3Fixed::ZERO);
    w_off.give_ball_possession(7);
    // Striker #9 starts OFFSIDE at +39.0m (ahead of +36.5m 2nd-last defender).
    w_off.set_athlete_pose(9, Vec3Fixed::from_f64(39.0, 0.0, 0.0), Vec3Fixed::ZERO);

    let mut ctrl = [AthleteInput::default(); MAX_ATHLETES];
    ctrl[7] = AthleteInput {
        aim_x: Fixed64::ONE,
        aim_z: Fixed64::ZERO,
        shot_type: ShotType::Pass,
        strike_pressed: true,
        ..AthleteInput::default()
    };
    let rel = step_world(&mut w_off, &ctrl);
    assert_eq!(rel.pass_released_by, 7);
    assert_ne!(w_off.offside_snapshot_mask & (1u32 << 9), 0, "Moment-of-pass must flag #9 offside");
    ctrl[7] = AthleteInput::default();
    // Striker #9 drops back into an onside x (< 36.5m) to meet the ball -> MUST STILL TRIGGER OFFSIDE!
    ctrl[9].move_x = Fixed64::NEG_ONE;

    let mut rules = RuleKernel::new(SoccerRuleProfile::new(SoccerConfig::default()));
    rules.step(&SoccerEvent::StartMatch);
    let mut offside_triggered = false;
    for _ in 0..300 {
        let obs = step_world(&mut w_off, &ctrl);
        if obs.offside_detected {
            assert_eq!(obs.offside_athlete_id, 9);
            assert_eq!(obs.offside_team, 0);
            let res = rules.step(&SoccerEvent::Offside {
                offending_team: obs.offside_team,
            });
            assert_eq!(res.fault_triggered, Some(FaultReason::Offside));
            assert_eq!(rules.state.possession_team, 1);
            offside_triggered = true;
            break;
        }
    }
    assert!(offside_triggered, "Offside striker dropping back to touch pass must trigger FIFA Law 11 offside");

    // Clause 5: Passive offside (striker #9 offside, but ONSIDE winger #8 receives pass -> NO OFFSIDE!).
    let mut w_pass = WorldState::with_regulation_roster(SportId::SoccerFifa, None, 304, 240);
    w_pass.set_athlete_pose(7, Vec3Fixed::from_f64(25.0, 0.0, -10.0), Vec3Fixed::ZERO);
    w_pass.give_ball_possession(7);
    w_pass.set_athlete_pose(9, Vec3Fixed::from_f64(41.0, 0.0, 15.0), Vec3Fixed::ZERO); // passive offside!
    w_pass.set_athlete_pose(8, Vec3Fixed::from_f64(34.0, 0.0, -10.0), Vec3Fixed::ZERO); // ONSIDE!
    for d in 11..22 {
        let p = w_pass.athletes[d].pos;
        if (p.z + Fixed64::from_f64(10.0)).abs() < Fixed64::from_f64(4.0) && p.x < Fixed64::from_f64(36.0) {
            w_pass.set_athlete_pose(d as u8, Vec3Fixed::new(p.x, Fixed64::ZERO, Fixed64::from_f64(10.0)), Vec3Fixed::ZERO);
        }
    }
    let mut p_ctrl = [AthleteInput::default(); MAX_ATHLETES];
    p_ctrl[7] = AthleteInput {
        aim_x: Fixed64::ONE,
        aim_z: Fixed64::ZERO,
        shot_type: ShotType::Pass,
        strike_pressed: true,
        ..AthleteInput::default()
    };
    step_world(&mut w_pass, &p_ctrl);
    assert_ne!(w_pass.offside_snapshot_mask & (1u32 << 9), 0);
    assert_eq!(w_pass.offside_snapshot_mask & (1u32 << 8), 0);
    p_ctrl[7] = AthleteInput::default();
    // Winger #8 sprints past the +36.5m line AFTER pass release -> timed run is ONSIDE!
    p_ctrl[8].move_x = Fixed64::ONE;
    let mut legal_completion = false;
    for _ in 0..240 {
        let obs = step_world(&mut w_pass, &p_ctrl);
        assert!(!obs.offside_detected, "Onside timed run must NOT trigger offside");
        if obs.pass_completed {
            assert_eq!(obs.pass_receiver_id, 8);
            legal_completion = true;
            break;
        }
    }
    assert!(legal_completion, "Onside timed run while teammate is passively offside must complete cleanly");

    // Clause 6: Mirrored Team 1 attacking -x symmetry.
    let mut w_mir = WorldState::with_regulation_roster(SportId::SoccerFifa, None, 305, 240);
    w_mir.set_athlete_pose(18, Vec3Fixed::from_f64(-20.0, 0.0, 0.0), Vec3Fixed::ZERO);
    w_mir.give_ball_possession(18);
    w_mir.set_athlete_pose(20, Vec3Fixed::from_f64(-36.5, 0.0, 0.0), Vec3Fixed::ZERO);
    assert!(!w_mir.is_athlete_in_offside_position(20, 1, 18), "Team 1 level with -36.5m CB is ONSIDE");
    w_mir.set_athlete_pose(20, Vec3Fixed::from_f64(-37.0, 0.0, 0.0), Vec3Fixed::ZERO);
    assert!(w_mir.is_athlete_in_offside_position(20, 1, 18), "Team 1 past -36.5m CB is OFFSIDE");
}

#[test]
fn football_nfl_pass_completion_incomplete_interception_and_tackle_contact() {
    // 1. Forward pass completion -> YAC run -> DB tackle down-by-contact -> 1st down in RuleKernel!
    let mut w = WorldState::with_regulation_roster(SportId::FootballNfl, None, 401, 240);
    w.set_line_of_scrimmage_x(Fixed64::ZERO);
    // Clear non-involved players out of the WR-L seam (z = -12m) while keeping 11v11 active.
    for i in 0..22 {
        if i != 6 && i != 8 && i != 18 {
            let side_x = if i < 11 { -1.5 } else { 2.0 };
            w.set_athlete_pose(i as u8, Vec3Fixed::from_f64(side_x, 0.0, 10.0 + (i as f64 % 5.0) * 1.5), Vec3Fixed::ZERO);
        }
    }
    w.set_athlete_pose(6, Vec3Fixed::from_f64(-4.0, 0.0, -12.0), Vec3Fixed::ZERO); // QB
    w.set_athlete_pose(8, Vec3Fixed::from_f64(14.0, 0.0, -12.0), Vec3Fixed::ZERO); // WR (~15 yd past LOS)
    w.set_athlete_pose(18, Vec3Fixed::from_f64(19.5, 0.0, -12.0), Vec3Fixed::ZERO); // CB closing for tackle
    assert!(w.give_ball_possession(6));

    // QB releases spiral forward pass aimed directly at WR #8.
    assert!(w.release_pass(
        6,
        Vec3Fixed::UNIT_X,
        Fixed64::from_f64(22.0),
        Fixed64::from_f64(4.4),
        Vec3Fixed::from_f64(58.0, 0.0, 0.0),
    ));

    let mut ctrl = [AthleteInput::default(); MAX_ATHLETES];
    let mut caught = false;
    for _ in 0..300 {
        let obs = step_world(&mut w, &ctrl);
        assert!(!obs.pass_incomplete, "Clean air pass must not bounce incomplete");
        if obs.pass_completed {
            assert_eq!(obs.pass_receiver_id, 8);
            assert_eq!(w.ball.carrier_id, 8);
            caught = true;
            break;
        }
    }
    assert!(caught, "NFL forward pass must complete in air to in-bounds WR #8");

    // WR runs after catch (+x), CB #18 charges in (-x) and makes tackle contact!
    ctrl[8].move_x = Fixed64::ONE;
    ctrl[18].move_x = Fixed64::NEG_ONE;
    ctrl[18].dive_pressed = true;
    let mut tackle_spot = Fixed64::ZERO;
    let mut tackled = false;
    for _ in 0..240 {
        let obs = step_world(&mut w, &ctrl);
        if obs.tackle_contact {
            assert_eq!(obs.tackler_id, 18);
            assert_eq!(obs.tackled_id, 8);
            assert_eq!(w.ball.carrier_id, u8::MAX, "Tackled NFL carrier ends play cleanly");
            assert!(w.athletes[8].recovery_timer > Fixed64::ZERO);
            tackle_spot = obs.tackle_spot_x;
            tackled = true;
            break;
        }
    }
    assert!(tackled, "CB #18 must record tackle contact on WR #8");
    let yards_x10 = FootballRuleProfile::yards_tenths_from_x_delta(0, w.line_of_scrimmage_x, tackle_spot);
    assert!(yards_x10 >= 140, "14m+ completion + YAC must gain >= 14 yards (got {yards_x10}/10 yd)");

    // Feed exact tackle spot into NFL RuleKernel -> automatic 1st & 10!
    let mut nfl_rules = RuleKernel::new(FootballRuleProfile::new(FootballConfig::default()));
    nfl_rules.step(&FootballEvent::StartGame);
    nfl_rules.step(&FootballEvent::PlayEnd {
        yards_gained_x10: yards_x10,
        turnover_fumble_or_int: false,
    });
    assert_eq!(nfl_rules.state.down, 1);
    assert_eq!(nfl_rules.state.possession, 0);

    // 2. Incomplete pass: ball hits turf before any receiver arrives -> pass_incomplete!
    let mut w_inc = WorldState::with_regulation_roster(SportId::FootballNfl, None, 402, 240);
    for i in 0..22 {
        if i != 6 {
            w_inc.set_athlete_pose(i, Vec3Fixed::from_f64(-20.0, 0.0, 20.0), Vec3Fixed::ZERO);
        }
    }
    w_inc.set_athlete_pose(6, Vec3Fixed::from_f64(-4.0, 0.0, 0.0), Vec3Fixed::ZERO);
    assert!(w_inc.release_pass(
        6,
        Vec3Fixed::UNIT_X,
        Fixed64::from_f64(18.0),
        Fixed64::from_f64(2.0),
        Vec3Fixed::from_f64(50.0, 0.0, 0.0),
    ));
    let neutral = [AthleteInput::default(); MAX_ATHLETES];
    let mut saw_incomplete = false;
    for _ in 0..240 {
        let obs = step_world(&mut w_inc, &neutral);
        if obs.pass_incomplete {
            saw_incomplete = true;
            break;
        }
    }
    assert!(saw_incomplete, "Forward pass hitting turf must emit pass_incomplete");
    // 4 consecutive incomplete passes -> Turnover on downs!
    let mut r_inc = RuleKernel::new(FootballRuleProfile::new(FootballConfig::default()));
    r_inc.step(&FootballEvent::StartGame);
    for expected_down in [2u8, 3, 4] {
        let res = r_inc.step(&FootballEvent::IncompletePass);
        assert_eq!(res.fault_triggered, Some(FaultReason::IncompletePass));
        assert_eq!(r_inc.state.down, expected_down);
    }
    let tod = r_inc.step(&FootballEvent::IncompletePass);
    assert_eq!(tod.fault_triggered, Some(FaultReason::TurnoverOnDowns));
    assert_eq!(r_inc.state.possession, 1);
    assert_eq!(r_inc.state.down, 1);

    // 3. Out-of-bounds WR catch ruled incomplete (NFL Rule 8 §1.3).
    let mut w_oob = WorldState::with_regulation_roster(SportId::FootballNfl, None, 403, 240);
    for i in 0..22 {
        if i != 6 && i != 8 {
            w_oob.set_athlete_pose(i, Vec3Fixed::from_f64(-20.0, 0.0, -20.0), Vec3Fixed::ZERO);
        }
    }
    w_oob.set_athlete_pose(6, Vec3Fixed::from_f64(0.0, 0.0, 18.0), Vec3Fixed::ZERO);
    // Place WR #8 outside sideline (half_width_z = 24.38m -> z = 25.5m is OUT OF BOUNDS!).
    w_oob.set_athlete_pose(8, Vec3Fixed::from_f64(0.0, 0.0, 25.5), Vec3Fixed::ZERO);
    assert!(w_oob.release_pass(
        6,
        Vec3Fixed::UNIT_Z,
        Fixed64::from_f64(18.0),
        Fixed64::from_f64(2.2),
        Vec3Fixed::from_f64(0.0, 0.0, 50.0),
    ));
    let mut oob_incomplete = false;
    for _ in 0..180 {
        let obs = step_world(&mut w_oob, &neutral);
        assert!(!obs.pass_completed, "Out-of-bounds catch must NOT register as completion");
        if obs.pass_incomplete {
            oob_incomplete = true;
            break;
        }
    }
    assert!(oob_incomplete, "Out-of-bounds catch must emit pass_incomplete");

    // 4. Defensive interception in air!
    let mut w_int = WorldState::with_regulation_roster(SportId::FootballNfl, None, 404, 240);
    for i in 0..22 {
        if i != 6 && i != 18 {
            w_int.set_athlete_pose(i, Vec3Fixed::from_f64(-20.0, 0.0, 20.0), Vec3Fixed::ZERO);
        }
    }
    w_int.set_athlete_pose(6, Vec3Fixed::from_f64(-4.0, 0.0, 0.0), Vec3Fixed::ZERO);
    w_int.set_athlete_pose(18, Vec3Fixed::from_f64(10.0, 0.0, 0.0), Vec3Fixed::ZERO); // DB in lane
    assert!(w_int.release_pass(
        6,
        Vec3Fixed::UNIT_X,
        Fixed64::from_f64(20.0),
        Fixed64::from_f64(3.2),
        Vec3Fixed::from_f64(55.0, 0.0, 0.0),
    ));
    let mut intercepted = false;
    for _ in 0..240 {
        let obs = step_world(&mut w_int, &neutral);
        if obs.pass_intercepted {
            assert_eq!(obs.pass_receiver_id, 18);
            assert_eq!(w_int.ball.carrier_id, 18);
            intercepted = true;
            break;
        }
    }
    assert!(intercepted, "DB stepping into pass lane in air must record pass_intercepted");
}

#[test]
fn basketball_nba_fiba_rebounds_and_legal_vs_illegal_screens() {
    let neutral = [AthleteInput::default(); MAX_ATHLETES];

    // 1. Offensive rebound off rim miss -> shot clock resets from 5s to 14s (NBA/FIBA rule)!
    let mut w_oreb = WorldState::with_regulation_roster(SportId::BasketballNbaFiba, None, 501, 240);
    for i in 0..10 {
        w_oreb.set_athlete_pose(i, Vec3Fixed::from_f64(-8.0, 0.0, (i as f64 - 4.5) * 1.1), Vec3Fixed::ZERO);
    }
    // Team 0 shooter launches a front-iron brick that clangs off the rim back toward the paint (does NOT score).
    // Front rim center is at (12.5214, 3.048, 0.0) with effective radius r_ball + r_tube = 0.1313m.
    let miss_pos = Vec3Fixed::from_f64(12.38, 3.30, 0.0);
    let miss_vel = Vec3Fixed::from_f64(1.0, -2.5, 0.0);
    let miss_omega = Vec3Fixed::from_f64(0.0, 0.0, -25.0);
    w_oreb.launch_ball(miss_pos, miss_vel, miss_omega).unwrap();
    w_oreb.last_shooter_team = 0;

    // Step until rim/backboard impact and track rebound landing zone, confirming it missed.
    let mut probe = w_oreb.clone();
    let mut hit_rim_or_board = false;
    let mut found_landing = false;
    let mut landing_pos = Vec3Fixed::ZERO;
    for _ in 0..360 {
        let o = step_world(&mut probe, &neutral);
        assert_eq!(o.scored_side, 0, "Missed rim brick must not drop in as a made basket");
        if o.hit_rim || o.hit_backboard {
            hit_rim_or_board = true;
        }
        if hit_rim_or_board && probe.ball.pos.y < Fixed64::from_f64(2.4) {
            landing_pos = probe.ball.pos;
            found_landing = true;
            break;
        }
    }
    assert!(
        hit_rim_or_board && found_landing,
        "Test shot must clang off rim/backboard and descend (hit={hit_rim_or_board}, landing={found_landing}, pos={:?})",
        probe.ball.pos.to_f64_array()
    );

    // Place Team 0 PF (#3) under the rim bounce -> offensive rebound!
    w_oreb.set_athlete_pose(3, Vec3Fixed::new(landing_pos.x, Fixed64::ZERO, landing_pos.z), Vec3Fixed::ZERO);
    let mut saw_oreb = false;
    for _ in 0..240 {
        let obs = step_world(&mut w_oreb, &neutral);
        if obs.rebound_offensive {
            assert_eq!(obs.rebound_athlete_id, 3);
            assert!(!obs.rebound_defensive);
            assert_eq!(w_oreb.ball.carrier_id, 3);
            saw_oreb = true;
            break;
        }
    }
    assert!(saw_oreb, "Team 0 securing own team's rim miss must emit rebound_offensive");

    // Verify RuleKernel 14s offensive rebound reset!
    let mut bb_rules = RuleKernel::new(BasketballRuleProfile::new(BasketballConfig::default()));
    bb_rules.step(&BasketballEvent::StartGame);
    bb_rules.step(&BasketballEvent::TickClock { dt_ms: 19_000 }); // 5s left on shot clock
    assert_eq!(bb_rules.state.shot_clock_ms, 5_000);
    bb_rules.step(&BasketballEvent::OffensiveRebound);
    assert_eq!(bb_rules.state.shot_clock_ms, 14_000);
    assert_eq!(bb_rules.state.possession, 0);

    // 2. Defensive rebound off rim miss -> possession flips to Team 1 & 24s reset!
    let mut w_dreb = WorldState::with_regulation_roster(SportId::BasketballNbaFiba, None, 501, 240);
    for i in 0..10 {
        w_dreb.set_athlete_pose(i, Vec3Fixed::from_f64(-8.0, 0.0, (i as f64 - 4.5) * 1.1), Vec3Fixed::ZERO);
    }
    w_dreb.launch_ball(miss_pos, miss_vel, miss_omega).unwrap();
    w_dreb.last_shooter_team = 0;
    // Place Team 1 Center (#9) in the rebound pocket!
    w_dreb.set_athlete_pose(9, Vec3Fixed::new(landing_pos.x, Fixed64::ZERO, landing_pos.z), Vec3Fixed::ZERO);
    let mut saw_dreb = false;
    for _ in 0..200 {
        let obs = step_world(&mut w_dreb, &neutral);
        if obs.rebound_defensive {
            assert_eq!(obs.rebound_athlete_id, 9);
            assert!(!obs.rebound_offensive);
            assert_eq!(w_dreb.ball.carrier_id, 9);
            saw_dreb = true;
            break;
        }
    }
    assert!(saw_dreb, "Team 1 securing Team 0's rim miss must emit rebound_defensive");
    bb_rules.step(&BasketballEvent::DefensiveRebound);
    assert_eq!(bb_rules.state.possession, 1);
    assert_eq!(bb_rules.state.shot_clock_ms, 24_000);

    // 3. Legal stationary screen vs Illegal moving screen!
    let mut w_scr = WorldState::with_regulation_roster(SportId::BasketballNbaFiba, None, 502, 240);
    w_scr.set_athlete_pose(0, Vec3Fixed::from_f64(-4.0, 0.0, 2.0), Vec3Fixed::ZERO); // PG carrier
    assert!(w_scr.give_ball_possession(0));
    // Team 0 Center (#4) plants stationary screen at (0.0, 0.0); Team 1 Defender (#5) runs into him!
    w_scr.set_athlete_pose(4, Vec3Fixed::from_f64(0.0, 0.0, 0.0), Vec3Fixed::ZERO);
    w_scr.set_athlete_pose(5, Vec3Fixed::from_f64(0.30, 0.0, 0.0), Vec3Fixed::from_f64(-4.0, 0.0, 0.0));
    let x4_before = w_scr.athletes[4].pos.x.to_f64();
    let x5_before = w_scr.athletes[5].pos.x.to_f64();
    let obs_legal = step_world(&mut w_scr, &neutral);
    assert!(obs_legal.screen_contact, "Stationary pick must emit screen_contact");
    assert!(obs_legal.screen_legal, "Stationary screener (v=0) must be classified LEGAL");
    assert_eq!(obs_legal.screener_id, 4);
    assert_eq!(obs_legal.screened_id, 5);
    // Anchored inertia check: chasing defender gets displaced more than planted screener!
    let disp_screener = (w_scr.athletes[4].pos.x.to_f64() - x4_before).abs();
    let disp_defender = (w_scr.athletes[5].pos.x.to_f64() - x5_before).abs();
    assert!(
        disp_defender > disp_screener * 2.0,
        "Planted legal screener must hold anchor (disp_def={disp_defender:.3} > 2*disp_scr={disp_screener:.3})"
    );

    // Illegal moving screen: Center (#4) slides into Defender (#5) at 3.2 m/s (> 0.45 m/s limit)!
    w_scr.set_athlete_pose(4, Vec3Fixed::from_f64(0.0, 0.0, 0.0), Vec3Fixed::from_f64(3.2, 0.0, 0.0));
    w_scr.set_athlete_pose(5, Vec3Fixed::from_f64(0.30, 0.0, 0.0), Vec3Fixed::ZERO);
    let obs_illegal = step_world(&mut w_scr, &neutral);
    assert!(obs_illegal.screen_contact);
    assert!(!obs_illegal.screen_legal, "Moving screener (3.2 m/s) must be flagged ILLEGAL screen");
    assert_eq!(obs_illegal.screener_id, 4);
    let scr_res = bb_rules.step(&BasketballEvent::IllegalScreen);
    assert_eq!(scr_res.fault_triggered, Some(FaultReason::IllegalScreen));
    assert_eq!(bb_rules.state.possession, 0);
    assert_eq!(bb_rules.state.shot_clock_ms, 24_000);

    // 4. Basketball active front steal (defender reaches in front of dribbler's pocket -> turnover).
    let mut w_stl = WorldState::with_regulation_roster(SportId::BasketballNbaFiba, None, 503, 240);
    w_stl.set_athlete_pose(0, Vec3Fixed::from_f64(-2.0, 0.0, 0.0), Vec3Fixed::ZERO);
    w_stl.athletes[0].facing = Vec3Fixed::UNIT_X;
    assert!(w_stl.give_ball_possession(0));
    w_stl.set_athlete_pose(5, Vec3Fixed::from_f64(-1.1, 0.0, 0.0), Vec3Fixed::ZERO);
    let mut stl_ctrl = [AthleteInput::default(); MAX_ATHLETES];
    stl_ctrl[5].strike_pressed = true;
    let obs_stl = step_world(&mut w_stl, &stl_ctrl);
    assert!(obs_stl.tackle_contact, "Active front reach-in steal must register tackle_contact");
    assert_eq!(obs_stl.tackler_id, 5);
    assert_eq!(obs_stl.tackled_id, 0);
    assert_eq!(w_stl.ball.carrier_id, 5);
}

#[test]
fn c_abi_team_physics_roundtrip_and_step_all_inputs() {
    let h = agon_world_new_team(SportId::SoccerFifa as u8, 255, 601, 240, 11);
    assert!(!h.is_null());
    agon_world_set_los_x(h, 0.0);
    assert_eq!(agon_world_set_athlete_pose(h, 7, 15.0, 0.0, 0.0, 0.0), 1);
    assert_eq!(agon_world_give_possession(h, 7), 1);
    assert_eq!(agon_world_ball_carrier(h), 7);
    assert_eq!(agon_world_set_athlete_pose(h, 9, 40.0, 0.0, 0.0, 0.0), 1);

    let mask = agon_world_soccer_offside_mask(h, 0, 7);
    assert_ne!(mask & (1u32 << 9), 0, "C-ABI offside mask must flag #9");

    let mut inputs = [AgonAthleteInputFfi::default(); MAX_ATHLETES];
    inputs[7].aim_x = 1.0;
    inputs[7].shot_type = ShotType::Pass as u8;
    inputs[7].strike_pressed = 1;
    let summary = agon_world_step_all_inputs(h, inputs.as_ptr(), 22, 1);
    assert_eq!(summary.tick, 1);
    let tel = agon_world_last_team_telemetry(h);
    assert_eq!(tel.pass_released_by, 7);
    assert_eq!(tel.ball_carrier_id, u8::MAX);
    assert!((tel.offside_line_team0_x - 36.5).abs() < 0.05);

    agon_world_free(h);
}
