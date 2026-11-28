#!/usr/bin/env bash
# Packages a built wat into a release asset, and prints the asset's path.
#
#   packaging/package.sh linux <binary>  <asset-stem> <out-dir>   -> <asset-stem>.tar.gz
#   packaging/package.sh macos <wat.app> <asset-stem> <out-dir>   -> <asset-stem>.zip (wat.app)
#
# Tauri builds both: `tauri build --no-bundle` makes the Linux binary, `tauri build --bundles app`
# the macOS bundle. Runs the binary's `--version` first, as the smoke test.
# The release workflow calls this; run it locally to check an asset by hand.
set -euo pipefail

if [[ $# -ne 4 ]]; then
    echo "usage: $0 linux <binary> | macos <wat.app>, then <asset-stem> <out-dir>" >&2
    exit 2
fi
platform=$1 built=$2 stem=$3 out=$4
root=$(cd "$(dirname "$0")/.." && pwd)

mkdir -p "$out"
out=$(cd "$out" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

case $platform in
linux)
    "$built" --version >&2
    dir="$work/$stem"
    mkdir -p "$dir"
    install -m 755 "$built" "$dir/wat"
    install -m 644 "$root/packaging/linux/wat.desktop" "$root/README.md" "$root/LICENSE-MIT" "$dir/"
    # The `hicolor` theme's layout, so install.sh copies the tree as it is.
    mkdir -p "$dir/icons"
    cp -R "$root/packaging/icons/hicolor" "$dir/icons/"
    asset="$out/$stem.tar.gz"
    tar -C "$work" -czf "$asset" "$stem"
    ;;
macos)
    "$built/Contents/MacOS/wat" --version >&2
    cp -R "$built" "$work/wat.app"
    install -m 644 "$root/LICENSE-MIT" "$work/wat.app/Contents/Resources/"
    # Ad-hoc signature (no Developer ID): seals the bundle so Gatekeeper sees one consistent app.
    if command -v codesign >/dev/null; then
        codesign --force --deep --sign - "$work/wat.app"
    fi
    asset="$out/$stem.zip"
    rm -f "$asset"
    if command -v ditto >/dev/null; then
        ditto -c -k --keepParent "$work/wat.app" "$asset"
    else
        (cd "$work" && zip -qry "$asset" wat.app)
    fi
    ;;
*)
    echo "unknown platform: $platform" >&2
    exit 2
    ;;
esac

echo "$asset"
