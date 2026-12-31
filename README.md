# Agon

**Agon** (*ἀγών* — the contest, the arena) is a deterministic, zero-allocation, **rate-agnostic (240 Hz – 10 kHz + frameless Cubic Hermite rendering) multi-sport physics and formally verified rule kernel** built for competitive games, sports analytics, and sim2real robotics.

- **Zero runtime dependencies** in Rust (`crates/agon`, Q32.32 `Fixed64` arithmetic + FNV-1a state hashing), WebAssembly (`crates/agon-wasm`, `316 KB` SIMD128 bundle with `0` imports), and JavaScript/TypeScript (`packages/agon-ts`, zero-GC typed arrays).
- **Interactive 11-Sport WebAssembly Trajectory Lab ([`docs/lab/`](docs/lab/))**: zero-dependency browser lab running the real compiled `agon_wasm.wasm` SIMD128 Q32.32 engine with 33 empirical presets across all 11 sports, live Side & Top-Down canvases, aerodynamic ghost overlays (including Badminton turnover flip & Baseball Seam-Shifted Wake), Cubic Hermite `C¹` playback, code export (`Rust` / `agon.h` / `WASM`), and a live 1,100,000-step cross-architecture FNV-1a oracle verifier.
- **Renderer-agnostic, rate-agnostic & hardware-aware**: embed directly in Rust, WebAssembly, Godot 4.7 (GDExtension), Unreal 5 (C++), Unity (C# P/Invoke), iOS Swift (Metal 4), Android Kotlin (JNI), or Python (`ctypes`, `89.2M+ steps/sec`, zero wheel build) via [`agon.h`](crates/agon/include/agon.h) and [`bindings/`](bindings/README.md). Supports hardware-negotiated simulation clocks (`WorldState::with_sim_hz`, `240–10,000 Hz`), **frameless Cubic Hermite `C¹` render evaluation** (`evaluate_continuous`, `0.115 mm` max error on a 150 mph serve at 1,000 Hz), live CPU ISA fingerprinting, a **Dual-Brain Router** (`hardware.rs`), explicit **ARM64 NEON / x86_64 AVX2+FMA wide-lane SoA (`step_4_q32`)** + lock-free heterogeneous work-stealing batching (**113.6M bit-exact Q32.32 steps/sec** on Apple M5 Max), and our equality-saturation **AgonIR** 6-target e-graph compiler (`tools/agon-ir/agon_ir.mjs`). See [`docs/HARDWARE-AGNOSTIC-ARCHITECTURE.md`](docs/HARDWARE-AGNOSTIC-ARCHITECTURE.md) and [`CHANGELOG.md`](CHANGELOG.md).
- **Formally verified rules & physics**: machine-checked in **Bend 2.0.40** (`60/60` laws, `15/15` sabotages rejected), exhaustively proved across **229,145 reachable states & 2,395,791 transitions** (`45/45` invariants, `13/13` sabotages refuted, Lean 4 certificate emitted), and tested with intentional sabotage negative controls that must fail.
- **Empirically validated**: verified against published sports-science regimes (ITF Court Pace Rating, Brody/Cross/Lindsey tennis Magnus & bounce, Goff/Carré soccer drag crisis, Rae football spiral stability, Okubo/Hubbard basketball rim gear-effect, FIP Padel 2.54 m drop & glass/mesh enclosure, ITTF T1 Table Tennis 0.30 m drop & ultra-high-spin Magnus ratio, FIVB Volleyball float-serve drag crisis & suspended net, Cohen/Cooke BWF Badminton shuttlecock terminal velocity & turnover drag, Nathan/Barton Smith MLB Baseball 4-seam IVB & Seam-Shifted Wake, Bearman & Harvey/Quintavalla/TrackMan USGA Golf dimple drag crisis & backspin carry).
- **Built to grow**: add a new sport (Squash, Cricket, Ice Hockey, Rugby) in one pull request via [`sports/_template/`](sports/_template/).

---

## Shipped Sports (11)

| Sport | Official Ruleset | Core Physics Model | 240 Hz Cost (Apple M5 Max) | 120 Hz Frame Share (2 substeps) |
|---|---|---|---:|---:|
| **Tennis** | ITF (1975–2026 Era Rules + 42-frame SI racket database) | 3D Magnus spin + Hard/Clay/Grass Coulomb friction + swept net CCD | `201 ns/step` | `0.005%` |
| **Pickleball** | USAPA 2026 (Side-Out & Rally, explicit `PlayerId`, ATP vs net post, Best-of-N) | Perforated ball drag + NVZ & net-post CCD | `192 ns/step` | `0.005%` |
| **Soccer** | FIFA Laws of the Game | Reynolds drag crisis (`Cd` drop) + Magnus curve + knuckleball vortex flutter | `279 ns/step` | `0.007%` |
| **American Football** | NFL (4 downs, TD +6, PAT +1/+2, FG +3, Safety +2) | Prolate spheroid gyroscopic spiral vs broadside tumble + oblong bounce | `409 ns/step` | `0.010%` |
| **Basketball** | NBA / FIBA (2pt/3pt/FT, 24s shot clock) | Rim torus backspin gear-effect + glass backboard CCD | `198 ns/step` | `0.005%` |
| **Padel** | FIP 2026 (Golden Point / Advantage, underhand serve, glass vs wire-mesh wall laws, 2v2) | 20×10 m stepped tempered-glass (`COR 0.84`) + wire-mesh (`COR 0.52`) CCD enclosure | `197 ns/step` | `0.005%` |
| **Table Tennis** | ITTF 2026 (11-pt win-by-2, 2-serve / 1-deuce, own-half serve, no-volley) | 40+ ABS ultra-high spin-to-mass Magnus (`2.7 g`) + `0.1525 m` net CCD | `192 ns/step` | `0.005%` |
| **Volleyball** | FIVB 2025–2028 (3-touch, Rule 14.4 block exemption, 25/15 sets, 6v6 rotation) | Float-serve Reynolds drag crisis + jump-topspin dive + suspended `[1.43, 2.43 m]` net | `455 ns/step` | `0.011%` |
| **Badminton** | BWF 2026 (21-pt win-by-2, hard 30-pt cap, even/odd service court, 1v1/2v2) | Shuttlecock turnover drag & weathercock flip (~31 ms, $v_T \approx 6.55$ m/s) + suspended `[0.764, 1.524 m]` net | `312 ns/step` | `0.007%` |
| **Baseball** | MLB 2026 (3-strike, 2-strike foul protection, 4-ball walk, 9v9 diamond, walk-off) | 108-seam spin-dependent drag + Statcast Magnus + Barton Smith Seam-Shifted Wake (SSW) | `408 ns/step` | `0.010%` |
| **Golf** | USGA & R&A 2023–2026 (Match Play dormie / early clinch `3 & 2`, Stroke Play, penalties) | Dimple early boundary-layer drag crisis ($Re \in [4.5, 9.5]\times 10^4$) + high-backspin lift | `265 ns/step` | `0.006%` |

See [`benches/LEADERBOARD.md`](benches/LEADERBOARD.md) for deterministic 100k-step hashes and open SIMD optimization targets.

---

## Quick Start

One idempotent command verifies your toolchain, compiles the Rust kernel, checks the C-ABI header, runs empirical sports-physics validation, runs zero-GC JS tests, and proves all 45 reachability invariants:

```bash
bash scripts/setup.sh
```

Run the full verification suite (including live Bend 2.0.40 machine-checked proofs and sabotage controls):

```bash
bash scripts/install-bend.sh
bash scripts/verify.sh
```

### Rust

```rust
use agon::{
    AthleteInput, MAX_ATHLETES, SportId, SurfaceKind, Vec3Fixed, WorldState,
    step_world, world_state_hash,
};

let mut world = WorldState::new(SportId::TennisItf, Some(SurfaceKind::TennisClay), 42);
world.launch_ball(
    Vec3Fixed::from_f64(-10.5, 2.5, 0.0),
    Vec3Fixed::from_f64(28.0, 2.2, 0.0),
    Vec3Fixed::from_f64(0.0, 0.0, -240.0), // heavy topspin
).expect("launch position inside the arena");

let neutral = [AthleteInput::default(); MAX_ATHLETES];
for _ in 0..240 {
    let _obs = step_world(&mut world, &neutral);
}
println!("Deterministic state hash: 0x{:016x}", world_state_hash(&world));
```

### Interactive 11-Sport WebAssembly Trajectory Lab (`docs/lab/`)

Launch the zero-dependency browser lab backed by the prebuilt `docs/lab/agon_wasm.wasm` (`wasm32-unknown-unknown + SIMD128`, `0` imports) — no Node build step or external CDN required:

```bash
python3 -m http.server 8080 --directory docs/lab
# Open http://127.0.0.1:8080/
```

### Prebuilt WebAssembly SIMD128 (`agon_wasm.wasm`)

Use the prebuilt release bundle in [`docs/lab/agon_wasm.wasm`](docs/lab/) (or rebuild via `bash crates/agon-wasm/scripts/build.sh`):

```js
import { loadAgonWasm, SPORT_TENNIS_ITF, SURFACE_TENNIS_CLAY, hashToHex } from './crates/agon-wasm/js/agon_wasm.mjs';

const agon = await loadAgonWasm('./docs/lab/agon_wasm.wasm');
const world = agon.createWorld({ sportId: SPORT_TENNIS_ITF, surfaceId: SURFACE_TENNIS_CLAY, seed: 42n, simHz: 240 });
world.launchBall([-10.5, 2.5, 0.0], [28.0, 2.2, 0.0], [0.0, 0.0, -240.0]);
console.log('Bit-exact WASM FNV-1a:', hashToHex(world.step(240)));
world.free();
```

### C-ABI (`agon.h` — C / C++ / Swift / Kotlin JNI / Godot / Unreal / Unity)

Build the static or dynamic library (`cargo build --release -p agon`, producing `libagon.{dylib,so,dll,a}`) and include [`crates/agon/include/agon.h`](crates/agon/include/agon.h):

```c
/* cc demo.c -Icrates/agon/include -Ltarget/release -lagon -Wl,-rpath,target/release -o demo */
#include "agon.h"

AgonWorldHandle* w = agon_world_new(AGON_SPORT_TENNIS_ITF, AGON_SURFACE_TENNIS_CLAY, 42);
agon_world_launch_ball(w, -10.5, 2.5, 0.0, 28.0, 2.2, 0.0, 0.0, 0.0, -240.0);
AgonStepSummary s = agon_world_step(w, 240);
agon_world_free(w);
```

### JavaScript / TypeScript (`@kvnloo/agon`)

```js
import { SportWorldKernel, SPORT_TENNIS, FIXED_DT } from './packages/agon-ts/src/index.js';

const world = new SportWorldKernel(SPORT_TENNIS, 'roland_clay');
world.setRacket('donnay_borg_pro'); // 1978 Wood vs 'babolat_aeropro_pure_aero'
world.launchBall(0, 1.5, 10.0, 0, 2.5, -24.0, -280.0, 0, 0);
for (let i = 0; i < 240; i++) world.step(FIXED_DT);
console.log(world.stateHash());
```

### Scoring tennis and pickleball from physics

In Rust, call `racket_observations(&world, &obs)` after each `step_world`. Wrap each observation in
`TennisEvent::Observation` or `Pickleball2026Event::Observation` and pass it to `RuleKernel::step`.
In JavaScript, `stepRacketRules(profile, state, world, dt)` steps both kernels and returns the next
rule state and its effects. To record a replay, read `racketObservations(world)` before draining
the world or stepping again, and submit each event with `transitionRule`. Start the rule kernel
once at the beginning of the match. Observation coordinates are in meters with team 0 defending
negative X. Rotate both horizontal coordinates when the teams change ends.

Use `Pickleball2026RuleProfile::with_edition` in Rust or the `Pickleball2026Profile` and
`Pickleball2027Profile` exports in JavaScript to replay the same log under either edition.
The 2027 profile applies Rule 5.C.1 to the 2026 engine. Its claim event carries the claiming
team, challenged role, observed participant and court, and whether the official judged it late.
The profile compares the challenge to the expected assignment. Each profile exposes its edition
and effective date through provenance.

Launches validate the configured arena before changing the world. Rust returns a
`LaunchOutsideArena` error, C returns zero, and the JavaScript world throws a `RangeError`.

---

## Formal Verification & Negative Controls

Agon treats sports rules and numerical invariants as executable proofs rather than best-effort unit tests:

| Verification Layer | Command | Verified Result | Negative Controls |
|---|---|---|---|
| **Bend 2.0.40 Algebraic Laws** | `node proofs/bend/verify_bend.mjs` | **60 / 60 laws** `ALL PROOFS CHECK` (~77 ms) | **15 / 15 sabotages** rejected (`SOME PROOFS FAIL`) |
| **Exhaustive Reachability Prover** | `node proofs/invariants/verify_all_sports.mjs` | **45 / 45 invariants** across **229,145 states** & **2,395,791 transitions** | **13 / 13 sabotages** refuted with minimal BFS traces |
| **Rust Kernel, SIMD SoA, Frameless Clock & Empirical Physics** | `cargo test --release` | **73 / 73 tests** (125k-step fuzz, swept CCD, 11-sport rules, FFI, literature physics, hardware routing, explicit NEON/AVX2 `step_4_q32` 50k-vector parity, 1000 Hz frameless Hermite, GGPO rollback, GPU Metal parity) | Strict passivity, zero-tunneling, 1-ULP SIMD sabotage & Determinism Firewall assertions |
| **Zero-GC JS Hot-Loop Contract** | `npm --prefix packages/agon-ts test` | **12 / 12 tests** (static AST zero-alloc audit + `241 ns/step` runtime) | Fails on any `new`, closure, or array/object alloc in `step()` |
| **Go GGPO Cross-Play Relay & E2E** | `go test -race ./...` + `crossplay_e2e.test.mjs` | **100% PASS** (`UDP<->UDP`, `UDP<->WS`, `WS<->WS`; `240/480/2000 Hz` `negotiate_match_sim_hz`, `5%` loss + jitter, `0` FNV-1a desyncs) | Live 1-ULP (`2^-32 m`) sabotage triggers immediate `MsgDesyncAlert` on both peers |
| **WASM SIMD128 Parity & 11-Sport Lab** | `crates/agon-wasm/test/parity.test.mjs` + `docs/lab/verify_lab.test.mjs` | **14 / 14 tests** (`0` imports, `209` `v128` locals, 33 empirical lab presets + `11/11` 100k-step bit-exact oracles) | 1-ULP (`0.23 nm`) & 1 rad/s sabotage negative controls must diverge |

<details>
<summary>Repository layout</summary>

```text
agon/
├── crates/agon/              # Zero-dep Rust Q32.32 240 Hz physics + 11-sport rules + GGPO rollback + C-ABI (agon.h)
├── crates/agon-wasm/         # Zero-dep WebAssembly (wasm32-unknown-unknown + SIMD128) bundle & native parity suite
├── crates/agon-gpu/          # Zero-dep GPU compute batch engine (Apple Metal / Vulkan SPIR-V / CUDA / WGSL, 4.65B steps/s)
├── services/agon-relay/      # Zero-dep Go GGPO UDP/WebSocket cross-play relay, matchmaker (negotiate_match_sim_hz) & Desync Auditor
├── packages/agon-ts/         # Zero-dep zero-GC ESM mirror + 50-year tennis equipment physics
├── sports/                   # Pluggable sport specs & "Add a Sport in 1 PR" _template/
├── data/equipment/           # Open 50-year (1975-2025) Top-500 tennis racket SI database
├── proofs/
│   ├── bend/                 # Bend 2.0.40 live machine-checked laws + parity + sabotage controls
│   └── invariants/           # Exhaustive reachable-state prover + Lean 4 theorem certificate
├── validation/               # Published sports-physics literature validation documentation
├── docs/
│   ├── HARDWARE-AGNOSTIC-ARCHITECTURE.md
│   └── lab/                  # Zero-dep Interactive 8-Sport WebAssembly Trajectory Lab + prebuilt agon_wasm.wasm
├── CHANGELOG.md              # Full v0.2.0 release notes + prebuilt WASM & agon.h instructions
├── benches/                  # Reproducible performance leaderboard & SIMD optimization targets
└── scripts/                  # setup.sh, verify.sh, install-bend.sh, check-no-local-paths.sh
```

</details>

---

## Contributing

We want Agon to become the fastest, cleanest, most trustworthy open-source sports simulation kernel in existence.

- **Add a Sport in 1 PR**: start from [`sports/_template/`](sports/_template/) and [`sports/README.md`](sports/README.md).
- **Optimize the Kernel**: see [`benches/LEADERBOARD.md`](benches/LEADERBOARD.md) for ARM64 NEON / AVX2 SoA batching and branchless fixed-point targets.
- **Tighten Real-World Accuracy**: see [`validation/README.md`](validation/README.md) to add Hawk-Eye, Statcast, TrackMan, or wind-tunnel validation checks.
- Read [`CONTRIBUTING.md`](CONTRIBUTING.md) and [`ROADMAP.md`](ROADMAP.md) before opening a PR.

## License

**Agon** is licensed under the **GNU Affero General Public License v3.0 or later (`AGPL-3.0-or-later`)** — see [`LICENSE`](LICENSE).

- **Open Source:** Free to use, study, modify, and distribute, provided derivative works and network services using Agon are also shared under AGPL-3.0-or-later.
- **Commercial Licensing:** Proprietary / closed-source commercial licenses (for studios, publishers, or SaaS platforms that cannot comply with AGPLv3) are available separately from the copyright holder (`kvnloo`).
- **Contributions:** Outside contributions require accepting [`CLA.md`](CLA.md) (a license grant — you retain copyright to your work) so Agon can remain both strongly copyleft and sustainably dual-licensed.
