#!/bin/sh
# Reproducible D3 screenshots in the real WebKit engine (WKWebView).
# Builds the dev kit + design mock to /tmp, serves it on loopback, and
# snapshots exact CSS viewports at 2x. Never touches ui/dist.
set -eu
cd "$(dirname "$0")/.."
OUT="${1:-/tmp/creance-d3-shots}"
mkdir -p "$OUT"
(cd ui && BUILD_DEVKIT=1 npx vite build --outDir /tmp/creance-d3 --emptyOutDir >/dev/null)
python3 -m http.server 18080 --bind 127.0.0.1 --directory /tmp/creance-d3 >/tmp/creance-d3-server.log 2>&1 &
SERVER=$!
trap 'kill "$SERVER" 2>/dev/null || true' EXIT
export CLANG_MODULE_CACHE_PATH=/tmp/clang-module-cache
export SWIFT_MODULE_CACHE_PATH=/tmp/swift-module-cache
mkdir -p "$CLANG_MODULE_CACHE_PATH" "$SWIFT_MODULE_CACHE_PATH"
xcrun swiftc -sdk "$(xcrun --sdk macosx --show-sdk-path)" \
  -module-cache-path "$SWIFT_MODULE_CACHE_PATH" \
  scripts/wkwebview-snap.swift -o /tmp/creance-wk-snap >/dev/null
snap() {
  name="$1"; query="$2"; w="$3"; h="$4"
  /tmp/creance-wk-snap "http://127.0.0.1:18080/design-mock.html?s=${query}&motion=0" "$w" "$h" "$OUT/${name}.png" 2>/dev/null
}
# 视觉方向稿（data-skin）：SKINS=1 只截方向稿对比集——三套方向（base 即
# 方向 A，不带 skin）× 深浅两主题 × 六个画面。方向稿不进回归基线，
# check-visual.sh 不带这个开关。
if [ "${SKINS:-0}" = "1" ]; then
  for skin in base mac soft; do
    sk=""
    if [ "$skin" != base ]; then sk="&skin=$skin"; fi
    for theme in dark light; do
      snap "skin-${skin}-s2-${theme}-1440x900"        "s2&theme=${theme}${sk}" 1440 900
      snap "skin-${skin}-s2-native-${theme}-1440x900" "s2&theme=${theme}&native=1${sk}" 1440 900
      snap "skin-${skin}-s3-${theme}-1440x900"        "s3&theme=${theme}${sk}" 1440 900
      snap "skin-${skin}-s4-${theme}-1440x900"        "s4&theme=${theme}${sk}" 1440 900
      snap "skin-${skin}-s5-${theme}-1440x900"        "s5&theme=${theme}${sk}" 1440 900
      snap "skin-${skin}-palette-${theme}-1440x900"   "palette&theme=${theme}${sk}" 1440 900
    done
  done
  echo "wrote $OUT"
  exit 0
fi
snap s1a-dark-1440x900 's1&theme=dark' 1440 900
snap s1b-dark-1440x900 's1b&theme=dark' 1440 900
snap s2-dark-1440x900 's2&theme=dark' 1440 900
snap s2-light-1440x900 's2&theme=light' 1440 900
snap s2-native-dark-1440x900 's2&theme=dark&native=1' 1440 900
snap s2-dark-1024x680 's2&theme=dark' 1024 680
snap s3-dark-1440x900 's3&theme=dark' 1440 900
snap s4b-dark-1440x900 's4&theme=dark' 1440 900
snap s5-dark-1440x900 's5&theme=dark' 1440 900
snap s6-dark-1440x900 's6&theme=dark' 1440 900
snap w2-dark-1440x900 'w&theme=dark' 1440 900
snap w3-dark-1440x900 'w3&theme=dark' 1440 900
snap w4-dark-1440x900 'w4&theme=dark' 1440 900
snap w5-dark-1440x900 'w5&theme=dark' 1440 900
snap login-dark-1440x900 'login&theme=dark' 1440 900
snap first-dark-1440x900 'first&theme=dark' 1440 900
snap palette-dark-1440x900 'palette&theme=dark' 1440 900
snap palette-light-1440x900 'palette&theme=light' 1440 900
snap s5-light-1440x900 's5&theme=light' 1440 900
snap s1a-light-1440x900 's1&theme=light' 1440 900
snap s1b-light-1440x900 's1b&theme=light' 1440 900
snap w2-light-1440x900 'w&theme=light' 1440 900
snap w3-light-1440x900 'w3&theme=light' 1440 900
snap w4-light-1440x900 'w4&theme=light' 1440 900
snap w5-light-1440x900 'w5&theme=light' 1440 900
snap login-light-1440x900 'login&theme=light' 1440 900
snap first-light-1440x900 'first&theme=light' 1440 900
snap s1a-dark-1024x680 's1&theme=dark' 1024 680
snap w2-dark-1024x680 'w&theme=dark' 1024 680
snap login-dark-1024x680 'login&theme=dark' 1024 680
snap first-dark-1024x680 'first&theme=dark' 1024 680
echo "wrote $OUT"
