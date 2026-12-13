#!/bin/sh
# r7 mutation runner — audits the 03c4490 fix batch from angles the main
# session's 33 (mutation-r8) did not cover. One textual mutation per run in
# a scratch copy of the workspace; only a red that names the intended test
# counts; a compile failure or a hang counts for nothing. (r7-l2 —
# ended_well loses its success guard — was dropped: identical to the main
# session's c6, already red on a_script_that_did_not_end_well.)
#
#   r7-l1  landing readback `=` -> `!=`        (marker on a failed landing)
#   r7-l3  push loses `&& gate.still_owner()`  (superseded daemon writes marker)
#   r7-p1  `usermod -s /bin/sh` deleted        (login shell stays bash)
#   r7-p2  `umask 077` dropped from the landing (expected GREEN: guard gap)
#   r7-s1  workbench `env -u SSH_CLIENT` misnames the var (startup file door)
#   r7-q1  `ControlMaster=no`/`ControlPath=none` dropped (expected GREEN: gap)
#
# Usage: REPO=<worktree root> sh runs-r7.sh <variant>
set -eu
REPO=${REPO:?REPO=<worktree root>}
MUT=/tmp/creance-mut-r7
WS=$MUT/ws
V=$WS/crates/creance-vm/src
C=$WS/crates/creance/src
G=$WS/crates/creance-gate/src/gate

variant=${1:?usage: runs-r7.sh <variant>}
rm -rf "$WS"
mkdir -p "$WS"
cp -Rc "$REPO/crates" "$WS/crates"
cp "$REPO/Cargo.toml" "$REPO/Cargo.lock" "$WS/"
mkdir -p "$WS/ui"
cp -Rc "$REPO/ui/src" "$WS/ui/src"
cp -Rc "$REPO/ui/dist" "$WS/ui/dist"
find "$WS/crates" -name '*.rs' -exec touch {} +

case "$variant" in
  r7-l1) PKG=creance-gate; FILTER=the_marker_follows
    perl -0pi -e 's/\\" = \\"/\\" != \\"/' "$G/core.rs" ;;
  r7-l3) PKG=creance-gate; FILTER=push
    perl -0pi -e 's/ && gate\.still_owner\(\)//' "$G/core.rs" ;;
  r7-p1) PKG=creance-vm; FILTER=provision::tests
    perl -0pi -e 's/^usermod -s \/bin\/sh \{username\} 2>\/dev\/null \|\| true\n//m' "$V/provision.rs" ;;
  r7-p2) PKG=creance-gate; FILTER=the_marker_follows
    perl -0pi -e 's/\{before\}umask 077; \{write\}/{before}{write}/' "$G/core.rs" ;;
  r7-s1) PKG=creance; FILTER=the_shell_the_workbench
    perl -0pi -e 's/"SSH_CLIENT",/"SSH_CLIENT_WAS_HERE",/' "$C/serve.rs" ;;
  r7-q1) PKG=creance-vm
    /usr/bin/python3 - "$V/vm.rs" <<'PY'
import pathlib, sys
p = pathlib.Path(sys.argv[1]); s = p.read_text()
old = '        .arg("-o")\n        .arg("ControlMaster=no")\n        .arg("-o")\n        .arg("ControlPath=none")\n'
assert s.count(old) == 1, s.count(old)
p.write_text(s.replace(old, ""))
PY
    ;;
  r7-clean) PKG= ;;
  *) echo "unknown variant $variant" >&2; exit 2 ;;
esac

if [ "$variant" != r7-clean ]; then
  changed=0
  for f in "$V/vm.rs" "$V/provision.rs" "$C/serve.rs" "$G/core.rs"; do
    cmp -s "$f" "$REPO/${f#$WS/}" || changed=1
  done
  [ "$changed" = 1 ] || { echo "[$variant] MUTATION DID NOT APPLY" >&2; exit 3; }
fi

cd "$WS"
export CARGO_TARGET_DIR=$MUT/target
run() {
  cargo test -q -p "$1" --lib ${2:+"$2"} > "$MUT/out-$variant.log" 2>&1 || true
  sed -n '/^failures:$/,/^test result/p' "$MUT/out-$variant.log" | grep -E "^    [a-z_:0-9]*::[a-z_:0-9]+$" | sed "s/^    /[$variant] red: /"
  grep -E "^test result:|^error(\[|:)" "$MUT/out-$variant.log" | sed "s/^/[$variant] /"
}
if [ "$variant" = r7-clean ]; then
  run creance-gate the_marker_follows
  run creance-gate push
  run creance-vm provision::tests
  run creance the_shell_the_workbench
else
  run "$PKG" ${FILTER:+"$FILTER"}
fi
