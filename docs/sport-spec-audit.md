# Physical spec audit

The initial checkout was at `1c92e52`. The table records disagreements in the previously authored values. A dash means the old JavaScript engine had no preset.

| Sport or constant | Baseline differences |
| --- | --- |
| Tennis | Runtime mass was 57.7 g in Rust and JS. The requirements report 58 g in the external fitter. Drag was 0.55 in all three. Rust and JS capped lift at 0.45 and 0.42 respectively. The TOML value of 0.28 described a separate Magnus scale. Rust net posts extended 6.399 m from center versus 5.485 m in JS. |
| Pickleball | Rust and JS used 26 g and Cd 0.45. The TOML used 25 g and Cd 0.68. The requirements give Cd 0.33 outdoors and 0.45 indoors. Rust and JS capped lift at 0.22 and 0.18. The TOML listed 0.14 for a separate Magnus scale. Rust used a 0.35 Magnus scale and 0.32 spin decay. JS used 0.42 spin decay and 0.42 spin saturation. Rust rounded court and net dimensions to 6.705, 3.05, 2.13, 0.864, 0.914, and 3.353 m for half length, half width, non-volley depth, center height, post height, and post half span. The JS values were 6.7056, 3.048, 2.1336, 0.8636, 0.9144, and 3.3528 m. |
| Soccer | Low-speed Cd was 0.47. High-speed Cd was 0.21 in both runtimes and 0.19 in TOML. Rust lift cap and spin decay were 0.40 and 0.12, versus 0.36 and 0.14 in JS. The TOML Magnus scale was 0.32 versus 1.0 in Rust. JS used a 24 × 18 m half-pitch with goal depth 20 m and penalty depth 16.5 m. Rust used 52.5 × 34 m, 52.5 m, and 36 m respectively. |
| American football | Mass was 415 g in both runtimes and 410 g in TOML. The major and minor semi-axes were 0.140 and 0.085 m in the runtimes and 0.141 and 0.088 m in TOML. Broadside Cd was 0.58 in the runtimes and 0.62 in TOML. Inertia factor was 0.42 in Rust and 0.4 in JS and TOML. Rust and JS lift caps were 0.20 and 0.12. Turf friction was 0.56 in JS and 0.60 in Rust and TOML. Field half dimensions were 54.865 × 24.38 m in Rust, 45.72 × 24.38 m in the JS arcade model, and 0.864 × 0.384 m in TOML. JS stored the 9.144 m first-down chain and Rust stored the 45.72 m end-zone boundary. |
| Basketball | Radius was 0.1213 m in both runtimes and 0.1193 m in TOML. Cd was 0.47 in the runtimes and 0.50 in TOML. Rust and JS lift caps were 0.28 and 0.22. Rust Magnus scale was 0.65 and TOML listed 0.16. Rust and JS spin decay were 0.14 and 0.16. Inertia was approximately 2/3 in Rust and 0.4 in JS. Hoop depth from center was 12.75 m in Rust and 12.73 m in JS, with backboard depth 13.106 m and 13.11 m respectively after accounting for reversed axes. The JS 7.24 m three-point radius matched the Rust hoop parameter. Rust separately used a 7.0 m arena line. The baseline floor restitution was 0.81 in both engines. |
| Padel, table tennis, volleyball | The TOMLs rounded hollow-sphere inertia to 0.6667 while Rust used 0.6666667. JS had no equivalent presets. |
| Badminton, baseball, golf | The old TOMLs omitted runtime model fields, including angular decay and sport-specific flight parameters. JS had no equivalent presets. |
| Gravity | JS used 9.80665 m/s². Rust labeled its old Q32.32 value as 9.80665, but stored 42119238681. The canonical decimal quantizes to 42119241033, an increase of about 0.000000548 m/s². |

The original TOMLs covered a subset of the engine data. The generated presets now include ball inertia, lift limits and multipliers, spin decay, surface and collision parameters, and the common environment. TOML comments identify the sources of modeled values and cite governing-body rules for regulation measurements. The JS arcade geometry overrides are explicit in TOML. The fitter and replay consumers named in the requirements are outside this checkout. The JS package exports `PHYSICAL_SPECS` for direct access to canonical inputs.

Run `python3 tools/sync_sport_specs.py` with Python 3.11 or newer after editing a spec. Both runtime suites invoke `python3 tools/sync_sport_specs.py --check`. The check regenerates both representations in memory and compares the committed bytes.

## Drop-test measurements

All entries measure from the simulated contact plane. Tennis and padel use the underside, USA Pickleball uses the top, and basketball uses the underside. For pickleball, the baseline includes the original bottom-referenced release and a rerun with the release referenced to the top. The latter is directly comparable with the current runs. Tennis, padel and pickleball have a reference-plate probe and a separate playing-surface probe. Basketball uses hardwood for both columns because FIBA calls for the playing floor. Court modifiers preserve separate surface response in the engine and have yet to be independently measured.

