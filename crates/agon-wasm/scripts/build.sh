#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# Build Agon WebAssembly (wasm32-unknown-unknown + SIMD128) release bundle.
# Pass `--sync-lab` to also refresh the prebuilt browser bundle under `docs/lab/`.
set -euo pipefail

cd "$(dirname "$0")/../../.."
REPO_ROOT="$(pwd)"
SYNC_LAB=0
for arg in "$@"; do
  if [ "$arg" = "--sync-lab" ]; then
    SYNC_LAB=1
  fi
done

if ! rustup target list --installed | grep -q '^wasm32-unknown-unknown$'; then
  echo "Installing wasm32-unknown-unknown Rust target..."
  rustup target add wasm32-unknown-unknown
fi

RUSTFLAGS="${RUSTFLAGS:-} -C target-feature=+simd128 --remap-path-prefix=${REPO_ROOT}=agon" \
  cargo build --release --target wasm32-unknown-unknown -p agon-wasm --lib

TARGET_DIR="${CARGO_TARGET_DIR:-target}"
WASM_OUT="${TARGET_DIR}/wasm32-unknown-unknown/release/agon_wasm.wasm"
if [ ! -f "${WASM_OUT}" ]; then
  echo "ERROR: expected ${WASM_OUT} to be generated"
  exit 1
fi

if [ "${SYNC_LAB}" -eq 1 ]; then
  mkdir -p docs/lab
  cp "${WASM_OUT}" docs/lab/agon_wasm.wasm
  chmod 644 docs/lab/agon_wasm.wasm
  cp crates/agon-wasm/js/agon_wasm.mjs docs/lab/agon_wasm.mjs
  echo "Synced prebuilt WASM SIMD128 bundle into docs/lab/"
fi

SIZE_BYTES="$(wc -c < "${WASM_OUT}" | tr -d ' ')"
echo "Built agon_wasm.wasm (${SIZE_BYTES} bytes, target=wasm32-unknown-unknown, features=+simd128)"
