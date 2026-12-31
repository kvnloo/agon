//! Verification tests for A-02:
//! - ITF Tennis diagonal service boxes (deuce/ad parity), 1st/2nd serve faults, double fault,
//!   and Rule 22 service let preservation.
//! - USAPA 2026 §9.A / §9.B / §9.C Pickleball Non-Volley Zone foot-circle collider, kinematic
//!   momentum stopping-distance projection, and post-volley momentum carry-in fault rules.

use agon::{
    CourtSide, FaultReason, Fixed64, Pickleball2026Config, Pickleball2026Event,
    Pickleball2026RuleProfile, PlayerId, RuleKernel, SportId, TennisConfig, TennisEvent,
    TennisRuleProfile, TennisServeOutcome, Vec3Fixed, WorldState,
};

#[test]
fn tennis_itf_diagonal_service_boxes_lines_in_and_wrong_box_fault() {
    // Team 0 serving from deuce (-x, +z) targets (+x in [0, 6.40], z in [-4.115, 0]).
    assert_eq!(
        TennisRuleProfile::classify_serve_landing(
            0,
            CourtSide::RightEven,
            Fixed64::from_f64(5.8),
            Fixed64::from_f64(-2.1),
            false,
            false
        ),
        TennisServeOutcome::ValidInBox
    );
    // Exact service line + center T line are IN (ITF ball contact tolerance).
    assert_eq!(
        TennisRuleProfile::classify_serve_landing(
            0,
            CourtSide::RightEven,
            Fixed64::from_f64(6.42),
            Fixed64::from_f64(0.01),
            false,
            false
        ),
        TennisServeOutcome::ValidInBox
    );
    // Long past service line -> FaultOutOfBox.
    assert_eq!(
        TennisRuleProfile::classify_serve_landing(
            0,
            CourtSide::RightEven,
            Fixed64::from_f64(6.60),
            Fixed64::from_f64(-2.0),
            false,
            false
        ),
        TennisServeOutcome::FaultOutOfBox
    );
    // Landed in Ad box (+z) on a Deuce serve -> FaultOutOfBox!
    assert_eq!(
        TennisRuleProfile::classify_serve_landing(
            0,
            CourtSide::RightEven,
            Fixed64::from_f64(4.5),
            Fixed64::from_f64(1.8),
            false,
            false
        ),
        TennisServeOutcome::FaultOutOfBox
    );
    // Net-cord let landing inside target box -> ServiceLet; outside target box -> Fault!
    assert_eq!(
        TennisRuleProfile::classify_serve_landing(
            0,
            CourtSide::LeftOdd,
            Fixed64::from_f64(4.0),
            Fixed64::from_f64(2.0),
            true,
            false
        ),
        TennisServeOutcome::ServiceLet
    );
    assert_eq!(
        TennisRuleProfile::classify_serve_landing(
            0,
            CourtSide::LeftOdd,
            Fixed64::from_f64(7.2),
            Fixed64::from_f64(2.0),
            true,
            false
        ),
        TennisServeOutcome::FaultOutOfBox
    );
    // Foot fault overrides an otherwise in-box serve.
    assert_eq!(
        TennisRuleProfile::classify_serve_landing(
            1,
            CourtSide::RightEven,
            Fixed64::from_f64(-5.0),
            Fixed64::from_f64(2.0),
            false,
            true
        ),
        TennisServeOutcome::FaultFoot
    );
}

