#!/usr/bin/env bash
# Builds and packages a release archive for DocuMD on Linux.
#
# Usage:
#   ./scripts/release-linux.sh
#   ./scripts/release-linux.sh --with-ocr
#   ./scripts/release-linux.sh --target x86_64-unknown-linux-gnu --out-dir dist

set -euo pipefail

TARGET="x86_64-unknown-linux-gnu"
WITH_OCR=0
OUT_DIR="dist"

while [[ $# -gt 0 ]]; do
  case "$1" in
    --target)
      TARGET="$2"
      shift 2
      ;;
    --with-ocr)
      WITH_OCR=1
      shift
      ;;
    --out-dir)
      OUT_DIR="$2"
      shift 2
      ;;
    -h|--help)
      sed -n '2,8p' "$0"
      exit 0
      ;;
    *)
      echo "error: unknown argument '$1'" >&2
      exit 2
      ;;
  esac
done

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"
cd "${REPO_ROOT}"

VERSION="$(sed -nE 's/^version\s*=\s*"([^"]+)"/\1/p' Cargo.toml | head -n 1)"
if [[ -z "${VERSION}" ]]; then
  echo "error: could not extract workspace version from Cargo.toml" >&2
  exit 1
fi

BUILD_ARGS=(build --release -p documd-cli --target "${TARGET}")
FEATURE_SUFFIX=""
if [[ "${WITH_OCR}" -eq 1 ]]; then
  BUILD_ARGS+=(--features ocr)
  FEATURE_SUFFIX="-ocr"
fi

echo "Building documd v${VERSION} for ${TARGET}${FEATURE_SUFFIX}..."
cargo "${BUILD_ARGS[@]}"

BINARY_PATH="${REPO_ROOT}/target/${TARGET}/release/documd"
if [[ ! -x "${BINARY_PATH}" ]]; then
  echo "error: expected release binary not found at ${BINARY_PATH}" >&2
  exit 1
fi

VERSION_OUT="$("${BINARY_PATH}" version)"
echo "Smoke check passed: ${VERSION_OUT}"

PACKAGE_NAME="documd-v${VERSION}-${TARGET}${FEATURE_SUFFIX}"
mkdir -p "${OUT_DIR}"
DIST_DIR="$(cd "${OUT_DIR}" && pwd)"
STAGE_DIR="${DIST_DIR}/${PACKAGE_NAME}"
ARCHIVE_PATH="${DIST_DIR}/${PACKAGE_NAME}.tar.gz"
CHECKSUM_PATH="${ARCHIVE_PATH}.sha256"

rm -rf "${STAGE_DIR}" "${ARCHIVE_PATH}"
mkdir -p "${STAGE_DIR}"
cp "${BINARY_PATH}" "${STAGE_DIR}/documd"
cp "${REPO_ROOT}/README.md" "${STAGE_DIR}/README.md"
cp "${REPO_ROOT}/LICENSE" "${STAGE_DIR}/LICENSE"

tar -C "${DIST_DIR}" -czf "${ARCHIVE_PATH}" "${PACKAGE_NAME}"
rm -rf "${STAGE_DIR}"

if command -v sha256sum >/dev/null 2>&1; then
  (cd "${DIST_DIR}" && sha256sum "${PACKAGE_NAME}.tar.gz") > "${CHECKSUM_PATH}"
elif command -v shasum >/dev/null 2>&1; then
  (cd "${DIST_DIR}" && shasum -a 256 "${PACKAGE_NAME}.tar.gz") > "${CHECKSUM_PATH}"
else
  echo "warning: neither sha256sum nor shasum found; skipping checksum file" >&2
fi

echo "Release binary:  ${BINARY_PATH}"
echo "Release archive: ${ARCHIVE_PATH}"
if [[ -f "${CHECKSUM_PATH}" ]]; then
  cat "${CHECKSUM_PATH}"
fi
