#!/bin/sh
# Builds wat from source, installs it to /Applications and links the CLI onto your PATH.
# Usage: ./install.sh            (BIN_DIR=/some/dir ./install.sh to link elsewhere)
set -eu

cd "$(dirname "$0")"
BIN_DIR="${BIN_DIR:-$HOME/.local/bin}"

[ "$(uname)" = Darwin ] || { echo "wat installs on macOS only." >&2; exit 1; }
command -v npm >/dev/null || { echo "Node is missing: brew install node" >&2; exit 1; }
command -v cargo >/dev/null || { echo "Rust is missing: brew install rustup && rustup default stable" >&2; exit 1; }

npm install
npm run build -- --bundles app

pkill -x wat 2>/dev/null || true # a running copy would keep the old binary in memory
rm -rf /Applications/wat.app
ditto src-tauri/target/release/bundle/macos/wat.app /Applications/wat.app

mkdir -p "$BIN_DIR"
ln -sf /Applications/wat.app/Contents/MacOS/wat "$BIN_DIR/wat"

echo "Installed /Applications/wat.app and $BIN_DIR/wat"
case ":$PATH:" in
  *":$BIN_DIR:"*) ;;
  *) echo "Add $BIN_DIR to your PATH: echo 'export PATH=\"$BIN_DIR:\$PATH\"' >> ~/.zshrc" ;;
esac
