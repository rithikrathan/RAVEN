#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
INSTALL_DIR="${RAVEN_INSTALL_DIR:-$HOME/.local/bin}"

cargo build --manifest-path "$ROOT_DIR/Cargo.toml"
mkdir -p "$INSTALL_DIR"
mv -f "$ROOT_DIR/target/debug/raven" "$INSTALL_DIR/raven"
chmod 755 "$INSTALL_DIR/raven"

echo "Installed raven -> $INSTALL_DIR/raven"
