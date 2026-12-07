## Summary

- What does this change do?
- If adding a sport, link the `sports/<slug>/spec.toml` and primary physics/rulebook citations.

## Verification Checklist

- [ ] I have read and agree to [`CLA.md`](CLA.md)
- [ ] `bash scripts/check-no-local-paths.sh` passes
- [ ] `cargo test --release` passes with 0 warnings
- [ ] `cc -fsyntax-only -Wall -Wextra -Werror -x c crates/agon/include/agon.h` passes
- [ ] `node --test packages/agon-ts/test/*.test.mjs` passes (zero-GC hot-loop audit green)
- [ ] `node proofs/invariants/verify_all_sports.mjs` passes (all invariants + sabotage controls)
- [ ] `node proofs/bend/verify_bend.mjs` passes (Bend 2.0.40 `ALL PROOFS CHECK` + sabotage controls)

## Hot-Path Performance (required if touching `fixed.rs`, `physics.rs`, or `world.js`)

Paste before/after output from `cargo run --release --bin agon-bench`:

```text
# paste output here
```
