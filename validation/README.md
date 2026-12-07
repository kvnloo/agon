# Empirical Sports Physics Validation Corpus

Every physics model in **Agon** is tested not just for numerical stability, but against published real-world sports-science regimes in [`crates/agon/tests/empirical_validation.rs`](../crates/agon/tests/empirical_validation.rs).

## Verified Literature Regimes

| Sport | Regime Verified | Primary Reference | Test |
|---|---|---|---|
| **Tennis (ITF)** | Court Pace Rating (`16°` shallow oblique incidence, zero spin): horizontal speed `Grass > Hard > Clay`, bounce apex `Clay > Hard > Grass` | ITF CS 01/02; Brody, Cross & Lindsey (2002); Cross (2000) | `empirical_tennis_surface_pace_order_clay_hard_grass` |
| **Tennis (ITF)** | Magnus deflection: ~2,670 RPM topspin dips materially below flat; ~2,480 RPM slice floats materially above flat | Cross (2000); Stepanek (1988) | `empirical_tennis_magnus_topspin_dip_vs_flat_vs_slice` |
| **Soccer (FIFA)** | 28 m/s sidespin banana free-kick lateral deflection band + low-spin (`|ω| < 12 rad/s`) supercritical knuckleball vortex flutter | Goff & Carré (2010); Asai et al. (2007) | `empirical_soccer_banana_curve_and_knuckleball_regime` |
| **American Football (NFL)** | Gyroscopic tight spiral (`~600 RPM`) carries >1.5 m farther than broadside tumbling presentation from identical launch velocity | Rae & Streit (2002); Rae (2003) | `empirical_football_tight_spiral_outcarries_wobble_tumble` |
| **Basketball (NBA/FIBA)** | Backspin ("shooter's bounce") vs forward-spin rim-torus contact measurably alters rebound speed while staying strictly passive | Okubo & Hubbard (2006) | `empirical_basketball_backspin_softens_rim_rebound` |

## Contributing Open Trajectory Datasets

We welcome PRs adding open CSV/JSON trajectory validation fixtures (with explicit open-data licenses and paper citations), including:
- Hawk-Eye / open broadcast tennis serve & rally bounce residuals (cm landing error, post-bounce angle)
- Wind-tunnel drag-crisis `Cd(Re)` curves for dimpled golf balls, baseballs, volleyballs, and badminton shuttlecocks
- High-speed camera racket/paddle impact COR and dwell-time measurements across frame stiffness (RA) and string types
