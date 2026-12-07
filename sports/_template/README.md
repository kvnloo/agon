# New Sport Scaffold (`_template`)

Copy this directory to `sports/<sport_slug>/` and fill in the 4 required pieces:

1. `spec.toml` — SI constants with real rulebook & sports-physics citations.
2. `crates/agon/src/sports.rs` + `crates/agon/src/rules.rs` — Register `SportId`, `SportSpec::preset`, and `RuleProfile`.
3. `proofs/bend/` + `proofs/invariants/` — Add formal laws (based on `laws.bend.tmpl`) and an intentional sabotage negative control.
4. `crates/agon/tests/empirical_validation.rs` — Add an empirical trajectory check (based on `validation.rs.tmpl`).

Run `bash scripts/verify.sh` locally before opening your pull request.
