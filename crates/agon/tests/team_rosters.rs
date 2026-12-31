//! Regression and parity tests for 22-athlete team rosters (1v1, 2v2, 5v5 Basketball,
//! 11v11 Soccer GK+4-3-3, and 11v11 NFL Pro-Set Offense vs 4-3 Defense) plus C-ABI parity.

use agon::{
    AthleteInput, Fixed64, MAX_ATHLETES, SportId, Vec3Fixed, WorldBatch, WorldState, step_world,
    world_state_hash,
};
use agon::ffi::{
    agon_world_active_athletes, agon_world_athlete_pos, agon_world_free, agon_world_new_team,
    agon_world_step,
};

#[test]
fn team_rosters_spawn_in_bounds_for_all_five_sports() {
    let cases = [
        (SportId::TennisItf, 1u8, 2u8),
        (SportId::TennisItf, 2u8, 4u8),
        (SportId::PickleballUsapa2026, 2u8, 4u8),
        (SportId::BasketballNbaFiba, 5u8, 10u8),
        (SportId::SoccerFifa, 11u8, 22u8),
        (SportId::FootballNfl, 11u8, 22u8),
    ];

    for (sport, per_team, expected_total) in cases {
        let w = WorldState::with_team_roster(sport, None, 1337, 240, per_team);
        assert_eq!(w.active_athlete_count, expected_total, "sport={sport:?}");
        assert_eq!(MAX_ATHLETES, 22);

        let mut team0 = 0usize;
        let mut team1 = 0usize;
        for idx in 0..(expected_total as usize) {
            let a = w.athletes[idx];
            assert!(a.active, "athlete {idx} must be active for {sport:?}");
            assert_eq!(a.id as usize, idx);
            if a.team == 0 {
                team0 += 1;
                assert!(
                    a.pos.x < Fixed64::ZERO,
                    "team 0 athlete {idx} must start on -x half for {sport:?}, got {}",
                    a.pos.x.to_f64()
                );
            } else {
                team1 += 1;
                assert!(
                    a.pos.x > Fixed64::ZERO,
                    "team 1 athlete {idx} must start on +x half for {sport:?}, got {}",
                    a.pos.x.to_f64()
                );
            }
            assert!(
                a.pos.x.abs() <= w.spec.arena.half_length_x,
                "athlete {idx} x={} out of bounds +/-{} for {sport:?}",
                a.pos.x.to_f64(),
                w.spec.arena.half_length_x.to_f64()
            );
            assert!(
                a.pos.z.abs() <= w.spec.arena.half_width_z,
                "athlete {idx} z={} out of bounds +/-{} for {sport:?}",
                a.pos.z.to_f64(),
                w.spec.arena.half_width_z.to_f64()
            );
        }
        assert_eq!(team0, per_team as usize);
        assert_eq!(team1, per_team as usize);

        // Inactive trailing slots stay untouched and inactive.
        for idx in (expected_total as usize)..MAX_ATHLETES {
            assert!(!w.athletes[idx].active);
        }
    }
}

#[test]
fn pickleball_doubles_net_partner_respects_nvz_line() {
    let w = WorldState::with_team_roster(SportId::PickleballUsapa2026, None, 9, 240, 2);
    let nvz = w.spec.net.nvz_depth;
    for idx in 0..4 {
        assert!(
            w.athletes[idx].pos.x.abs() > nvz,
            "Pickleball doubles athlete {idx} must spawn behind NVZ line ({} m), got {}",
            nvz.to_f64(),
            w.athletes[idx].pos.x.to_f64()
        );
    }
}

#[test]
fn regulation_roster_counts_match_sports() {
    assert_eq!(WorldState::regulation_athletes_per_team(SportId::TennisItf), 1);
    assert_eq!(WorldState::regulation_athletes_per_team(SportId::PickleballUsapa2026), 1);
    assert_eq!(WorldState::regulation_athletes_per_team(SportId::BasketballNbaFiba), 5);
    assert_eq!(WorldState::regulation_athletes_per_team(SportId::SoccerFifa), 11);
    assert_eq!(WorldState::regulation_athletes_per_team(SportId::FootballNfl), 11);

    let bball = WorldState::with_regulation_roster(SportId::BasketballNbaFiba, None, 1, 240);
    assert_eq!(bball.active_athlete_count, 10);
    let soccer = WorldState::with_regulation_roster(SportId::SoccerFifa, None, 1, 240);
    assert_eq!(soccer.active_athlete_count, 22);
    let nfl = WorldState::with_regulation_roster(SportId::FootballNfl, None, 1, 240);
    assert_eq!(nfl.active_athlete_count, 22);
}

