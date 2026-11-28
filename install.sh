#!/usr/bin/env bash
# Installs wat from its GitHub release, without sudo:
#
#   curl -fsSL https://raw.githubusercontent.com/SeverinBuchser/wat/main/install.sh | bash
#
# Installs the latest stable release, or the tag in `WAT_VERSION` (pre-releases included), after
# checking the asset against the release's `SHA256SUMS`. Re-running it replaces the install in place.
#
#   Linux:  ~/.local/bin/wat, and under the data home (`$XDG_DATA_HOME`, else ~/.local/share) the
#           launcher entry applications/wat.desktop and the icon in icons/hicolor/
#   macOS:  ~/Applications/wat.app, and a ~/.local/bin/wat symlink to the binary inside it
#
# These locations are a contract: self-update replaces installs found there (docs/adr/0004).
# `WAT_RELEASES_URL` points it at another copy of the Releases tree, for the tests' `file://` one.
#
# Written for bash 3.2, which macOS still ships. Everything runs from `main`, called on the last line,
# so a download cut short by `curl | bash` runs nothing.
set -euo pipefail

releases_page=https://github.com/SeverinBuchser/wat/releases
# How often curl retries a download that fails for a transient reason (a timeout, a 5xx), since
# GitHub's release CDN sometimes drops a connection. A 404 isn't retried.
download_retries=3

say() { echo "wat: $*"; }

die() {
    echo "wat: $*" >&2
    exit 1
}

# Prints the SHA-256 of a file: Linux has `sha256sum`, macOS has `shasum`.
sha256() {
    if command -v sha256sum >/dev/null; then
        sha256sum "$1" | awk '{ print $1 }'
    else
        shasum -a 256 "$1" | awk '{ print $1 }'
    fi
}

# Downloads `$1` to `$2`. Returns non-zero when it can't, for the caller to explain.
fetch() {
    curl -fsSL --retry "$download_retries" -o "$2" "$1"
}

# Prints the version the binary at `$1` reports (`wat 1.2.3`), or nothing when there's no working
# install there.
installed_version() {
    [[ -x $1 ]] || return 0
    "$1" --version 2>/dev/null || true
}

main() {
    local releases_url=${WAT_RELEASES_URL:-$releases_page}
    local version=${WAT_VERSION:-}
    local bin_dir="$HOME/.local/bin"
    local platform target ext
    command -v curl >/dev/null || die "curl is needed to download wat; install it and run this again"

    # Assigned on its own line so that `set -e` stops here when `release_target` dies.
    platform=$(release_target)
    read -r target ext <<<"$platform"

    # Global, for the `EXIT` trap.
    work=$(mktemp -d)
    trap 'rm -rf "$work"' EXIT

    # `SHA256SUMS` names every asset, so it also gives the latest stable release's tag without the
    # GitHub API: `releases/latest/download/` serves the newest release that isn't a pre-release.
    local sums_url release
    if [[ -n $version ]]; then
        sums_url="$releases_url/download/$version/SHA256SUMS" release="release $version"
    else
        sums_url="$releases_url/latest/download/SHA256SUMS" release="the latest release"
    fi
    fetch "$sums_url" "$work/SHA256SUMS" ||
        die "can't download SHA256SUMS for $release from $sums_url; check the tag against $releases_page"
    local asset expected tag
    asset=$(awk -v suffix="-$target.$ext" \
        'length($2) > length(suffix) && substr($2, length($2) - length(suffix) + 1) == suffix { print $2; exit }' \
        "$work/SHA256SUMS")
    [[ -n $asset ]] || die "$release has no asset for $target; pick another from $releases_page"
    expected=$(awk -v name="$asset" '$2 == name { print $1; exit }' "$work/SHA256SUMS")
    if [[ -n $version ]]; then
        tag=$version
    else
        tag=${asset#wat-}
        tag=${tag%-"$target.$ext"}
    fi

    say "downloading $asset"
    fetch "$releases_url/download/$tag/$asset" "$work/$asset" ||
        die "can't download $asset from $releases_url/download/$tag; check your connection and run this again"
    [[ $(sha256 "$work/$asset") == "$expected" ]] ||
        die "$asset doesn't match its hash in SHA256SUMS, so nothing was installed; try again, or report it at $releases_page"

    mkdir "$work/unpacked"
    local old new
    old=$(installed_version "$bin_dir/wat")
    if [[ $ext == tar.gz ]]; then
        tar -C "$work/unpacked" -xzf "$work/$asset"
        local dir="$work/unpacked/${asset%.tar.gz}"
        [[ -f $dir/wat && -f $dir/wat.desktop ]] ||
            die "$asset doesn't hold wat and its launcher entry, so nothing was installed; report it at $releases_page"
        install_linux "$dir" "$bin_dir"
    else
        unzip -q "$work/$asset" -d "$work/unpacked"
        [[ -f $work/unpacked/wat.app/Contents/MacOS/wat ]] ||
            die "$asset doesn't hold wat.app, so nothing was installed; report it at $releases_page"
        install_macos "$work/unpacked/wat.app" "$bin_dir"
    fi
    new=$("$bin_dir/wat" --version) ||
        die "the installed $bin_dir/wat doesn't run; report it at $releases_page with your OS version"

    if [[ -n $old ]]; then
        say "replaced $old with $new"
    else
        say "installed $new"
    fi
    path_hint "$bin_dir"
    leftovers
}

# Prints the target triple and archive extension of this machine's release asset, or dies when
# there's no release for it. Keep this table in step with `Target::current` in
# crates/wat-core/src/update/install.rs and the matrix in .github/workflows/release.yml.
release_target() {
    local os arch
    os=$(uname -s)
    arch=$(uname -m)
    case "$os/$arch" in
    Linux/x86_64) echo x86_64-unknown-linux-gnu tar.gz ;;
    Linux/aarch64 | Linux/arm64) echo aarch64-unknown-linux-gnu tar.gz ;;
    Darwin/arm64) echo aarch64-apple-darwin zip ;;
    Darwin/x86_64) echo x86_64-apple-darwin zip ;;
    *) die "there's no wat release for $os $arch; see $releases_page for the platforms there are" ;;
    esac
}

