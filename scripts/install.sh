#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
# Toolchain: prefer system cargo, fall back to the repo-local one.
if ! command -v cargo >/dev/null 2>&1; then
    if [ -x .toolchain/cargo/bin/cargo ]; then
        export RUSTUP_HOME="$PWD/.toolchain/rustup" \
               CARGO_HOME="$PWD/.toolchain/cargo" \
               PATH="$PWD/.toolchain/cargo/bin:$PATH"
    else
        echo "error: cargo not found (install rustup or run inside the repo)" >&2
        exit 1
    fi
fi

# A Linux source install should be launchable from the same menu as the deb.
desktop=false
case "$#:${1:-}" in
    0:) if [ "$(uname -s)" = Linux ]; then desktop=true; fi ;;
    1:--cli) ;;
    *) echo "usage: sh scripts/install.sh [--cli]" >&2; exit 2 ;;
esac
prefix=${PREFIX:-"$HOME/.local"}
data=${XDG_DATA_HOME:-"$HOME/.local/share"}
menu="$data/applications/creance-app.desktop"
icon="$data/icons/hicolor/1024x1024/apps/creance.png"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
core="$prefix/proxy-core/mihomo"
check_target() {
    if [ -L "$1" ] || { [ -e "$1" ] && [ ! -f "$1" ]; }; then
        echo "Expected a regular file, kept existing path: $1" >&2
        exit 1
    fi
}
check_target "$prefix/bin/creance"
if "$desktop"; then
    check_target "$prefix/bin/creance-app"
    check_target "$icon"
    check_target "$menu"
    check_target "$core"
    if [ -f "$core" ] && [ ! -x "$core" ]; then
        echo "Existing core is not executable, preserved: $core" >&2
        exit 1
    fi
    # Reject control characters and Exec field codes/escapes. Quoted spaces
    # are ordinary path characters, and no shell is invoked on launch.
    for path in "$prefix" "$data"; do
        case "$path" in
            /*) ;;
            *) echo "expected absolute installation path" >&2; exit 1 ;;
        esac
        case "$path" in
            *[[:cntrl:]]*|*'%'*|*'"'*|*'\'*|*'$'*|*'`'*)
                echo "unsupported desktop entry path" >&2; exit 1 ;;
        esac
    done
    cat > "$work/creance-app.desktop" <<MENU
[Desktop Entry]
Type=Application
Name=Creance
Comment=Desktop workspace for Creance
Exec="$prefix/bin/creance-app"
Icon=$icon
StartupWMClass=creance-app
Terminal=false
Categories=Development;
MENU
    if command -v desktop-file-validate >/dev/null; then
        desktop-file-validate "$work/creance-app.desktop"
    fi
    if [ -f "$menu" ] && ! cmp -s "$work/creance-app.desktop" "$menu"; then
        echo "Custom entry preserved: $menu. Review it before updating." >&2
        exit 1
    fi
fi

# Do not replace a working CLI when the WebKit development package is missing.
cargo build --locked --release -p creance
if "$desktop"; then
    cargo build --locked --release --manifest-path app/Cargo.toml
    test -x "${CARGO_TARGET_DIR:-app/target}/release/creance-app"
    test -r app/icons/icon.png
    if [ ! -f "$core" ] && [ ! -x target/proxy-core/mihomo ]; then
        env -u MIHOMO_VERSION sh scripts/fetch-proxy-core.sh
    fi
fi

# Stage beside each destination, so a running executable is never truncated.
publish() {
    dest=$2
    mkdir -p "$(dirname "$dest")"
    staged=$(mktemp "$dest.XXXXXXXX")
    if ! install -m "$3" "$1" "$staged" || ! mv -f "$staged" "$dest"; then
        rm -f "$staged"
        exit 1
    fi
}

if [ ! -e "$core" ] && [ ! -L "$core" ] && [ -x target/proxy-core/mihomo ]; then
    publish target/proxy-core/mihomo "$core" 0755
fi
if "$desktop" && ! { [ -f "$core" ] && [ -x "$core" ]; }; then
    echo "Cannot install a working proxy core" >&2
    exit 1
fi
publish "${CARGO_TARGET_DIR:-target}/release/creance" "$prefix/bin/creance" 0755
echo "Installed $prefix/bin/creance"
if "$desktop"; then
    publish "${CARGO_TARGET_DIR:-app/target}/release/creance-app" "$prefix/bin/creance-app" 0755
    publish app/icons/icon.png "$icon" 0644
    publish "$work/creance-app.desktop" "$menu" 0644
    echo "Open Creance from Applications ($menu)"
fi
