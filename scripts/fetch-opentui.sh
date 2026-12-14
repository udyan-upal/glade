#!/usr/bin/env bash
set -euo pipefail

VERSION="v0.9.17"
DEST="vendor/opentui-native"

if [[ -f "${DEST}/opentui.h" ]] && { [[ -f "${DEST}/libopentui.a" ]] || [[ -f "${DEST}/libopentui.dylib" ]] || [[ -f "${DEST}/libopentui.so" ]]; }; then
  echo "OpenTUI native library already present in ${DEST}"
  exit 0
fi

# Reuse local cache if running from a shared git worktree on the same machine
COMMON_GIT_DIR="$(git rev-parse --git-common-dir 2>/dev/null || true)"
if [[ -n "${COMMON_GIT_DIR}" ]]; then
  MAIN_ROOT="$(cd "${COMMON_GIT_DIR}/.." 2>/dev/null && pwd || true)"
  if [[ -n "${MAIN_ROOT}" && -f "${MAIN_ROOT}/${DEST}/opentui.h" && "${MAIN_ROOT}/${DEST}" != "$(pwd)/${DEST}" ]]; then
    mkdir -p "$(dirname "${DEST}")"
    ln -sfn "${MAIN_ROOT}/${DEST}" "${DEST}"
    echo "Linked OpenTUI native library from ${MAIN_ROOT}/${DEST}"
    exit 0
  fi
fi

OS="$(uname -s)"
ARCH="$(uname -m)"

case "${OS}" in
  Darwin) PLATFORM="darwin" ;;
  Linux)  PLATFORM="linux" ;;
  *)
    echo "Unsupported OS: ${OS}" >&2
    exit 1
    ;;
esac

case "${ARCH}" in
  arm64|aarch64) ARCH_NAME="arm64" ;;
  x86_64|amd64)  ARCH_NAME="x64" ;;
  *)
    echo "Unsupported architecture: ${ARCH}" >&2
    exit 1
    ;;
esac

ARCHIVE="opentui-native-${VERSION}-${PLATFORM}-${ARCH_NAME}.zip"
URL="https://github.com/anomalyco/opentui/releases/download/${VERSION}/${ARCHIVE}"

mkdir -p "${DEST}"
TMP_ZIP="$(mktemp -t opentui-native.XXXXXX.zip)"
trap 'rm -f "${TMP_ZIP}"' EXIT

echo "Downloading ${URL}..."
curl -fsSL "${URL}" -o "${TMP_ZIP}"
unzip -oq "${TMP_ZIP}" -d "${DEST}"
echo "Installed OpenTUI native library (${VERSION} ${PLATFORM}-${ARCH_NAME}) into ${DEST}"
