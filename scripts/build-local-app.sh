#!/bin/sh
# Build an unsigned local creance.app (internal dogfood only).
# Not for distribution: colleagues need signed/notarized builds.
set -eu
cd "$(dirname "$0")/.."
cargo build --release --locked --manifest-path app/Cargo.toml
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' app/Cargo.toml | head -1)
APP=app/target/release/creance.app
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp app/target/release/creance-app "$APP/Contents/MacOS/creance-app"
# creance-proxy::service::core_path() expects the core next to the binary.
cp target/proxy-core/mihomo "$APP/Contents/MacOS/mihomo"
chmod +x "$APP/Contents/MacOS/mihomo"
for notice in LICENSE THIRD-PARTY-NOTICES.md; do
  if [ -f "$notice" ]; then install -m 0644 "$notice" "$APP/Contents/Resources/"; fi
done
cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>creance</string>
  <key>CFBundleDisplayName</key><string>creance</string>
  <key>CFBundleIdentifier</key><string>dev.creance.app</string>
  <key>CFBundleVersion</key><string>${VERSION}</string>
  <key>CFBundleShortVersionString</key><string>${VERSION}</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleExecutable</key><string>creance-app</string>
  <key>CFBundleIconFile</key><string>icon.icns</string>
  <key>LSMinimumSystemVersion</key><string>13.0</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSAppTransportSecurity</key>
  <dict><key>NSAllowsLocalNetworking</key><true/></dict>
</dict>
</plist>
PLIST
icon_tmp=$(mktemp -d)
trap 'rm -rf "$icon_tmp"' EXIT
iconset="$icon_tmp/creance.iconset"
mkdir "$iconset"
for size in 16 32 128 256 512; do
  cp "app/icons/$size.png" "$iconset/icon_${size}x${size}.png"
  double=$((size * 2))
  retina="app/icons/$double.png"
  if [ "$double" = 1024 ]; then retina=app/icons/icon.png; fi
  cp "$retina" "$iconset/icon_${size}x${size}@2x.png"
done
iconutil -c icns "$iconset" -o "$APP/Contents/Resources/icon.icns"
codesign --force --deep --sign - "$APP"
echo "built $APP (ad-hoc signed, local only)"
