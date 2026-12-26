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

echo "=== 4. C-ABI, Godot C++17, Unreal C++17 & Python native bindings check ==="
cargo build --release -p agon
cc -fsyntax-only -Wall -Wextra -Werror -x c crates/agon/include/agon.h
c++ -std=c++17 -fsyntax-only -Wall -Wextra -Werror -x c++ bindings/godot/agon_gdextension_bridge.h
c++ -std=c++17 -fsyntax-only -Wall -Wextra -Werror -x c++ bindings/unreal/AgonWorldSubsystem.h
python3 bindings/python/test_agon.py
echo "C-ABI + Godot/Unreal C++17 + Python ctypes bindings: ok"

echo "=== 5. WebAssembly (wasm32-unknown-unknown + SIMD128) build & native FNV-1a parity ==="
bash crates/agon-wasm/scripts/build.sh
node --test crates/agon-wasm/test/parity.test.mjs

echo "=== 6. Zero-GC JavaScript/ESM & AgonIR multi-backend tests ==="
node --test packages/agon-ts/test/*.test.mjs
node tools/agon-ir/agon_ir.mjs --verify

echo "=== 7. Exhaustive reachability prover (45 invariants + 13 sabotages) ==="
node proofs/invariants/verify_all_sports.mjs

echo "=== 8. Bend 2.0.40 machine-checked proofs (60 laws + 15 sabotages) ==="
if [ ! -x ".tools/bend/bend/bin/bend" ]; then
  echo "Bend 2.0.40 not installed yet; installing via scripts/install-bend.sh..."
  bash scripts/install-bend.sh
fi
node proofs/bend/verify_bend.mjs
bash proofs/motion/verify.sh

echo "=== 9. Non-authoritative GPU batch compute benchmark & Determinism Firewall ==="
cargo run --release -p agon-gpu --bin agon-gpu-bench -- --quick

echo "=== 10. Go GGPO UDP/WebSocket relay & 2-client cross-play rollback E2E ==="
if ! command -v go >/dev/null 2>&1; then
  echo "ERROR: Go toolchain (go >= 1.22) is required to verify services/agon-relay." >&2
  exit 1
fi
(cd services/agon-relay && go vet ./... && go test -count=1 -race ./...)
cargo build --release -p agon --bin agon-relay-peer
node --test services/agon-relay/test/crossplay_e2e.test.mjs

echo "=== 11. Interactive 11-Sport WebAssembly Trajectory Lab (docs/lab) ==="
node --test docs/lab/verify_lab.test.mjs

echo ""
echo "ALL AGON VERIFICATION GATES PASSED."