# Tells the user how to reach the install at `$1/wat` when their `PATH` doesn't: the line to add
# when `$1` isn't on it, or a warning when another `wat` comes first.
path_hint() {
    local bin_dir=$1 found
    case ":$PATH:" in
    *":$bin_dir:"*) ;;
    *)
        say "$bin_dir isn't on your PATH; add this line to your shell's startup file:"
        # Printed for the user to paste, so `$HOME` and `$PATH` stay unexpanded.
        # shellcheck disable=SC2016
        echo '  export PATH="$HOME/.local/bin:$PATH"'
        return
        ;;
    esac
    found=$(command -v wat || true)
    if [[ -n $found && $found != "$bin_dir/wat" ]]; then
        say "\`wat\` runs $found, not this install; remove it, or put $bin_dir before $(dirname "$found") on your PATH"
    fi
}

# Warns about what an install built from source left behind: a copy in `/Applications`
# (`WAT_LEGACY_APP`, for the tests), and a running app that would keep answering the CLI with the
# old binary until it quits.
leftovers() {
    local legacy=${WAT_LEGACY_APP:-/Applications/wat.app}
    if [[ -d $legacy ]]; then
        say "an older $legacy is still installed; remove it so only one wat app runs"
    fi
    if command -v pgrep >/dev/null && pgrep -x wat >/dev/null 2>&1; then
        say "a wat app is running; choose Quit wat in its menu bar menu, and the next Round starts the new one"
    fi
}

# Prints the user's XDG data home; a relative `$XDG_DATA_HOME` is ignored, as the spec says.
data_home() {
    case ${XDG_DATA_HOME:-} in
    /*) echo "$XDG_DATA_HOME" ;;
    *) echo "$HOME/.local/share" ;;
    esac
}

# Installs the binary, the launcher entry and the icon from the unpacked tarball dir `$1` into bin dir `$2`.
install_linux() {
    local dir=$1 bin_dir=$2
    local data icon
    data=$(data_home)
    replace_file 755 "$dir/wat" "$bin_dir/wat"
    replace_file 644 "$dir/wat.desktop" "$data/applications/wat.desktop"
    [[ -d $dir/icons/hicolor ]] || return 0
    while read -r icon; do
        replace_file 644 "$dir/icons/hicolor/$icon" "$data/icons/hicolor/$icon"
    done < <(cd "$dir/icons/hicolor" && find . -type f -name wat.png | sed 's|^\./||')
}

# Copies `$2` to `$3` with mode `$1`. It writes beside `$3` and renames over it, so a running wat
# keeps its binary and a failed copy leaves the old file whole.
replace_file() {
    local mode=$1 src=$2 dest=$3
    local tmp
    tmp="$(dirname "$dest")/.$(basename "$dest").new"
    mkdir -p "$(dirname "$dest")"
    install -m "$mode" "$src" "$tmp"
    mv -f "$tmp" "$dest"
}

# Installs the unpacked bundle `$1` as `~/Applications/wat.app` and links `$2/wat` to the binary
# inside it, so the CLI and the app stay one binary.
install_macos() {
    local app=$1 bin_dir=$2
    local apps="$HOME/Applications"
    mkdir -p "$apps" "$bin_dir"
    # Copy beside the old bundle first (the temp dir may be on another volume), then swap it in by
    # two renames: if the second fails, the old bundle goes back, so wat.app is never missing.
    rm -rf "$apps/.wat.app.new" "$apps/.wat.app.old"
    cp -R "$app" "$apps/.wat.app.new"
    if [[ -e $apps/wat.app ]]; then
        mv "$apps/wat.app" "$apps/.wat.app.old"
    fi
    if ! mv "$apps/.wat.app.new" "$apps/wat.app"; then
        [[ -e $apps/.wat.app.old ]] && mv "$apps/.wat.app.old" "$apps/wat.app"
        die "can't move the new wat.app into $apps, so the old one stays; check that you can write there"
    fi
    rm -rf "$apps/.wat.app.old"
    # curl sets no quarantine flag, but a proxy or a copied download could: clear it so Gatekeeper
    # doesn't call the unsigned app damaged.
    if command -v xattr >/dev/null; then
        xattr -dr com.apple.quarantine "$apps/wat.app" 2>/dev/null || true
    fi
    ln -sfn "$apps/wat.app/Contents/MacOS/wat" "$bin_dir/wat"
}

main "$@"
