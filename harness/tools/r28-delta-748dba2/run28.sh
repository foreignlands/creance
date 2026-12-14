#!/bin/bash
# r28 mutation driver: applies one variant at a time to /tmp/r28-ws (pristine
# 4ba31ed extraction), runs the named tests, records exit code + failures,
# restores the touched files from the pinned commit. Sequential: one cargo
# lock, one target dir.
set -u
export RUSTUP_HOME=/Users/shenyiyu/Documents/devin/creance-audit/.toolchain/rustup
export CARGO_HOME=/Users/shenyiyu/Documents/devin/creance-audit/.toolchain/cargo
export PATH=/Users/shenyiyu/Documents/devin/creance-audit/.toolchain/cargo/bin:$PATH
WS=/tmp/r28-ws
EV=/Users/shenyiyu/Documents/devin/creance-audit/harness/tools/r28-delta-748dba2/evidence
MUT=/Users/shenyiyu/Documents/devin/creance-audit/harness/tools/r28-delta-748dba2/mutate28.py
REPO=/Users/shenyiyu/Documents/devin/creance-audit

restore() { # <variant>: re-extract every file the variant touches
  for f in crates/creance-gate/src/gate/probe.rs crates/creance-gate/src/gate/core.rs \
           crates/creance-vm/src/pidfile.rs crates/creance-vm/src/tunnel.rs \
           crates/creance-proxy/src/region.rs; do
    git -C "$REPO" archive 4ba31ed "$f" | tar -x -C "$WS"
  done
}

run_one() { # <variant> <crate> <test-filter>
  local v=$1 crate=$2 filter=$3
  python3 "$MUT" "$v" "$WS" || { echo "$v: APPLY FAILED"; return 1; }
  # Bust cargo's same-second mtime freshness: the rewrite can be same-size.
  touch -t 203001010101 "$WS/crates/creance-gate/src/gate/probe.rs" \
        "$WS/crates/creance-gate/src/gate/core.rs" \
        "$WS/crates/creance-vm/src/pidfile.rs" \
        "$WS/crates/creance-vm/src/tunnel.rs" \
        "$WS/crates/creance-proxy/src/region.rs"
  ( cd "$WS" && cargo test --locked --lib -p "$crate" "$filter" ) > "$EV/mut-$v.out" 2>&1
  echo "$v: exit=$? tests:$(grep -c '^test .* \.\.\. ' "$EV/mut-$v.out") failed:$(grep -c 'FAILED\.\| ... FAILED' "$EV/mut-$v.out")"
  restore "$v"
}

echo "== clean control =="
( cd "$WS" && cargo test --locked --lib -p creance-vm -p creance-gate -p creance-proxy ) \
    > "$EV/mut-clean2.out" 2>&1
echo "clean: exit=$? ok:$(grep -c 'test result: ok' "$EV/mut-clean2.out") failed:$(grep -c 'test result: FAILED' "$EV/mut-clean2.out")"

run_one k1 creance-vm pidfile
run_one s1 creance-gate a_fault_that_keeps_coming_back
run_one s4 creance-gate a_fault_that_keeps_coming_back
run_one s5 creance-gate a_fault_that_keeps_coming_back
run_one g1 creance-gate repairs_spent_and_the_guest_still_broken
run_one g2 creance-gate the_give_up_names_the_fault
run_one r1 creance-vm stop_reaps_the_child
run_one r2 creance-vm reap_kills_orphans
run_one f1 creance-proxy region
echo "== done =="
