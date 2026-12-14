#!/usr/bin/python3 -I
"""Round-9 re-run of the r13 mutation matrix on the PINNED commit, plus three
new mutants the round-9 review added (x1 landed-slot overwrite guard, x2
in-flight clearing, x3 give-up without a budget check). Every replacement is
an exact literal and must match exactly once, or the variant is refused."""
import pathlib
import sys

variant, ws = sys.argv[1], pathlib.Path(sys.argv[2])
PROBE = ws / "crates/creance-gate/src/gate/probe.rs"
CORE = ws / "crates/creance-gate/src/gate/core.rs"
TUNNEL = ws / "crates/creance-vm/src/tunnel.rs"

VARIANTS = {
    # c1: one probe's word is enough to touch something (F-160 reverted).
    "c1": (PROBE, "&& (said >= self.policy.confirm || !needs_a_second)", "&& (said >= 1 || !needs_a_second)"),
    # c3: a streak carries over from one verdict to a different one.
    "c3": (PROBE, "                if said_epoch == epoch && said_verdict == verdict =>\n", "                if said_epoch == epoch =>\n"),
    # c4: a streak carries over from one authorization to the next.
    "c4": (PROBE, "                if said_epoch == epoch && said_verdict == verdict =>\n", "                if said_verdict == verdict =>\n"),
    # c7: never told to give up (F-159 reverted, the close half).
    "c7": (PROBE, "                    tick.give_up = true;\n", "                    tick.give_up = false;\n"),
    # c8: a dead tunnel "repaired" by restarting the guest's core.
    "c8": (PROBE, "Fault::Path => tick.retunnel = true,", "Fault::Path => tick.restart = true,"),
    # c9: the tunnel path is counted and nothing else (the round-8 behavior).
    "c9": (PROBE, "GuestVerdict::CoreDown | GuestVerdict::NoTunnel => Some((Fault::Path, true)),", "GuestVerdict::CoreDown | GuestVerdict::NoTunnel => None,"),
    # c12: the tunnel's port refusing is not told apart.
    "c12": (PROBE, "  7) say notunnel ;;\n", "  7) say coredown ;;\n"),
    # x1: a later same-epoch answer may not displace an earlier one — the
    # landed-slot guard. Round 9: does any test pin which of two answers
    # racing for the single slot wins?
    "x1": (PROBE, "            .is_none_or(|landed| landed.epoch <= observed.epoch)", "            .is_none_or(|landed| landed.epoch < observed.epoch)"),
    # x2: a landed answer no longer clears the in-flight marker. Round 9:
    # the stale-landing clearing that lets a written-off probe's answer
    # free the CURRENT probe's slot — is the cadence pinned at all?
    "x2": (PROBE, "        {\n            self.in_flight = None;\n        }\n", "        {\n            // x2\n        }\n"),
    # x3: give-up fires without the budget being spent. Round 9: what
    # stops the gate from closing on the FIRST confirmed fault?
    "x3": (PROBE, "                } else if self.exhausted(epoch) {\n                    tick.give_up = true;\n                }", "                } else {\n                    tick.give_up = true;\n                }"),
    # w1: told to give up, the gate stays open (F-159 reverted, close half).
    "w1": (CORE, "                        if tick.give_up {\n                            watchdog.close_with(&mut inner, WIRE_GIVE_UP);", "                        if false && tick.give_up {\n                            watchdog.close_with(&mut inner, WIRE_GIVE_UP);"),
    # w2: the tunnel is left alone (F-159 reverted, repair half).
    "w2": (CORE, "                        creance_vm::tunnel::stop_now(&watchdog.profile_dir);\n", "                        let _ = tick.retunnel;\n"),
    # s1: a polite stop instead of an outright one.
    "s1": (TUNNEL, "            libc::kill(entry.pid, libc::SIGKILL);", "            libc::kill(entry.pid, libc::SIGTERM);"),
    # s2: whatever the pid file names is killed, proof or no proof.
    "s2": (TUNNEL, "    if let Some(entry) = pidfile::load(&pid_file)\n        && pidfile::entry_alive(&entry)\n    {\n", "    if let Some(entry) = pidfile::load(&pid_file) {\n"),
}

if variant == "clean":
    sys.exit(0)
path, old, new = VARIANTS[variant]
text = path.read_text()
if text.count(old) != 1:
    sys.exit(f"{variant}: {path.name}: the literal matches {text.count(old)} times, not once")
path.write_text(text.replace(old, new))
