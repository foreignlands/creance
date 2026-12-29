#!/bin/sh
# Exercise the real installer under a fake HOME, including a failed app build.
set -eu
cd "$(dirname "$0")/.."
root=$(mktemp -d)
trap 'rm -rf "$root"' EXIT
export HOME="$root/home user" PREFIX="$root/app folder" XDG_DATA_HOME="$root/menu dir"
export CREANCE_CONFIG="$root/scratch/config.json" PATH="$root/tools:$PATH"
unset CARGO_TARGET_DIR
mkdir -p "$root/tools" "$root/scripts" "$root/app/icons" "$root/target/proxy-core"
cp scripts/install.sh scripts/import-boot-component.sh "$root/scripts/"
cp app/icons/icon.png "$root/app/icons/"
cd "$root"
cat > tools/cargo <<'CARGO'
#!/bin/sh
set -eu
case "$*" in
    *--locked*) ;;
    *) exit 1 ;;
esac
case "$*" in
    *app/Cargo.toml*) [ -z "${FAIL_APP:-}" ] || exit 42; out=app/target/release/creance-app ;;
    *) out=target/release/creance ;;
esac
mkdir -p "$(dirname "$out")"
printf '#!/bin/sh\necho %s\n' "${BUILD:-first}" > "$out"
chmod +x "$out"
CARGO
chmod +x tools/cargo
menu="$XDG_DATA_HOME/applications/creance-app.desktop"
sh scripts/install.sh --cli
test -x "$PREFIX/bin/creance"
test ! -e "$menu"
test ! -e "$PREFIX/bin/creance-app"
if FAIL_APP=yes BUILD=failed sh scripts/install.sh; then echo "ignored failed GUI build" >&2; exit 1; fi
test "$("$PREFIX/bin/creance")" = first
test ! -e "$menu"
cp "$PREFIX/bin/creance" target/proxy-core/mihomo
sh scripts/install.sh
test -x "$PREFIX/bin/creance-app"
test -x "$PREFIX/proxy-core/mihomo"
test -f "$menu"
grep -Fx "Exec=\"$PREFIX/bin/creance-app\"" "$menu"
icon=$(sed -n 's/^Icon=//p' "$menu")
cmp app/icons/icon.png "$icon"
if command -v desktop-file-validate >/dev/null; then desktop-file-validate "$menu"; fi
BUILD=second sh scripts/install.sh
test "$("$PREFIX/bin/creance-app")" = second
test "$("$PREFIX/proxy-core/mihomo")" = first
chmod 0644 "$PREFIX/proxy-core/mihomo"
if BUILD=third sh scripts/install.sh; then echo "accepted unusable core" >&2; exit 1; fi
test ! -x "$PREFIX/proxy-core/mihomo"
test "$("$PREFIX/bin/creance")" = second
chmod 0755 "$PREFIX/proxy-core/mihomo"
mv "$PREFIX/bin/creance-app" "$root/saved-app"
mkdir "$PREFIX/bin/creance-app"
if BUILD=third sh scripts/install.sh; then echo "installed inside directory" >&2; exit 1; fi
rmdir "$PREFIX/bin/creance-app"
mv "$root/saved-app" "$PREFIX/bin/creance-app"
test "$("$PREFIX/bin/creance")" = second
echo '# custom' >> "$menu"
if BUILD=third sh scripts/install.sh; then echo "overwrote custom menu" >&2; exit 1; fi
grep -Fx '# custom' "$menu"
test "$("$PREFIX/bin/creance")" = second
test ! -e "$HOME/.creance"

# A custom binary prefix doesn't change the desktop search path.
unset XDG_DATA_HOME
sh scripts/install.sh
test -f "$HOME/.local/share/applications/creance-app.desktop"

# Linux accepts only the approved first-boot artifacts and never overwrites
# pre-existing files. No public downloads or default profile in this test.
(
    tmp=$(mktemp -d)
    trap 'rm -rf -- "$tmp"' EXIT
    export CREANCE_CONFIG="$tmp/config.json"
    printf '{}\n' >"$CREANCE_CONFIG"
    printf 'archive' >"$tmp/blob"
    test -f scripts/import-boot-component.sh
    if sh scripts/import-boot-component.sh "$tmp/blob"; then exit 1; fi
    pin=$(sha256sum "$tmp/blob" | cut -d' ' -f1)
    test ! -e "$tmp/state/images/$pin"
    # Substitute one approved digest in an isolated copy only.
    sed "s/9d942932535988091034dc94cc5f42b6dc8784d6366df3a36c4c9ccb3996f0c2/$pin/" scripts/import-boot-component.sh >"$tmp/import"
    sh "$tmp/import" "$tmp/blob"
    cmp "$tmp/blob" "$tmp/state/images/$pin"
    printf 'retained' >"$tmp/state/images/$pin"
    if sh "$tmp/import" "$tmp/blob"; then exit 1; fi
    test "$(cat "$tmp/state/images/$pin")" = retained
)