#[test]
fn tennis_first_fault_service_let_and_double_fault_state_machine() {
    let mut k = RuleKernel::new(TennisRuleProfile::new(TennisConfig::default()));
    k.step(&TennisEvent::StartMatch);
    assert_eq!(k.state.expected_serve_side, CourtSide::RightEven);
    assert_eq!(k.state.serve_faults, 0);

    // 1st serve long -> Fault #1 (still deuce, no point awarded).
    let r1 = k.step(&TennisEvent::ServeLanding {
        pos_x: Fixed64::from_f64(7.1),
        pos_z: Fixed64::from_f64(-2.0),
        touched_net_cord: false,
        foot_fault: false,
    });
    assert_eq!(r1.fault_triggered, Some(FaultReason::ServeFootOrLineFault));
    assert_eq!(r1.point_awarded_to, None);
    assert_eq!(k.state.serve_faults, 1);

    // 2nd serve clips net cord and lands IN target deuce box -> Service Let!
    // Must preserve serve_faults == 1 and NOT award a point (ITF Rule 22).
    let r_let = k.step(&TennisEvent::ServeLanding {
        pos_x: Fixed64::from_f64(5.2),
        pos_z: Fixed64::from_f64(-1.5),
        touched_net_cord: true,
        foot_fault: false,
    });
    assert_eq!(r_let.fault_triggered, None);
    assert_eq!(r_let.point_awarded_to, None);
    assert_eq!(k.state.serve_faults, 1);
    assert_eq!(k.state.serve_let_count, 1);
    assert!(!k.state.serve_in_play);

    // Replay of 2nd serve misses wide -> Double Fault -> receiver (team 1) wins point,
    // serve_faults resets to 0, expected_serve_side flips to LeftOdd (Ad court, 0-15).
    let r_df = k.step(&TennisEvent::ServeLanding {
        pos_x: Fixed64::from_f64(4.0),
        pos_z: Fixed64::from_f64(-4.8),
        touched_net_cord: false,
        foot_fault: false,
    });
    assert_eq!(r_df.fault_triggered, Some(FaultReason::DoubleFault));
    assert_eq!(r_df.point_awarded_to, Some(1));
    assert_eq!(k.state.points, [0, 1]);
    assert_eq!(k.state.serve_faults, 0);
    assert_eq!(k.state.expected_serve_side, CourtSide::LeftOdd);

    // Next serve on Ad court (+z box) lands cleanly in -> serve_in_play = true!
    let r_ok = k.step(&TennisEvent::ServeLanding {
        pos_x: Fixed64::from_f64(5.5),
        pos_z: Fixed64::from_f64(2.2),
        touched_net_cord: false,
        foot_fault: false,
    });
    assert_eq!(r_ok.fault_triggered, None);
    assert!(k.state.serve_in_play);
}

#[test]
fn pickleball_nvz_foot_circle_and_momentum_stopping_distance_collider() {
    let mut w = WorldState::with_team_roster(SportId::PickleballUsapa2026, None, 7, 240, 2);
    // NVZ depth is 2.13m, foot_radius is 0.14m -> threshold 2.27m.
    // Athlete 0 standing at x = -2.55m at rest -> outside NVZ, no projected entry.
    w.athletes[0].pos = Vec3Fixed::from_f64(-2.55, 0.0, 0.0);
    w.athletes[0].vel = Vec3Fixed::ZERO;
    assert!(!w.is_athlete_in_nvz(0));
    assert!(!w.athlete_nvz_momentum_projected_entry(0));

    // Stepping onto the NVZ line (x = -2.20m) -> in NVZ immediately!
    w.athletes[0].pos = Vec3Fixed::from_f64(-2.20, 0.0, 0.0);
    assert!(w.is_athlete_in_nvz(0));
    assert!(w.athlete_nvz_momentum_projected_entry(0));

    // Legal volley standing outside at x = -2.55m but charging forward at 4.5 m/s:
    // stopping distance = 4.5^2 / (2 * 24.0) = 0.4219m -> projected |x| = 2.128m <= 2.27m -> WILL CARRY IN!
    w.athletes[0].pos = Vec3Fixed::from_f64(-2.55, 0.0, 0.0);
    w.athletes[0].vel = Vec3Fixed::from_f64(4.5, 0.0, 0.0);
    assert!(!w.is_athlete_in_nvz(0));
    assert!(w.athlete_nvz_momentum_projected_entry(0));

    // Moving AWAY from the net at -4.5 m/s -> will NOT carry into NVZ.
    w.athletes[0].vel = Vec3Fixed::from_f64(-4.5, 0.0, 0.0);
    assert!(!w.athlete_nvz_momentum_projected_entry(0));
}

