#!/bin/sh
# Package binaries built on the target platform; never installs or starts Creance.
set -eu
cd "$(dirname "$0")/.."
if [ "$#" -ne 1 ]; then
    echo "usage: sh scripts/package-installers.sh vX.Y.Z" >&2
    exit 2
fi
sh scripts/check-release-version.sh "$1"
tag=$1
case "$tag" in
    *[!v0-9.]*) echo "installer version must be a numeric vX.Y.Z" >&2; exit 1 ;;
esac
version=${tag#v}
root=$(pwd -P)
copy_notices() {
    for notice in LICENSE THIRD-PARTY-NOTICES.md; do
        if [ -f "$notice" ]; then install -m 0644 "$notice" "$1/"; fi
    done
}
work=$(mktemp -d)
volume=
cleanup() {
    if [ -n "$volume" ]; then hdiutil detach "$volume" >/dev/null 2>&1 || true; fi
    rm -rf "$work"
}
trap cleanup EXIT
trap 'exit 1' HUP INT TERM
mkdir -p "$root/dist"

case "$(uname -s)/$(uname -m)" in
Linux/x86_64)
    stage="$work/deb"
    lib="$stage/usr/lib/creance"
    mkdir -p "$lib" "$stage/DEBIAN" "$stage/usr/bin" "$stage/usr/share/applications" \
        "$stage/usr/share/doc/creance" "$work/debian"
    install -m 0755 target/release/creance app/target/release/creance-app target/proxy-core/mihomo "$lib/"
    install -m 0755 scripts/import-boot-component.sh "$lib/import-boot-component"
    install -m 0755 scripts/plan-apt-upgrade.sh "$lib/plan-apt-upgrade"
    sizes="16 32 48 64 128 256 512"
    for size in $sizes; do
        install -Dm0644 "app/icons/$size.png" "$stage/usr/share/icons/hicolor/${size}x${size}/apps/creance.png"
    done
    # hicolor indexes the 1024-pixel asset as a 512 logical pixel icon at 2x.
    install -Dm0644 app/icons/icon.png "$stage/usr/share/icons/hicolor/512x512@2/apps/creance.png"
    ln -s ../lib/creance/creance "$stage/usr/bin/creance"
    install -m 0644 README.md agent.md docs/QUICKSTART.md "$stage/usr/share/doc/creance/"
    copy_notices "$stage/usr/share/doc/creance"
    cat > "$stage/usr/share/applications/creance-app.desktop" <<'DESKTOP'
[Desktop Entry]
Type=Application
Name=Creance
Comment=Desktop workspace for Creance
Exec=/usr/lib/creance/creance-app
Icon=creance
StartupWMClass=creance-app
Terminal=false
Categories=Development;
DESKTOP
    desktop-file-validate "$stage/usr/share/applications/creance-app.desktop"
    # dpkg-shlibdeps derives minimum runtime library versions from these actual
    # executables. The pinned mihomo is checked too if it is dynamically linked.
    cat > "$work/debian/control" <<'SOURCE'
Source: creance
Section: devel
Priority: optional
Maintainer: Creance project <https://github.com/foreignlands/creance/issues>

Package: creance
Architecture: amd64
Description: Creance workspace
SOURCE
    set -- -e "$lib/creance" -e "$lib/creance-app"
    dynamic=$(readelf -d "$lib/mihomo")
    if printf '%s\n' "$dynamic" | grep -q '(NEEDED)'; then
        set -- "$@" -e "$lib/mihomo"
    fi
    deps=$(cd "$work" && dpkg-shlibdeps -O "$@")
    case "$deps" in
        shlibs:Depends=?*) deps=${deps#shlibs:Depends=} ;;
        *) echo "unexpected dpkg-shlibdeps output" >&2; exit 1 ;;
    esac
    # The desktop tray loads AppIndicator at runtime, outside dpkg-shlibdeps.
    tray_dep=libayatana-appindicator3-1
    cat > "$stage/DEBIAN/control" <<CONTROL
