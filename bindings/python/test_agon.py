"""Live integration & throughput smoke test for Agon's Python ctypes binding."""

import time
from agon import (
    AgonLib,
    SPORT_BASKETBALL_NBA_FIBA,
    SPORT_SOCCER_FIFA,
    SPORT_TENNIS_ITF,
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

    # 2b. Full team rosters via C-ABI (5v5 Basketball = 10, 11v11 Soccer = 22)
    with lib.world(SPORT_BASKETBALL_NBA_FIBA, seed=11, athletes_per_team=5) as bball:
        assert bball.active_athletes == 10
        assert bball.athlete_pos(0)[0] < 0.0 and bball.athlete_pos(5)[0] > 0.0
    with lib.world(SPORT_SOCCER_FIFA, seed=12, athletes_per_team=11) as soccer:
        assert soccer.active_athletes == 22
        assert soccer.athlete_pos(0)[0] < -40.0 and soccer.athlete_pos(11)[0] > 40.0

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
