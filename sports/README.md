# Sports Packs ("Add a Sport in 1 PR")

Every sport in **Agon** is a self-contained physics + rules + proofs specification built on top of the shared sport-blind 240 Hz Q32.32 `WorldState` kernel (`crates/agon/src/physics.rs`) and `RuleKernel<P>` (`crates/agon/src/rules.rs`).

## Shipped Sports (8)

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

## Wanted Community Sports

Open a PR using `_template/` to add:
- **Badminton** (BWF — extreme exponential shuttlecock aerodynamic drag & flip stabilization)
- **Squash** (WSF — 4-wall + tin colliders, thermal ball restitution)
- **Baseball** (MLB — 108-seam Magnus + seam-shifted wake + strike zone)
- **Golf** (R&A / USGA — dimple boundary-layer drag reduction + high backspin lift)
- **Cricket** (MCC — conventional & reverse swing + seam/spin pitch restitution)

## The 4-File PR Contract

To add a new sport, copy `sports/_template/` to `sports/<your_sport>/` and wire:

1. **SI Physics Spec (`sports/<name>/spec.toml` + `crates/agon/src/sports.rs`)** — Ball mass/radius/inertia, surface COR & friction, arena dimensions, and primary physics/rulebook citations.
2. **Deterministic Rules (`crates/agon/src/rules.rs`)** — Implement `RuleProfile` with zero panics, explicit `RulePhase::Idle | Live | Terminal`, and strict terminal absorption.
3. **Formal Laws + Sabotage Control (`proofs/bend/LAWS.bend` + `proofs/invariants/verify_all_sports.mjs`)** — At least 3 algebraic/reachability laws plus at least 1 intentional sabotage negative control proving the verifier rejects bugs.
4. **Empirical Trajectory Test (`crates/agon/tests/empirical_validation.rs`)** — At least 1 published real-world measurement check (wind tunnel, Hawk-Eye, TrackMan, Statcast, or rulebook drop-bounce test).