| Ball and playing surface | Band | Rust baseline, reported release | Rust baseline, matched release | Rust reference | Rust court | JS reference | JS court |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Tennis hard | 1.35–1.47 m | 1.433409 | 1.433409 | 1.433409 | 1.433409 | 1.433415 | 1.433415 |
| Padel turf | 1.35–1.45 m | 1.396410 | 1.396410 | 1.396411 | 1.396411 | 1.396417 | 1.396417 |
| Pickleball outdoor | 30–34 in | 32.226513 | 31.150235 | 33.010796 | 32.427588 | 33.010937 | 32.427727 |
| Pickleball indoor | 30–34 in | 28.020754 | 27.090218 | 31.996367 | 30.331948 | 31.996502 | 30.332077 |
| Basketball hardwood | 1.035–1.085 m | 1.111951 | 1.111951 | 1.058947 | 1.058947 | 1.058952 | 1.058952 |

ITF specifies a rigid block and underside measurements. The FIP test specifies a hard surface and does not identify a point on the ball, so the probe uses the underside. USA Pickleball specifies granite and rebound to the top of the ball. The probe references the 78-inch release to the top as well. FIBA specifies a 1.80 m release to the underside. [ITF Technical Booklet](https://www.itftennis.com/media/15639/2026-technical-booklet.pdf#page=13), [FIP Game Ball Certification Process](https://www.padelfip.com/wp-content/uploads/2026/04/Game-Ball-Certification-Process.pdf#page=4), [USA Pickleball Equipment Standards Manual](https://www.usapickleball.org/docs/rules/USAP-Equipment-Standards-Manual.pdf#page=6), [FIBA Basketball Equipment](https://assets.fiba.basketball/image/upload/documents-corporate-fiba-official-rules-2024-official-basketball-rules-and-basketball-equipment.pdf#page=12).

The ground normal uses ball restitution multiplied by the selected surface scale. The plate scale is 1.0. Both pickleballs use ball restitution 0.66. Outdoor and indoor courts use scales 0.99 and 0.97 respectively. The two distinct drag values change impact speed even on the same plate. Basketball uses ball restitution 0.79 with hardwood scale 1.0. [Tennis Warehouse University pickleball aerodynamics](https://twu.tennis-warehouse.com/learning_center/pickleball/pickleball_aerodynamics.php).

## Determinism receipt

The drop and repeatability probes run with `cargo test -p agon --test sport_specs -- --nocapture` and `node --test packages/agon-ts/test/sport-specs.test.mjs`. Baseline and current state hashes come from the same per-runtime launch and step inputs. The JS suite repeats its own hashes and the Rust suite repeats its own hashes.

| Sport | Rust baseline | Rust current | JS baseline | JS current |
| --- | --- | --- | --- | --- |
| Tennis | `de301d532b2e86e4` | `622c83b44d871507` | `9438bb7944002c6f` | `b84cd40e208c2695` |
| Pickleball outdoor | `bc21f6f69bebbdf2` | `efd64830978f1668` | `97b2f8356df85736` | `587ac534632342f0` |
| Pickleball indoor | `d347adfaaa375240` | `e3f79020a97cde74` | — | `e718967083c24f48` |
| Soccer | `8e733791c8e061a3` | `b01349582dbe9516` | `536a89c0770565ed` | `b151b8d0cab72bbb` |
| Football | `25dc2eaf3df37f24` | `dbda90d872b96706` | `802b276bbf2a7151` | `3b22b75bc3bfc0b5` |
| Basketball | `f737802742d8b96b` | `277b1502ed5b9899` | `8bb7d074be193cae` | `b97125d6516db92c` |
| Padel | `c4d9fcee320fae60` | `82efbe32c18ce154` | — | `1cfa3f7baf169c28` |
| Table tennis | `615aa1facd865fa0` | `be9a864c832a3ea9` | — | — |
| Volleyball | `3180b3d5a61bb728` | `d03e676a0be8315d` | — | — |
| Badminton | `efee3bb3126fc31a` | `1c8dc38c12e6326f` | — | — |
| Baseball | `c293b3ecc118367e` | `1ea7a059a22e8224` | — | — |
| Golf | `e52fc0e89c0e26e5` | `a7ba8668e7273990` | — | — |

An A/B build restored only the old Q32.32 gravity value. All nine Rust scenarios outside pickleball and basketball recovered their exact baseline hashes. With old gravity, outdoor pickleball, indoor pickleball, and basketball still produced `2964a372d40f9d44`, `2d5255ef9aab7264`, and `2047c78c75ea433b` respectively, as expected from the changed drag and restitution. In JS, the spinning launches now use the shared lift cap, Magnus scale, spin decay and inertia. Football also uses the shared turf friction, and pickleball and basketball use the new impact coefficients.
