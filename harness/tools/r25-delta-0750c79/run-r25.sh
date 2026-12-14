#!/bin/sh
# r25: re-runs two of the handover's r11 mutants on the pinned commit
# (0750c79) plus two mutants of this audit's own, in a scratch copy of the
# workspace. Every mutation is an exact literal that must occur exactly once.
#   usage: sh run-r25.sh <clean|v2|v6|v8|m1|m2>
set -u
V=$1
WS=/tmp/r8-mut
CMDS=$WS/crates/creance/src/cmds/vm.rs
GATE=$WS/crates/creance-gate/src/gate/mod.rs

mutate() {
  path=$1; old=$2; new=$3
  python3 -I - "$path" "$old" "$new" <<'PY'
import pathlib, sys
p = pathlib.Path(sys.argv[1]); old = sys.argv[2]; new = sys.argv[3]
text = p.read_text()
n = text.count(old)
if n != 1:
    sys.exit(f"MUTATION REFUSED: matches {n} times")
p.write_text(text.replace(old, new))
PY
  rc=$?
  [ $rc -ne 0 ] && exit $rc
  echo "mutated: $path"
}

case "$V" in
  clean) ;;
  # r11 v2 again: a try that did not take ends the asking.
  v2) mutate "$CMDS" '        if taken() {
            return true;
        }
        pause();
' '        if taken() {
            return true;
        }
        return false;
';;
  # r11 v6 again: a loop counted in tries again, the window ignored.
  v6) mutate "$CMDS" '    while std::time::Instant::now() < until {
' '    for _ in 0..40 {
';;
  # r11 v8 again: one try waits a minute.
  v8) mutate "$CMDS" '        GATE_SYNC_BUDGET,
    )
    .is_ok()' '        std::time::Duration::from_secs(60),
    )
    .is_ok()';;
  # r25 m1: the window boundary is inclusive (off-by-one; expected GREEN —
  # documents that the bound is an approximation, nothing pins the strict
  # comparison).
  m1) mutate "$CMDS" '    while std::time::Instant::now() < until {
' '    while std::time::Instant::now() <= until {
';;
  # r25 m2: up's landing grows the forwarder restart the watchdog's push
  # has (the up/watchdog divergence, inverted). Expected RED on the pin
  # material_lands_private_and_only_its_own_write_decides.
  m2) mutate "$CMDS" '        &creance_gate::gate::control_material(tcp_port, token),
        ":",
    )' '        &creance_gate::gate::control_material(tcp_port, token),
        "touch \"$HOME/.creance-vsock\"; systemctl --user restart creance-gatewire 2>/dev/null || true",
    )' ;;
  *) echo "unknown variant $V"; exit 2;;
esac

export RUSTUP_HOME=/Users/shenyiyu/Documents/devin/creance-audit/.toolchain/rustup
export CARGO_HOME=/Users/shenyiyu/Documents/devin/creance-audit/.toolchain/cargo
PATH=/Users/shenyiyu/Documents/devin/creance-audit/.toolchain/cargo/bin:$PATH
export CARGO_TARGET_DIR=/tmp/r8-mut-target
cd "$WS" || exit 1
cargo test -p creance --lib -- \
  cmds::vm::tests::guest_calls_name_a_budget_when_the_default_does_not_fit \
  cmds::vm::tests::the_gate_material_is_asked_for_until_the_guest_takes_it \
  2>&1 | tail -6
echo "--- gate crate pins ---"
cargo test -p creance-gate --lib -- gate::tests::material_lands_private_and_only_its_own_write_decides \
  2>&1 | tail -4
