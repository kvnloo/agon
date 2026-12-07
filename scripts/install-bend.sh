#!/usr/bin/env bash
# Install pinned Bend 2.0.40 binary into .tools/bend with SHA-256 verification.
set -euo pipefail

cd "$(dirname "$0")/.."

VERSION="2.0.40"
DEST_DIR=".tools/bend"
BIN_PATH="${DEST_DIR}/bend/bin/bend"

if [ -x "${BIN_PATH}" ] && "${BIN_PATH}" version 2>/dev/null | grep -q "${VERSION}"; then
  echo "Bend ${VERSION} already installed at ${BIN_PATH}"
  exit 0
fi

OS="$(uname -s)"
ARCH="$(uname -m)"

case "${OS}-${ARCH}" in
  Darwin-arm64)
    ASSET="bend-2.0.40-darwin-arm64.tar.gz"
    EXPECTED_SHA="b2be003b041eb6cfc65326be18f79eb2e0bae2189be79a18c507e661b4b6900b"
    ;;
  Darwin-x86_64)
    ASSET="bend-2.0.40-darwin-x64.tar.gz"
    EXPECTED_SHA="9229c8bdd0a93f63fa45cc5af5e9e56389ebb620d655920915daf966c6ca561c"
    ;;
  Linux-aarch64|Linux-arm64)
    ASSET="bend-2.0.40-linux-arm64.tar.gz"
    EXPECTED_SHA="2f42a6fa34ecdaa71ae105e5fa734f9a07e129d333e45448ab6d2ff03a837570"
    ;;
  Linux-x86_64)
    ASSET="bend-2.0.40-linux-x64.tar.gz"
    EXPECTED_SHA="c9ff8d67bd903fb6ad9a26b43d8a62c01021de82a44d55ce4a3dcd4732113d6b"
    ;;
  *)
    echo "Unsupported platform for Bend ${VERSION}: ${OS}-${ARCH}" >&2
    exit 1
    ;;
esac

URL="https://github.com/bendlang/bend/releases/download/v${VERSION}/${ASSET}"
TMP_TAR="$(mktemp "${TMPDIR:-/tmp}/bend-${VERSION}.XXXXXX.tar.gz")"
trap 'rm -f "${TMP_TAR}"' EXIT

echo "Downloading Bend ${VERSION} (${ASSET})..."
curl -fsSL "${URL}" -o "${TMP_TAR}"

if command -v shasum >/dev/null 2>&1; then
  ACTUAL_SHA="$(shasum -a 256 "${TMP_TAR}" | awk '{print $1}')"
elif command -v sha256sum >/dev/null 2>&1; then
  ACTUAL_SHA="$(sha256sum "${TMP_TAR}" | awk '{print $1}')"
else
  echo "Neither shasum nor sha256sum found to verify archive digest." >&2
  exit 1
fi

if [ "${ACTUAL_SHA}" != "${EXPECTED_SHA}" ]; then
  echo "SHA-256 mismatch for ${ASSET}: expected ${EXPECTED_SHA}, got ${ACTUAL_SHA}" >&2
  exit 1
fi

rm -rf "${DEST_DIR}"
mkdir -p "${DEST_DIR}"
tar -xzf "${TMP_TAR}" -C "${DEST_DIR}"

# Normalize extracted layout so .tools/bend/bend/bin/bend always resolves
if [ ! -x "${BIN_PATH}" ]; then
  FOUND_BIN="$(find "${DEST_DIR}" -type f -name bend -perm -u+x | head -n 1 || true)"
  if [ -n "${FOUND_BIN}" ]; then
    mkdir -p "${DEST_DIR}/bend/bin"
    cp "${FOUND_BIN}" "${BIN_PATH}"
    chmod +x "${BIN_PATH}"
  fi
fi

"${BIN_PATH}" version
echo "Installed Bend ${VERSION} cleanly at ${BIN_PATH}"
