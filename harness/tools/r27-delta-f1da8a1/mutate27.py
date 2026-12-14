#!/usr/bin/env python3
"""r27 mutation specs — round 10, delta over f1da8a1 (fix commit 33f8463).

Each spec is (file, old, new) with `old` required to match EXACTLY ONCE —
the runner refuses to touch a file otherwise. Mutants probe the ninth
audit's fixes F-165..F-172 and the F-168 watchdog guard; every mutation
is a one-way trip back to the behaviour the fix replaced (or a removal of
a guard), so a green suite on a mutant means the pinned test is dead.

Usage: mutate27.py apply <id>   -> mutate the working tree
       mutate27.py restore <id> -> restore from the exact-match check
       mutate27.py check <id>   -> exit 0 iff `old` matches exactly once
"""
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]

G = "crates/creance-gate/src/gate/"
V = "crates/creance-vm/src/"
C = "crates/creance/src/"

MUTANTS = {
    # F-167: the restart script's discipline
    "m01": (G + "probe.rs",
            'pkill -x -u "$(id -u)" creance-egress 2>/dev/null',
            'pkill -u "$(id -u)" creance-egress 2>/dev/null'),
    "m02": (G + "probe.rs",
            'pkill -KILL -x -u "$(id -u)" creance-egress 2>/dev/null\nexit 0',
            'exit 0'),
    "m03": (G + "probe.rs",
            'pkill -KILL -x -u "$(id -u)" creance-egress',
            'pkill -KILL -u "$(id -u)" creance-egress'),
    "m04": (G + "probe.rs",
            "# 给核心两秒钟自己退；停住的、卡死的收不到也退不了，两秒钟后当场结束。\nsleep 2",
            "# 给核心两秒钟自己退；停住的、卡死的收不到也退不了，两秒钟后当场结束。\nsleep 0"),
    # F-170: the confirming form
    "m05": (G + "probe.rs",
            '{preamble}CREANCE_PROBE_CONFIRM=1\\n{}',
            '{preamble}{}'),
    "m06": (G + "probe.rs",
            'code=$(data_plane "$LONG")\n    [ "$code" = 200 ] && say slow',
            'code=$(data_plane "$LONG")\n    [ "$code" = 200 ] && say route'),
    "m07": (G + "probe.rs",
            'tunnel_step "$LONG"\n  rc=$?\n  # 这次走通了：是挤（slow），不是坏。\n  [ "$rc" = 0 ] && say slow',
            'tunnel_step "$LONG"\n  rc=$?\n  # 这次走通了：是挤（slow），不是坏。\n  [ "$rc" = 0 ] && say noroute'),
    # F-170: a squeezed path is no fault
    "m08": (G + "probe.rs",
            "GuestVerdict::Route | GuestVerdict::Slow | GuestVerdict::Unreachable => None,",
            "GuestVerdict::Route | GuestVerdict::Unreachable => None,\n        GuestVerdict::Slow => Some((Fault::Path, true)),"),
    # F-167 (found on the real machine): the wait after a repair
    "m09": (G + "probe.rs",
            "self.ticks = 0;\n                            self.due = if restart {",
            "self.due = if restart {"),
    # F-170: written off only after it can no longer be waiting
    "m10": (G + "probe.rs",
            "self.policy.stuck + 4 * self.policy.confirm_wait",
            "self.policy.stuck + 2 * self.policy.confirm_wait"),
    # F-166: the re-send keeps its own clock
    "m11": (G + "probe.rs",
            "pub fn may_repush(&self, epoch: u64, now: Instant) -> bool {\n        self.repush_epoch != Some(epoch)\n            || self\n                .last_repush\n                .is_none_or(|t| now.duration_since(t) >= self.policy.heal_spacing)\n    }",
            "pub fn may_repush(&self, epoch: u64, now: Instant) -> bool {\n        self.repush_epoch != Some(epoch)\n            || self\n                .last_repush\n                .is_none_or(|t| now.duration_since(t) >= Duration::from_secs(3600))\n    }"),
    # F-168: a close is once
    "m12": (G + "mod.rs",
            "fn close(&mut self, reason: &str) {\n        if self.state == GateState::Closed {\n            return;\n        }",
            "fn close(&mut self, reason: &str) {"),
    # F-169: a stopped tunnel is reaped
    "m13": (V + "tunnel.rs",
            "if let Some(entry) = pidfile::signal(&pid_file, libc::SIGKILL) {\n        pidfile::reap_later(entry);\n    }",
            "pidfile::signal(&pid_file, libc::SIGKILL);"),
    "m14": (V + "pidfile.rs",
            "let still_ours =\n                entry.started.is_empty() || process_start_token(entry.pid) == entry.started;",
            "let still_ours = true\n                || process_start_token(entry.pid) == entry.started;"),
    "m15": (V + "pidfile.rs",
            "pub(crate) fn signal(path: &str, signal: i32) -> Option<Entry> {\n    let entry = load(path)?;\n    if entry_alive(&entry) {",
            "pub(crate) fn signal(path: &str, signal: i32) -> Option<Entry> {\n    let entry = load(path)?;\n    if signal_alive(entry.pid) {"),
    # F-172: the installer's download is sealed
    "m16": (C + "agents.rs",
            '"curl -q --noproxy \'*\' -fsSL --connect-timeout 30 -m 120 -o \\"$f\\" "',
            '"curl -fsSL --connect-timeout 30 -m 120 -o \\"$f\\" "'),
    # F-168: the watchdog re-checks the snapshot's authorization
    "m17": (G + "core.rs",
            "if !inner.open_under(epoch) {\n                            continue;\n                        }\n                        if let Some(verdict) = tick.judged {",
            "if let Some(verdict) = tick.judged {"),
}


def spec(mid):
    if mid not in MUTANTS:
        sys.exit(f"unknown mutant {mid}")
    return MUTANTS[mid]


def target(mid):
    return ROOT / spec(mid)[0]


def check(mid):
    f, old, _ = spec(mid)
    text = target(mid).read_text()
    n = text.count(old)
    if n != 1:
        sys.exit(f"{mid}: literal matches {n} times in {f} (want 1)")


def apply(mid):
    check(mid)
    f, old, new = spec(mid)
    p = target(mid)
    p.write_text(p.read_text().replace(old, new))
    print(f"{mid}: applied to {f}")


def restore(mid):
    f, old, new = spec(mid)
    p = target(mid)
    text = p.read_text()
    if text.count(new) != 1:
        sys.exit(f"{mid}: mutant text not found as expected; refusing to blind-replace")
    p.write_text(text.replace(new, old))
    print(f"{mid}: restored {f}")


if __name__ == "__main__":
    cmd, mid = sys.argv[1], sys.argv[2]
    {"apply": apply, "restore": restore, "check": check}[cmd](mid)
