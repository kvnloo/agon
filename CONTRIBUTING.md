# Contributing to Agon

Thanks for contributing to **Agon**! Whether you are adding a new sport, squeezing nanoseconds out of the 240 Hz fixed-point kernel, tightening empirical physics accuracy, or extending our Bend/Lean formal proofs, every PR follows the same clear bar.

## Development Setup

Requirements:
- Rust stable (`rustc` / `cargo`, edition 2024 — Rust 1.85+)
- Node.js 20+
- A C compiler (`cc` / `clang` / `gcc`) for verifying `crates/agon/include/agon.h`
- Optional (installed automatically by `scripts/install-bend.sh`): Bend `2.0.40`

```bash
bash scripts/setup.sh
bash scripts/install-bend.sh
bash scripts/verify.sh
```

## Proof & Quality Bar Per PR

Every pull request must pass all CI gates cleanly:

1. **Zero warnings & passing tests**: `cargo test --release` (including `tests/invariants.rs` and `tests/empirical_validation.rs`) and `npm --prefix packages/agon-ts test`.
2. **C-ABI header check**: `cc -fsyntax-only -Wall -Wextra -Werror -x c crates/agon/include/agon.h`.
3. **Formal verification & sabotage controls**: `node proofs/invariants/verify_all_sports.mjs` and `node proofs/bend/verify_bend.mjs`.
4. **No local paths or secrets**: `bash scripts/check-no-local-paths.sh`.
5. **Hot-path performance numbers**: If your PR touches `fixed.rs`, `physics.rs`, or `world.js`, include before/after output from `cargo run --release --bin agon-bench` (and note whether deterministic 100k hashes changed).

## Adding a New Sport (1 PR)

See [`sports/README.md`](sports/README.md) and copy [`sports/_template/`](sports/_template/). Every new sport PR includes:
1. `sports/<slug>/spec.toml` + `SportId` / `SportSpec` preset with SI citations.
2. `RuleProfile` implementation in `crates/agon/src/rules.rs` (zero panics, terminal absorption).
3. At least 3 formal laws + 1 intentional sabotage negative control in `proofs/`.
4. At least 1 empirical trajectory or official drop-bounce validation test in `crates/agon/tests/empirical_validation.rs`.

## Licensing & Contributor License Agreement (CLA)

Agon is licensed under **GNU AGPL-3.0-or-later** ([`LICENSE`](LICENSE)) with commercial dual-licensing available separately from the maintainer.

Because Agon is copyleft and supports commercial dual-licensing, outside pull requests require accepting [`CLA.md`](CLA.md) (Apache ICLA v2.2-style license grant — **not** copyright assignment; you retain all right, title, and interest in your contributions).

## Security

Please report security vulnerabilities or memory-safety bugs in the C-ABI FFI privately — see [`SECURITY.md`](SECURITY.md).
