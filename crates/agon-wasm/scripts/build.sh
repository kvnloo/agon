#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# Build Agon WebAssembly (wasm32-unknown-unknown + SIMD128) release bundle.
set -euo pipefail

cd "$(dirname "$0")/../../.."

if ! rustup target list --installed | grep -q '^wasm32-unknown-unknown$'; then
  echo "Installing wasm32-unknown-unknown Rust target..."
  rustup target add wasm32-unknown-unknown
fi

RUSTFLAGS="${RUSTFLAGS:-} -C target-feature=+simd128" \
  cargo build --release --target wasm32-unknown-unknown -p agon-wasm --lib

TARGET_DIR="${CARGO_TARGET_DIR:-target}"
WASM_OUT="${TARGET_DIR}/wasm32-unknown-unknown/release/agon_wasm.wasm"
if [ ! -f "${WASM_OUT}" ]; then
  echo "ERROR: expected ${WASM_OUT} to be generated"
  exit 1
fi

SIZE_BYTES="$(wc -c < "${WASM_OUT}" | tr -d ' ')"
echo "Built agon_wasm.wasm (${SIZE_BYTES} bytes, target=wasm32-unknown-unknown, features=+simd128)"
