"""Live integration & throughput smoke test for Agon's Python ctypes binding."""

import time
from agon import (
    AgonLib,
    AgonPickleballEvent,
    SPORT_PICKLEBALL_2026,
    COLLISION_WALL_GLASS,
    SPORT_BADMINTON_BWF,
    SPORT_BASEBALL_MLB,
    SPORT_BASKETBALL_NBA_FIBA,
    SPORT_GOLF_USGA,
    SPORT_PADEL_FIP,
    SPORT_SOCCER_FIFA,
    SPORT_TABLE_TENNIS_ITTF,
    SPORT_TENNIS_ITF,
    SPORT_VOLLEYBALL_FIVB,
    SURFACE_TENNIS_CLAY,
)


def main() -> None:
    lib = AgonLib()
    hw = lib.hardware_detect()
    assert hw.logical_cores >= 1
    sim_hz_1k = lib.recommended_sim_hz(hw, 1000)
    assert sim_hz_1k >= 240

    # 1. Single world @ 1000 Hz + frameless Cubic Hermite continuous readback
    with lib.world(SPORT_TENNIS_ITF, SURFACE_TENNIS_CLAY, seed=42, sim_hz=1000) as w:
        w.launch((-10.5, 2.5, 0.0), (28.0, 2.2, -1.0), (0.0, 0.0, -240.0))
        summary = w.step(500)
        assert summary.tick == 500
        assert summary.state_hash != 0
        pos_mid, vel_mid = w.eval_continuous(0.5)
        assert all(abs(c) < 100.0 for c in pos_mid)
        assert all(abs(c) < 100.0 for c in vel_mid)

    # 2. Tennis ITF RuleKernel FFI check
    with lib.tennis_rules(best_of_sets=3) as rules:
        for _ in range(4):
            st = rules.point_won(0)
        assert st.games_0 == 1 and st.games_1 == 0

    with lib.world(SPORT_PICKLEBALL_2026) as w:
        try:
            w.launch((-30.0, 2.0, 0.0), (0.0, 0.0, 0.0), (0.0, 0.0, 0.0))
        except ValueError:
            pass
        else:
            raise AssertionError("out-of-arena pickleball launch was accepted")

    for reestablished in (False, True):
        with lib.pickleball_rules() as rules:
            for event in (
                AgonPickleballEvent(0),
                AgonPickleballEvent(1),
                AgonPickleballEvent(4, pos_x=4, pos_z=-1),
                AgonPickleballEvent(2, player_id=2, team=1),
                AgonPickleballEvent(4, in_bounds=1, pos_x=-4, pos_z=1),
                AgonPickleballEvent(2),
                AgonPickleballEvent(2, player_id=2, team=1),
            ):
                assert rules.step(event).fault_triggered == 0
            if reestablished:
                assert rules.momentum_reestablished(2).state_changed
            result = rules.momentum_entry(2, 1)
            assert result.fault_triggered == (0 if reestablished else 14)
            assert result.score_0 == int(not reestablished)

    # 2b. Full team rosters + multi-body possession & FIFA Law 11 offside via C-ABI
    with lib.world(SPORT_BASKETBALL_NBA_FIBA, seed=11, athletes_per_team=5) as bball:
        assert bball.active_athletes == 10
        assert bball.athlete_pos(0)[0] < 0.0 and bball.athlete_pos(5)[0] > 0.0
        assert bball.give_possession(0)
        assert bball.ball_carrier == 0
        # Place two players overlapping -> step separates them cleanly!
        assert bball.set_athlete_pose(1, 0.0, 0.0, 0.0, 0.0)
        assert bball.set_athlete_pose(6, 0.2, 0.0, -3.0, 0.0)
        bball.step(1)
        p1 = bball.athlete_pos(1)
        p6 = bball.athlete_pos(6)
        assert abs(p6[0] - p1[0]) >= 0.67, f"Expected >=0.68m body separation, got {abs(p6[0] - p1[0])}"
        tel = bball.last_team_telemetry()
        assert tel.athlete_contacts >= 1 and tel.screen_contact == 1 and tel.screen_legal == 1
    with lib.world(SPORT_SOCCER_FIFA, seed=12, athletes_per_team=11) as soccer:
        assert soccer.active_athletes == 22
        assert soccer.athlete_pos(0)[0] < -40.0 and soccer.athlete_pos(11)[0] > 40.0
        # Striker #9 beyond Team 1's second-last defender (+36.5m) -> flagged offside!
        assert soccer.set_athlete_pose(7, 10.0, 0.0)
        assert soccer.give_possession(7)
        assert soccer.set_athlete_pose(9, 40.0, 0.0)
        mask = soccer.soccer_offside_mask(0, 7)
        assert (mask & (1 << 9)) != 0, f"Expected striker #9 offside bit set in {mask:#x}"
        # Pull striker #9 back level with 2nd-last defender (+36.5m) -> onside!
        assert soccer.set_athlete_pose(9, 36.5, 0.0)
        mask_on = soccer.soccer_offside_mask(0, 7)
        assert (mask_on & (1 << 9)) == 0, f"Level striker must be ONSIDE, got {mask_on:#x}"

    # 2c. Community Sports Pack #1 (Padel glass wall, Table Tennis 40mm Magnus, Volleyball 6v6)
    with lib.world(SPORT_PADEL_FIP, seed=13, athletes_per_team=2) as padel:
        assert padel.active_athletes == 4
        padel.launch((8.5, 1.5, 0.0), (20.0, 0.5, 0.0), (0.0, 0.0, 0.0))
        hit_glass = False
        for _ in range(40):
            s = padel.step(1)
            if s.collision_kind == COLLISION_WALL_GLASS:
                hit_glass = True
                break
        assert hit_glass, "Padel drive into back glass wall must emit COLLISION_WALL_GLASS"
    with lib.world(SPORT_TABLE_TENNIS_ITTF, seed=14) as tt:
        tt.launch((-1.2, 0.25, 0.0), (16.0, 1.6, 0.0), (0.0, 0.0, -600.0))
        s = tt.step(60)
        assert s.state_hash != 0
    with lib.world(SPORT_VOLLEYBALL_FIVB, seed=15, athletes_per_team=6) as vb:
        assert vb.active_athletes == 12
        vb.launch((-8.0, 2.6, 0.0), (15.0, 5.0, 0.0), (0.0, 1.5, 0.0))
        s = vb.step(120)
        assert s.state_hash != 0

    # 2d. Community Sports Pack #2 (Badminton BWF shuttlecock, Baseball MLB 9v9, Golf USGA dimple drive)
    with lib.world(SPORT_BADMINTON_BWF, seed=16) as bdm:
        bdm.launch((-5.5, 2.6, 0.0), (55.0, 26.0, 0.0), (30.0, 0.0, 0.0))
        s = bdm.step(240)
        assert s.state_hash != 0 and s.ball_pos[0] > -5.0
    with lib.world(SPORT_BASEBALL_MLB, seed=17, athletes_per_team=9) as bsb:
        assert bsb.active_athletes == 18
        bsb.launch((-18.44, 1.85, 0.0), (42.5, -1.0, 0.0), (0.0, 0.0, 251.3))
        s = bsb.step(100)
        assert s.state_hash != 0 and s.ball_pos[0] > -2.0
    with lib.world(SPORT_GOLF_USGA, seed=18) as golf:
        golf.launch((-180.0, 0.05, 0.0), (73.3, 14.1, 0.0), (0.0, 0.0, 281.3))
        s = golf.step(480)
        assert s.state_hash != 0 and s.ball_pos[0] > -80.0

    # 3. 2,048-world multi-core parallel SoA batch from Python (491,520 world-steps!)
    with lib.batch(SPORT_TENNIS_ITF, count=2048, seed=7) as batch:
        batch.launch_fan((-10.5, 2.5, 1.0), (28.0, 2.2, -1.2), (0.0, 0.0, -240.0))
        t0 = time.perf_counter()
        h1 = batch.step_auto(240)
        dt = time.perf_counter() - t0
        steps_per_sec = (2048 * 240) / dt

    # Determinism check: identical second batch produces exact same FNV-1a hash
    with lib.batch(SPORT_TENNIS_ITF, count=2048, seed=7) as batch2:
        batch2.launch_fan((-10.5, 2.5, 1.0), (28.0, 2.2, -1.2), (0.0, 0.0, -240.0))
        h2 = batch2.step_auto(240)
    assert h1 == h2, f"Batch determinism mismatch: {h1:#x} != {h2:#x}"

    print(
        f"[PYTHON BINDING PASS] cores={hw.logical_cores} | 1000Hz rec={sim_hz_1k}Hz | "
        f"2048w x 240t = {steps_per_sec / 1e6:.2f}M world-steps/s | hash={h1:#018x}"
    )


if __name__ == "__main__":
    main()
