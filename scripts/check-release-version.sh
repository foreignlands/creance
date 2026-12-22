#!/bin/sh
# Validate the release tag before any artifact is built or uploaded.
# A manual workflow_dispatch can otherwise invent a tag that disagrees
# with the shipped Cargo, Tauri or UI manifests.
set -eu

if [ "$#" -ne 1 ]; then
  echo "usage: sh scripts/check-release-version.sh vX.Y.Z" >&2
  exit 2
fi
version=$1
if ! printf '%s' "$version" | grep -Eq '^v[0-9]+\.[0-9]+\.[0-9]+([+-][0-9A-Za-z.-]+)?$'; then
  echo "release version must be a vX.Y.Z tag, got: $version" >&2
  exit 1
fi

workspace_version=$(awk '
  /^\[workspace\.package\]/ { in_workspace=1; next }
  /^\[/ { in_workspace=0 }
  in_workspace && /^version = / {
    sub(/^version = "/, ""); sub(/"$/, "")
    print
    exit
  }
' Cargo.toml)
app_version=$(awk -F'"' '/^version = / { print $2; exit }' app/Cargo.toml)
expected="v$workspace_version"

if [ -z "$workspace_version" ] || [ -z "$app_version" ]; then
  echo "cannot read workspace/app versions" >&2
  exit 1
fi
if [ "$workspace_version" != "$app_version" ]; then
  echo "workspace version $workspace_version disagrees with app version $app_version" >&2
  exit 1
fi
if [ "$version" != "$expected" ]; then
  echo "release tag $version disagrees with Cargo version $expected" >&2
  exit 1
fi

node - "$workspace_version" <<'JS'
const version = process.argv[2];
const lock = require('./ui/package-lock.json');
for (const [label, value] of [
  ['app/tauri.conf.json', require('./app/tauri.conf.json').version],
  ['ui/package.json', require('./ui/package.json').version],
  ['ui/package-lock.json', lock.version],
  ['ui/package-lock.json packages[""]', lock.packages?.['']?.version],
]) {
  if (value !== version) {
    console.error(`${label} version ${value} disagrees with Cargo version ${version}`);
    process.exitCode = 1;
  }
}
JS

echo "release version verified: $version"
