#!/bin/sh
# r4 lease-rework mutation matrix (F-124/125/127 recheck at 7cd94f5).
#
# Copies the 5-crate workspace to /tmp/creance-audit-r4/mut/ws (created by the
# caller from `crates/` + root Cargo.toml/Cargo.lock), applies ONE textual
# mutation to the gate crate, and runs the lease-related gate tests. A green
# run for a lease-undermining mutation = test gap (finding material).
#
# Usage: run_mutations.sh <variant>   variant in mu1..mu4b mu5 probe
#   mu1  failed sample renews the lease        (expect: failed_sample... RED)
#   mu2  conviction renews instead of closing  (expect: convicting_sample RED)
#   mu3  evidence launch loses the baseline gate (expect: GAP -> all green)
#   mu4  close_with clears nothing             (expect: source pin RED)
#   mu4b close_with keeps epoch re-tag + result (epoch re-entry, expect: GAP)
#   mu5  hard cap never fires                  (expect: status math only, GAP?)
#   probe  epoch re-entry demonstration test (mutant added, runs the probe)
set -eu
REPO=/Users/shenyiyu/Documents/devin/creance-audit
WS=/tmp/creance-audit-r4/mut/ws
CORE=$WS/crates/creance-gate/src/gate/core.rs
MODR=$WS/crates/creance-gate/src/gate/mod.rs
TESTS=$WS/crates/creance-gate/src/gate/tests.rs

variant=${1:?usage: run_mutations.sh <mu1|mu2|mu3|mu4|mu4b|mu5|probe|clean>}
# Fresh gate sources for every variant.
cp "$REPO/crates/creance-gate/src/gate/core.rs" "$CORE"
cp "$REPO/crates/creance-gate/src/gate/mod.rs" "$MODR"
cp "$REPO/crates/creance-gate/src/gate/tests.rs" "$TESTS"

case "$variant" in
  mu1)
    # Renew on sample failure (inside the Err arm, inner is locked).
    perl -0pi -e 's/(Err\(_\) => \{\n\s*ev\.streak = 0;)/$1\n                            inner.lease_started_at = Some(Instant::now());/' "$CORE"
    TESTFILTERS="failed_sample_does_not_renew_lease"
    ;;
  mu2)
    # Conviction renews instead of closing.
    perl -0pi -e 's/inner\.close\(&reason\);\n\s*ev\.streak = 0;/inner.lease_started_at = Some(Instant::now());\n                                    ev.streak = 0;/' "$CORE"
    TESTFILTERS="convicting_sample_closes_instead_of_renewing"
    ;;
  mu3)
    # The launch gate loses the baseline conjunction.
    perl -0pi -e 's/if ev\.ticks >= EVIDENCE_EVERY_TICKS && !ev\.in_flight && has_baseline \{/if ev.ticks >= EVIDENCE_EVERY_TICKS && !ev.in_flight {/' "$CORE"
    TESTFILTERS="lease"
    ;;
  mu4)
    # close_with leaves the evidence slot untouched.
    perl -0pi -e 's/        inner\.close\(reason\);\n        if let Ok\(mut ev\) = self\.evidence\.try_lock\(\) \{\n(?:.*\n)*?        \}\n/        inner.close(reason);\n/' "$CORE"
    TESTFILTERS="lease renewal_source_pins watchdog_fuse_source_pins"
    ;;
  mu4b)
    # close_with keeps the in_flight/epoch re-tag but forgets to drop the
    # landed result (the epoch re-entry half). No textual pin differs.
    perl -0pi -e 's/ev\.result = None;\n//' "$CORE"
    TESTFILTERS="lease renewal_source_pins watchdog_fuse_source_pins"
    ;;
  mu5)
    # The one-shot hard cap never fires.
    perl -0pi -e 's/if let Some\(authorized\) = inner\.authorized_at\n                    && authorized\.elapsed\(\) > OPEN_MAX\n                \{\n                    watchdog\n                        \.close_with\(&mut inner, "单次授权硬上限（30 分钟）到期，需重新检查授权"\);\n                \}/if false {}/s' "$CORE"
    TESTFILTERS="status_exposes_wall_open_time lease"
    ;;
  probe)
    # Append the epoch re-entry demonstration test to the gate tests module.
    cat "$REPO/harness/tools/r21-delta-7cd94f5/probe_epoch_reentry.rs" >> "$TESTS"
    TESTFILTERS="stale_sample_after_close_reenters_the_new_authorization"
    ;;
  clean)
    TESTFILTERS="lease renewal_source_pins watchdog_fuse_source_pins status_exposes"
    ;;
  *)
    echo "unknown variant $variant" >&2; exit 2 ;;
esac

cd "$WS"
export CARGO_TARGET_DIR=/tmp/creance-audit-r4/mut/target
cargo test --locked -p creance-gate -- $TESTFILTERS 2>&1 | grep -E "^test |test result|error|warning: unused" | tail -50
