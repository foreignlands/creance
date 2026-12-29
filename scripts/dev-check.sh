#!/bin/sh
# Linux-first fast development gate. No VM, subscription, or desktop toolkit.
# This checks the workspace and CLI, not macOS or Linux VM acceptance.
set -eu
cd "$(dirname "$0")/.."
sh scripts/check-retired.sh
if [ "$(uname -s)" = Linux ]; then
    sh scripts/test-install.sh
    python3 -IB crates/creance-vm/tests/desktop_install.py
    python3 -IB crates/creance/tests/gpu_host.py
    python3 -IB crates/creance/tests/gpu_guest.py
fi

if [ ! -d ui/node_modules ]; then
    echo 'Run (cd ui && npm ci) before the development gate.' >&2
    exit 1
fi

cargo fmt --check
cargo clippy --locked --workspace --all-targets -- -D warnings
env -u CREANCE_WRITE_API_TYPES cargo test --locked -p creance --lib api::tests::typescript_types_are_fresh
cargo test --locked -p creance --test cli_smoke
(cd ui && npm run typecheck && npm test)
sh scripts/check-ui-dist.sh
echo 'Fast gate passed: Linux workspace, CLI first-run HTTP/assets, and UI. VM and desktop runtime not exercised.'
