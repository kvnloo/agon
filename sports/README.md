# Sports Packs ("Add a Sport in 1 PR")

Every sport in **Agon** is a self-contained physics + rules + proofs specification built on top of the shared sport-blind 240 Hz Q32.32 `WorldState` kernel (`crates/agon/src/physics.rs`) and `RuleKernel<P>` (`crates/agon/src/rules.rs`).

## Shipped Sports (11)

| Sport | Directory | Official Spec | Key Physics Regime | Formal Proof Coverage |
|---|---|---|---|---|
| **Tennis** | [tennis_itf](tennis_itf/spec.toml) | ITF Rules of Tennis + 1975–2026 Eras | Magnus spin, Hard/Clay/Grass CPR friction | Bend 2.0.40 + Exhaustive Prover + Empirical Validation |
| **Pickleball** | [pickleball_usapa2026](pickleball_usapa2026/spec.toml) | USA Pickleball 2026 Official Rulebook | Perforated drag, explicit `PlayerId`, ATP vs net post | Bend 2.0.40 + Exhaustive Prover |
| **Soccer** | [soccer_fifa](soccer_fifa/spec.toml) | FIFA Laws of the Game | Reynolds drag crisis, Magnus curve, knuckleball vortex | Bend 2.0.40 + Exhaustive Prover + Empirical Validation |
| **American Football** | [football_nfl](football_nfl/spec.toml) | NFL Rulebook | Prolate spheroid gyroscopic spiral vs tumble, oblong bounce | Bend 2.0.40 + Exhaustive Prover + Empirical Validation |
| **Basketball** | [basketball_nba_fiba](basketball_nba_fiba/spec.toml) | NBA / FIBA Official Rules | Rim torus backspin gear-effect, glass backboard CCD, 24s clock | Bend 2.0.40 + Exhaustive Prover + Empirical Validation |
| **Padel** | [padel_fip](padel_fip/spec.toml) | FIP Official Rules of Padel (2026) | 20×10 m tempered glass + welded wire mesh CCD enclosure, Golden Point | Bend 2.0.40 + Exhaustive Prover + Empirical Validation |
| **Table Tennis** | [table_tennis_ittf](table_tennis_ittf/spec.toml) | ITTF 2026 Laws of Table Tennis + T1 | 40+ ABS ultra-high spin-to-mass Magnus, own-half serve, 11-pt deuce | Bend 2.0.40 + Exhaustive Prover + Empirical Validation |
| **Volleyball** | [volleyball_fivb](volleyball_fivb/spec.toml) | FIVB 2025–2028 Official Volleyball Rules | Float-serve drag crisis, suspended [1.43, 2.43 m] net, 3-touch & block exemption | Bend 2.0.40 + Exhaustive Prover + Empirical Validation |
| **Badminton** | [badminton_bwf](badminton_bwf/spec.toml) | BWF Laws of Badminton (2026) | Shuttlecock turnover drag & flip stabilization ($v_T \approx 6.55$ m/s), 21/30 cap | Bend 2.0.40 + Exhaustive Prover + Empirical Validation |
| **Baseball** | [baseball_mlb](baseball_mlb/spec.toml) | MLB Official Baseball Rules (2026) | 108-seam spin drag, Statcast Magnus & Barton Smith Seam-Shifted Wake (SSW) | Bend 2.0.40 + Exhaustive Prover + Empirical Validation |
| **Golf** | [golf_usga](golf_usga/spec.toml) | USGA & R&A Rules of Golf (2023–2026) | Dimple early boundary-layer drag crisis ($Re_{\text{crit}} \approx 6\times 10^4$) & high-backspin lift | Bend 2.0.40 + Exhaustive Prover + Empirical Validation |

## Wanted Community Sports

Open a PR using `_template/` to add:
- **Squash** (WSF — 4-wall + tin colliders, thermal ball restitution)
- **Cricket** (MCC — conventional & reverse swing + seam/spin pitch restitution)
- **Ice Hockey** (IIHF / NHL — low-friction ice puck sliding & glass dasher-board CCD)
- **Rugby** (World Rugby — prolate drop-kick & spiral punt trajectories)

## The 4-File PR Contract

To add a new sport, copy `sports/_template/` to `sports/<your_sport>/` and wire:

1. **SI Physics Spec (`sports/<name>/spec.toml` + `crates/agon/src/sports.rs`)** — Ball mass/radius/inertia, surface COR & friction, arena dimensions, and primary physics/rulebook citations.
2. **Deterministic Rules (`crates/agon/src/rules.rs`)** — Implement `RuleProfile` with zero panics, explicit `RulePhase::Idle | Live | Terminal`, and strict terminal absorption.
3. **Formal Laws + Sabotage Control (`proofs/bend/LAWS.bend` + `proofs/invariants/verify_all_sports.mjs`)** — At least 3 algebraic/reachability laws plus at least 1 intentional sabotage negative control proving the verifier rejects bugs.
4. **Empirical Trajectory Test (`crates/agon/tests/empirical_validation.rs`)** — At least 1 published real-world measurement check (wind tunnel, Hawk-Eye, TrackMan, Statcast, or rulebook drop-bounce test).

## Movement and reconstruction

Each sport sets a nominal adult stature, sprint and lunge caps, horizontal reach, overhead extension, jump height, and charge and recovery times under `[athlete]`. These are controller and reconstruction assumptions based on the movements of the sport. Run `python3 tools/sync_sport_specs.py` after editing a spec.

To model a shorter or taller athlete, pass their height in metres to Rust's `WorldState::set_athlete_height`, the JS controller's `setAthleteHeight`, or the Judge's per-player `heightM` field. Reach, jump and stride bounds scale linearly with height relative to the sport's reference. Charge and recovery times belong to the sport. The ground controllers use jump height as part of the vertical contact envelope.

The Judge uses stable numeric sport IDs, `[arena]` playing dimensions and ball containment, `[athlete]` movement caps and runoff, and `[judge].ball_speed_mps`. Judge coordinates are metres, with x across the playing area, y up, and z along its length.

## Tennis and pickleball model validation

The tennis presets share the measured rigid-concrete speed attenuation in the tennis spec. Each court retains its own baseline restitution and friction. For a 2.54 m drop, the effective COR below is the square root of rebound height divided by drop height. The published averages pool courts by surface type. [Ebdon et al. (2021)](https://doi.org/10.1002/csc2.20277)

| Tennis surface | Rebound height (m) | Effective COR | Published average | Difference |
| --- | ---: | ---: | ---: | ---: |
| Hard | 1.4334 | 0.7512 | 0.80 | −0.0488 |
| Clay | 1.5792 | 0.7885 | 0.83 | −0.0415 |
| Grass | 1.2270 | 0.6950 | 0.73 | −0.0350 |

For pickleball, digitizing the open-circle measurements in Figure 4 and initializing at the first point (1.22 m high, 10.0 m/s at 31°, 5.9 revolutions/s) gives a vertical RMSE of about 0.17 m with topspin and 0.28 m with backspin over the following 13 points at matched horizontal distances. The figure caption gives the spin magnitude, so both signs were tested. [Steyn et al. (2025), Figure 4](https://arxiv.org/abs/2501.00163)

The racket and paddle contact fixtures check momentum, energy, spin transfer, and runtime agreement. Paddle parameters are engineering estimates. Validation against held-out shot video remains open for both implements.