Package: creance
Version: $version
Architecture: amd64
Maintainer: Creance project <https://github.com/foreignlands/creance/issues>
Section: devel
Priority: optional
Depends: $deps, $tray_dep
Recommends: qemu-system-x86, qemu-utils, openssh-client, gstreamer1.0-libav
Homepage: https://github.com/foreignlands/creance
Description: Creance desktop workspace and command-line tools
CONTROL
    name="creance-${tag}-linux-amd64.deb"
    dpkg-deb --root-owner-group --build "$stage" "$work/$name"
    dpkg-deb --extract "$work/$name" "$work/check"
    test "$(dpkg-deb -f "$work/$name" Architecture)" = amd64
    test "$(dpkg-deb -f "$work/$name" Version)" = "$version"
    dpkg-deb -f "$work/$name" Recommends | tr "," "\n" | grep -Eq "^[[:space:]]*gstreamer1.0-libav$"
    dpkg-deb -f "$work/$name" Depends | tr ',' '\n' |
        grep -Eq "^[[:space:]]*$tray_dep([[:space:]]|$)"
    test "$(readlink "$work/check/usr/bin/creance")" = ../lib/creance/creance
    test -x "$work/check/usr/lib/creance/creance-app"
    test -x "$work/check/usr/lib/creance/import-boot-component"
    test -x "$work/check/usr/lib/creance/plan-apt-upgrade"
    cmp scripts/plan-apt-upgrade.sh "$work/check/usr/lib/creance/plan-apt-upgrade"
    for size in $sizes; do
        icon="usr/share/icons/hicolor/${size}x${size}/apps/creance.png"
        cmp "$stage/$icon" "$work/check/$icon"
    done
    cmp app/icons/icon.png "$work/check/usr/share/icons/hicolor/512x512@2/apps/creance.png"
    cmp agent.md "$work/check/usr/share/doc/creance/agent.md"
    CREANCE_CONFIG="$work/config.json" "$work/check/usr/bin/creance" agent prompt > "$work/prompt.txt"
    cmp ui/src/next/install-prompt.txt "$work/prompt.txt"
    installed_version=$(CREANCE_CONFIG="$work/config.json" "$work/check/usr/bin/creance" --version)
    test "$installed_version" = "creance $version"
    "$work/check/usr/lib/creance/mihomo" -v
    (cd "$work" && sha256sum "$name" > "$name.sha256")
    ;;
Darwin/arm64)
    name="creance-${tag}-macos-arm64.dmg"
    mkdir "$work/stage" "$work/mount"
    ditto app/target/release/creance.app "$work/stage/creance.app"
    install -m 0644 agent.md "$work/stage/"
    copy_notices "$work/stage"
    ln -s /Applications "$work/stage/Applications"
    hdiutil create -quiet -fs HFS+ -format UDZO -volname Creance \
        -srcfolder "$work/stage" "$work/$name"
    hdiutil verify -quiet "$work/$name"
    hdiutil attach -quiet -readonly -nobrowse -mountpoint "$work/mount" "$work/$name"
    volume="$work/mount"
    cmp agent.md "$volume/agent.md"
    app="$volume/creance.app"
    test "$(readlink "$volume/Applications")" = /Applications
    test "$(/usr/libexec/PlistBuddy -c 'Print CFBundleShortVersionString' "$app/Contents/Info.plist")" = "$version"
    for exe in creance-app mihomo; do
        test -x "$app/Contents/MacOS/$exe"
        test "$(lipo -archs "$app/Contents/MacOS/$exe")" = arm64
    done
    codesign --verify --deep --strict "$app"
    hdiutil detach "$volume"
    volume=
    (cd "$work" && shasum -a 256 "$name" > "$name.sha256")
    ;;
*)
    echo "installers are supported only on Linux x86_64 and macOS arm64" >&2
    exit 1
    ;;
esac
mv "$work/$name" "$work/$name.sha256" "$root/dist/"
