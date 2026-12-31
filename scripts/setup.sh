#!/usr/bin/env bash
# Idempotent one-command setup and doctor check for Agon.
# Usage:
#   bash scripts/setup.sh          # Check tools, build Rust, run fast tests & invariant prover
#   bash scripts/setup.sh --check  # Check toolchain readiness only (doctor)
set -euo pipefail

cd "$(dirname "$0")/.."

CHECK_ONLY=0
if [ "${1:-}" = "--check" ]; then
  CHECK_ONLY=1
fi

MISSING=()
check_cmd() {
  local cmd="$1"
  local label="$2"
  if ! command -v "${cmd}" >/dev/null 2>&1; then
    MISSING+=("${label} (${cmd})")
  fi
}

check_cmd cargo "Rust/Cargo (edition 2024, rustc >= 1.85)"
check_cmd rustc "Rust compiler (rustc >= 1.85)"
check_cmd node "Node.js (>= 20)"
check_cmd python3 "Python (>= 3.11 for sport spec parity)"
check_cmd cc "C compiler (clang or gcc for agon.h verification)"

if [ "${#MISSING[@]}" -gt 0 ]; then
  echo "MISSING required tools:"
  for item in "${MISSING[@]}"; do
    echo "  - ${item}"
  done
  exit 1
fi

NODE_MAJOR="$(node -p 'Number(process.versions.node.split(".")[0])')"
if [ "${NODE_MAJOR}" -lt 20 ]; then
  echo "MISSING required Node.js >= 20 (found $(node -v))"
  exit 1
fi

if ! python3 -c 'import tomllib' >/dev/null 2>&1; then
  echo "MISSING required Python >= 3.11 (found $(python3 --version))"
  exit 1
fi

RUSTC_VER="$(rustc --version 2>/dev/null || true)"
CARGO_VER="$(cargo --version 2>/dev/null || true)"
if [ -z "${RUSTC_VER}" ] || [ -z "${CARGO_VER}" ]; then
  echo "MISSING working Rust toolchain (rustc/cargo found on PATH, but no default toolchain is configured; run 'rustup default stable')."
  exit 1
fi

echo "Doctor OK:"
echo "  rustc: ${RUSTC_VER}"
echo "  cargo: ${CARGO_VER}"
echo "  node:  $(node -v)"
echo "  python: $(python3 --version)"
echo "  cc:    $(cc --version | head -n 1)"

if [ -x ".tools/bend/bend/bin/bend" ]; then
  echo "  bend:  $(.tools/bend/bend/bin/bend version 2>&1 | head -n 1) (optional: installed)"
else
  echo "  bend:  not installed (optional for fast setup; run 'bash scripts/install-bend.sh' for formal Bend proofs)"
fi

if command -v go >/dev/null 2>&1; then
  echo "  go:    $(go version) (optional: installed for services/agon-relay)"
else
  echo "  go:    not installed (optional for fast setup; needed for services/agon-relay)"
fi

if [ "${CHECK_ONLY}" -eq 1 ]; then
  exit 0
fi

echo ""
echo "[1/4] Checking local-path hygiene..."
bash scripts/check-no-local-paths.sh

echo "[2/4] Building & testing Rust kernel (invariants + empirical physics)..."
cargo test --release

echo "[3/4] Checking C-ABI header (crates/agon/include/agon.h)..."
cc -fsyntax-only -Wall -Wextra -Werror -x c crates/agon/include/agon.h
echo "agon.h syntax check: ok"

echo "[4/4] Running zero-GC JS tests & exhaustive invariant prover..."
node --test packages/agon-ts/test/*.test.mjs
node proofs/invariants/verify_all_sports.mjs

echo ""
echo "Agon setup complete! Next command for full verification (including Bend 2.0.40 proofs):"
echo "  bash scripts/install-bend.sh && bash scripts/verify.sh"