#[test]
fn pickleball_usapa_9b_nvz_momentum_carry_in_fault_and_reestablishment() {
    let mut k = RuleKernel::new(Pickleball2026RuleProfile::new(Pickleball2026Config::default()));
    k.step(&Pickleball2026Event::StartMatch);
    // 1. Serve (Team 0, P0) -> Cross -> Bounce (1st bounce)
    k.step(&Pickleball2026Event::Serve {
        server: PlayerId(0),
        side: CourtSide::RightEven,
    });
    k.step(&Pickleball2026Event::BallCrossedNet);
    k.step(&Pickleball2026Event::BallBounced {
        pos_x: Fixed64::from_f64(5.0),
        pos_z: Fixed64::from_f64(-1.0),
        in_bounds: true,
    });
    // 2. Return (Team 1, P2) -> Cross -> Bounce (2nd bounce -> two-bounce satisfied!)
    k.step(&Pickleball2026Event::PlayerHit {
        player: PlayerId(2),
        team: 1,
        in_nvz: false,
    });
    k.step(&Pickleball2026Event::BallCrossedNet);
    k.step(&Pickleball2026Event::BallBounced {
        pos_x: Fixed64::from_f64(-4.0),
        pos_z: Fixed64::ZERO,
        in_bounds: true,
    });
    // 3. 3rd shot drive (Team 0, P0, groundstroke) -> Cross (no bounce yet)
    k.step(&Pickleball2026Event::PlayerHit {
        player: PlayerId(0),
        team: 0,
        in_nvz: false,
    });
    assert!(k.state.two_bounce_satisfied);
    k.step(&Pickleball2026Event::BallCrossedNet);

    // 4. Legal out-of-NVZ volley by Team 1, P2! Arms USAPA §9.B momentum tracking!
    let r_vol = k.step(&Pickleball2026Event::PlayerHit {
        player: PlayerId(2),
        team: 1,
        in_nvz: false,
    });
    assert_eq!(r_vol.fault_triggered, None);
    assert_eq!(k.state.nvz_momentum_player, PlayerId(2));
    assert_eq!(k.state.nvz_momentum_team, Some(1));

    // Partner P3 entering NVZ does NOT trigger P2's momentum fault.
    let r_partner = k.step(&Pickleball2026Event::NvzMomentumEntry {
        player: PlayerId(3),
        team: 1,
    });
    assert_eq!(r_partner.fault_triggered, None);

    // P2's momentum carries P2 across the NVZ line -> IMMEDIATE NvzMomentumFault!
    // Team 0 (serving) scores +1 point!
    let r_fault = k.step(&Pickleball2026Event::NvzMomentumEntry {
        player: PlayerId(2),
        team: 1,
    });
    assert_eq!(r_fault.fault_triggered, Some(FaultReason::NvzMomentumFault));
    assert_eq!(r_fault.point_awarded_to, Some(0));
    assert_eq!(k.state.scores, [1, 0]);
    assert_eq!(k.state.nvz_momentum_player, PlayerId::NONE);

    // Verify re-establishing balance outside the NVZ clears momentum so stepping into NVZ later is legal!
    k.step(&Pickleball2026Event::Serve {
        server: PlayerId(0),
        side: CourtSide::LeftOdd,
    });
    k.step(&Pickleball2026Event::BallCrossedNet);
    k.step(&Pickleball2026Event::BallBounced {
        pos_x: Fixed64::from_f64(5.0),
        pos_z: Fixed64::from_f64(1.0),
        in_bounds: true,
    });
    k.step(&Pickleball2026Event::PlayerHit {
        player: PlayerId(2),
        team: 1,
        in_nvz: false,
    });
    k.step(&Pickleball2026Event::BallCrossedNet);
    k.step(&Pickleball2026Event::BallBounced {
        pos_x: Fixed64::from_f64(-4.0),
        pos_z: Fixed64::ZERO,
        in_bounds: true,
    });
    k.step(&Pickleball2026Event::PlayerHit {
        player: PlayerId(0),
        team: 0,
        in_nvz: false,
    });
    k.step(&Pickleball2026Event::BallCrossedNet);
    k.step(&Pickleball2026Event::PlayerHit {
        player: PlayerId(2),
        team: 1,
        in_nvz: false,
    });
    assert_eq!(k.state.nvz_momentum_player, PlayerId(2));
    k.step(&Pickleball2026Event::NvzMomentumReestablished {
        player: PlayerId(2),
    });
    assert_eq!(k.state.nvz_momentum_player, PlayerId::NONE);
    let r_legal = k.step(&Pickleball2026Event::NvzMomentumEntry {
        player: PlayerId(2),
        team: 1,
    });
    assert_eq!(r_legal.fault_triggered, None);
}
