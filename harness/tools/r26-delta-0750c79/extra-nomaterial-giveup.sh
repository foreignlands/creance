#!/bin/sh
# Round-9 behavior probe: adds ONE test to a scratch copy of the pinned
# workspace and runs it. The test documents (does not change production
# code) the deterministic path a session user has to the owner's gate:
# NoMaterial is repaired on the first probe and every re-push spends the
# shared repair budget, so deleting ~/.creance-wire four times closes the
# gate. The scratch copy is /tmp/r9-mut/ws-extra; nothing in the repo moves.
set -eu
REPO=${REPO:-/Users/shenyiyu/Documents/devin/creance-audit}
WS=/tmp/r9-mut/ws-extra
HERE=$(cd "$(dirname "$0")" && pwd)
export CARGO_TARGET_DIR=/tmp/r9-mut/target
rm -rf "$WS"; mkdir -p "$WS"
( cd "$REPO" && git archive HEAD crates Cargo.toml Cargo.lock ) | tar -x -C "$WS"
find "$WS/crates" -name '*.rs' -exec touch {} +
/usr/bin/python3 -I - "$WS" <<'PY'
import pathlib, sys
probe = pathlib.Path(sys.argv[1]) / "crates/creance-gate/src/gate/probe.rs"
text = probe.read_text()
test = '''
    #[test]
    fn a_guest_who_keeps_losing_its_material_spends_the_shared_budget() {
        // Round-9 audit probe (no production change): NoMaterial is repaired
        // on the FIRST probe (no second opinion needed) and every re-push
        // spends the repair budget the route and tunnel faults share. A
        // session user who deletes ~/.creance-wire after every landing can
        // keep the fault up forever — and the fourth deletion finds the
        // budget spent, so the watchdog is told to close the gate.
        let mut ps = ProbeState::default();
        let mut at = Instant::now();
        for heals in 1..=ps.policy.max_heals {
            at += Duration::from_secs(30); // heal_spacing is 20s
            let t = judge(&mut ps, 0, GuestVerdict::NoMaterial, at);
            assert!(t.repush && !t.give_up, "deletion {heals}: re-sent");
        }
        assert!(
            ps.exhausted(0),
            "the re-pushes spent the whole per-authorization budget"
        );
        at += Duration::from_secs(30);
        let t = judge(&mut ps, 0, GuestVerdict::NoMaterial, at);
        assert!(
            t.give_up && !t.repush,
            "the fourth deletion closes the owner's gate"
        );
    }
'''
assert text.count("a_late_answer_of_an_earlier_authorization_displaces_nothing") == 1
probe.write_text(text.rstrip()[:-1].rstrip() + "\n" + test + "}\n")
PY
cd "$WS"
cargo test -p creance-gate --lib -- gate::probe::tests::a_guest_who_keeps_losing_its_material_spends_the_shared_budget 2>&1 | tail -5
