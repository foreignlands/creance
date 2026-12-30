#!/bin/sh
unset CREANCE_WRITE_API_TYPES 2>/dev/null || true
# One-command verification: formatting, lints, tests, release build.
#
# --locked everywhere: CI verifies the LOCKFILE we ship; accidental
# dependency drift fails here instead of shipping.
#
# Platform honesty: cfg-gated code only compiles on its platform, so
# "green" is per-platform — each cfg(target_os) block is invisible to
# the other platform's run (learned when v0.6.1 shipped "CI green"
# with macOS broken). The echo below keeps that in every log's face;
# cross-platform changes need a run on each platform before "green"
# is claimed anywhere.
set -eu
cd "$(dirname "$0")/.."
sh scripts/check-retired.sh
if [ "$(uname -s)" = Linux ]; then
    sh scripts/test-install.sh
    sh scripts/check-display-linux.sh
    (umask 077; python3 -IB crates/creance-vm/tests/desktop_install.py)
    python3 -IB crates/creance-vm/tests/desktop_maintenance.py
    python3 -IB scripts/test-apt-repository.py
    python3 -IB scripts/test-apt-preview.py
    python3 -IB crates/creance/tests/local_models.py
    python3 -IB crates/creance/tests/gpu_host.py
    python3 -IB crates/creance/tests/gpu_guest.py
fi
echo "== platform: $(uname -s)/$(uname -m) (cfg-gated code for other platforms is NOT compiled here) =="
echo "== fmt =="; cargo fmt --check
echo "== clippy =="; cargo clippy --locked --all-targets -- -D warnings
echo "== msrv =="
# rust-version in the workspace manifest is enforced by cargo on every
# build already; this step verifies the declared floor by compiling on
# the actual MSRV toolchain (installed on demand via rustup).
MSRV=$(sed -n 's/^rust-version = "\(.*\)"/\1/p' Cargo.toml | head -1)
if [ -n "$MSRV" ]; then
    rustup toolchain install "$MSRV" --profile minimal >/dev/null 2>&1 || true
    if rustup run "$MSRV" cargo --version >/dev/null 2>&1; then
        cargo "+$MSRV" check --locked --workspace
    else
        echo "MSRV toolchain $MSRV unavailable (offline?) — cargo still enforces rust-version on this build"
    fi
fi
echo "== rustdoc =="; RUSTDOCFLAGS="-D warnings" cargo doc --locked --no-deps --workspace
echo "== ui gates =="
# F-139: UI gates must fail closed. A missing node or node_modules is a
# hard failure, not a skip: the old script printed OK after skipping.
if ! command -v node >/dev/null 2>&1; then
    echo "ui gates: node not on PATH — cannot verify; install node before running ci" >&2
    exit 1
fi
if [ ! -d ui/node_modules ]; then
    echo "ui gates: ui/node_modules missing — run (cd ui && npm ci) first" >&2
    exit 1
fi
# API wire freshness gate: ui/src/api/types.gen.ts must be the exact
# ts-rs rendering of crates/creance/src/api.rs before the frontend typecheck
# is allowed to consume it.
env -u CREANCE_WRITE_API_TYPES cargo test --locked -p creance api::tests::typescript_types_are_fresh
(cd ui && npm run typecheck && npx vitest run)
sh scripts/check-ui-dist.sh
echo "== semver =="
# cargo-semver-checks compares the public API of HEAD against the
# previous tag — a silent breaking change to a lib crate fails here.
# Skipped (with a notice) when the tool is not installed.
if command -v cargo-semver-checks >/dev/null 2>&1; then
    PREV_TAG=$(git tag --sort=-v:refname | grep -v "^$(git describe --tags --exact-match 2>/dev/null || true)$" | head -1 || true)
    if [ -n "$PREV_TAG" ]; then
        cargo semver-checks check-release --workspace --baseline-rev "$PREV_TAG"
    else
        echo "no baseline tag found — semver check skipped"
    fi
else
    echo "cargo-semver-checks not installed — API drift check skipped"
fi
echo "== probe inventory =="; sh scripts/check-probe-inventory.sh
echo "== app lock =="
# app/ is a separate cargo package, so the workspace checks above never
# validate its lockfile. Keep the desktop shell in the same fail-closed
# dependency discipline instead of discovering drift only on a developer Mac.
if [ "$(uname -s)" = Linux ]; then
    (cd app && cargo test --locked)
else
    (cd app && cargo check --locked)
fi
echo "== test =="; cargo test --locked
echo "== release =="; cargo build --locked --release
echo "OK"
