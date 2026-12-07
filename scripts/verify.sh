#!/usr/bin/env bash
# Full local verification battery mirroring CI.
set -euo pipefail

cd "$(dirname "$0")/.."

echo "=== 1. Local-path & hygiene guard ==="
bash scripts/check-no-local-paths.sh

echo "=== 2. Toolchain doctor ==="
bash scripts/setup.sh --check

echo "=== 3. Rust unit, invariant, FFI, and empirical physics tests ==="
cargo test --release

echo "=== 4. C-ABI header strict syntax check ==="
cc -fsyntax-only -Wall -Wextra -Werror -x c crates/agon/include/agon.h
echo "crates/agon/include/agon.h: ok"

echo "=== 5. Zero-GC JavaScript/ESM & AgonIR multi-backend tests ==="
node --test packages/agon-ts/test/*.test.mjs
node tools/agon-ir/agon_ir.mjs --verify

echo "=== 6. Exhaustive reachability prover (22 invariants + 5 sabotages) ==="
node proofs/invariants/verify_all_sports.mjs

echo "=== 7. Bend 2.0.40 machine-checked proofs (24 laws + 2 sabotages) ==="
if [ ! -x ".tools/bend/bend/bin/bend" ]; then
  echo "Bend 2.0.40 not installed yet; installing via scripts/install-bend.sh..."
  bash scripts/install-bend.sh
fi
node proofs/bend/verify_bend.mjs

echo ""
echo "ALL AGON VERIFICATION GATES PASSED."