#[test]
fn eleven_v_eleven_locomotion_and_parallel_batch_determinism() {
    let mut w1 = WorldState::with_regulation_roster(SportId::SoccerFifa, None, 777, 240);
    let mut w2 = w1.clone();
    let mut controls = [AthleteInput::default(); MAX_ATHLETES];
    // Move all 22 soccer players simultaneously in deterministic patterns.
    for i in 0..22 {
        let dir = if i < 11 { 1.0 } else { -1.0 };
        controls[i].move_x = Fixed64::from_f64(dir * 0.8);
        controls[i].move_z = Fixed64::from_f64(if i % 2 == 0 { 0.4 } else { -0.4 });
    }
    w1.launch_ball(
        Vec3Fixed::from_f64(0.0, 0.25, 0.0),
        Vec3Fixed::from_f64(24.0, 6.5, 2.0),
        Vec3Fixed::from_f64(0.0, 28.0, 0.0),
    ).unwrap();
    w2.launch_ball(
        Vec3Fixed::from_f64(0.0, 0.25, 0.0),
        Vec3Fixed::from_f64(24.0, 6.5, 2.0),
        Vec3Fixed::from_f64(0.0, 28.0, 0.0),
    ).unwrap();

    let start_pos_21 = w1.athletes[21].pos;
    for _ in 0..120 {
        step_world(&mut w1, &controls);
        step_world(&mut w2, &controls);
    }
    assert_eq!(world_state_hash(&w1), world_state_hash(&w2));
    assert_ne!(
        w1.athletes[21].pos, start_pos_21,
        "22nd athlete (index 21) must move during 11v11 simulation"
    );

    // Parallel batch 11v11 bit-exact parity: scalar vs 4-thread dynamic tile-stealing.
    let mut b_scalar = WorldBatch::new_team(SportId::FootballNfl, None, 64, 500, 11);
    let mut b_parallel = WorldBatch::new_team(SportId::FootballNfl, None, 64, 500, 11);
    b_scalar.launch_fan(
        Vec3Fixed::from_f64(-4.8, 1.8, 0.0),
        Vec3Fixed::from_f64(25.0, 11.0, 1.5),
        Vec3Fixed::from_f64(55.0, 0.0, 0.0),
    ).unwrap();
    b_parallel.launch_fan(
        Vec3Fixed::from_f64(-4.8, 1.8, 0.0),
        Vec3Fixed::from_f64(25.0, 11.0, 1.5),
        Vec3Fixed::from_f64(55.0, 0.0, 0.0),
    ).unwrap();
    b_scalar.step_scalar(120);
    b_parallel.step_parallel(120, 4);
    assert_eq!(b_scalar.batch_state_hash(), b_parallel.batch_state_hash());
}

#[test]
fn c_abi_team_roster_roundtrip() {
    let h = agon_world_new_team(SportId::SoccerFifa as u8, 255, 99, 240, 11);
    assert!(!h.is_null());
    assert_eq!(agon_world_active_athletes(h), 22);
    let mut pos0 = [0.0f64; 3];
    let mut pos21 = [0.0f64; 3];
    agon_world_athlete_pos(h, 0, pos0.as_mut_ptr());
    agon_world_athlete_pos(h, 21, pos21.as_mut_ptr());
    assert!(pos0[0] < -40.0, "Team 0 GK should be near -49m, got {}", pos0[0]);
    assert!(pos21[0] > 0.0, "Team 1 RW should be in +x half, got {}", pos21[0]);
    let summary = agon_world_step(h, 24);
    assert_eq!(summary.tick, 24);
    assert_ne!(summary.state_hash, 0);
    agon_world_free(h);
}
