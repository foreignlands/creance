#!/bin/sh
set -eu

cd "$(dirname "$0")/.."
mkdir -p assets work
IMG=noble-server-cloudimg-arm64.img
BASE=https://cloud-images.ubuntu.com/noble/current

if [ ! -f "assets/$IMG" ]; then
  echo "downloading $BASE/$IMG"
  curl -fL --retry 3 --connect-timeout 15 -o "assets/$IMG.tmp" "$BASE/$IMG"
  mv "assets/$IMG.tmp" "assets/$IMG"
fi
if [ ! -f assets/SHA256SUMS ]; then
  curl -fL --retry 3 --connect-timeout 15 -o assets/SHA256SUMS "$BASE/SHA256SUMS"
fi

echo "verifying sha256"
grep " \*$IMG\$" assets/SHA256SUMS > assets/SHA256SUMS.one
(cd assets && shasum -a 256 -c SHA256SUMS.one)

if [ ! -f work/noble-arm64.raw ]; then
  echo "converting qcow2 to raw with pure-Rust converter"
  cargo run --quiet -- convert-qcow2 "assets/$IMG" work/noble-arm64.raw
fi

echo "assets ready: assets/$IMG work/noble-arm64.raw"
