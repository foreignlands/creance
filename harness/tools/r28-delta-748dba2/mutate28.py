#!/usr/bin/python3 -I
"""r28: independent redo of the round-10 follow-up mutations (F-173..F-177),
against the pinned tree 4ba31ed extracted to /tmp/r28-ws.

Same anchors the main session used (verified by hand against 4ba31ed), a
subset that covers every finding: k1 (F-174's old survivor), s1/s4/s5 (F-173),
g1/g2 (F-177), r1/r2 (F-175), f1 (F-176). Exact literals, must match once.

usage:
  mutate28.py check /tmp/r28-ws      # count anchors
  mutate28.py <variant> /tmp/r28-ws  # apply
  mutate28.py clean /tmp/r28-ws      # restore from git (archive copy = pristine)
"""
import pathlib
import subprocess
import sys

args = sys.argv[1:]
check = bool(args) and args[0] == "--check"
if check:
    args = args[1:]
variant, ws = (None, pathlib.Path(args[0])) if check else (args[0], pathlib.Path(args[1]))

PROBE = ws / "crates/creance-gate/src/gate/probe.rs"
CORE = ws / "crates/creance-gate/src/gate/core.rs"
PID = ws / "crates/creance-vm/src/pidfile.rs"
TUN = ws / "crates/creance-vm/src/tunnel.rs"
REGION = ws / "crates/creance-proxy/src/region.rs"

ESCALATE = "            &if f.slow_rounds >= policy.slow_rounds {\n"

VARIANTS = {
    # F-174: drop the start-token check in pidfile::signal (round 10's m15).
    "k1": (PID, "    if entry_alive(&entry) {\n        unsafe {\n            libc::kill(entry.pid, signal);",
           "    if signal_alive(entry.pid) {\n        unsafe {\n            libc::kill(entry.pid, signal);"),
    # F-173: a fault answered by slow is not counted.
    "s1": (PROBE, "                if was_a_fault {\n", "                if was_a_fault && false {\n"),
    # F-173: the shape is never named.
    "s4": (PROBE, ESCALATE, "            &if false && f.slow_rounds >= policy.slow_rounds {\n"),
    # F-173: the cause is asserted again.
    "s5": (PROBE, "可能是下载占满了通路", "多半是下载把通路占满"),
    # F-177: the close picks the wrong reason.
    "g1": (CORE, "let reason = if tick.fault == Some(Fault::Route) {", "let reason = if tick.fault == Some(Fault::Path) {"),
    # F-177: the give-up carries no fault.
    "g2": (PROBE, "                            tick.fault = Some(fault);\n", ""),
    # F-175: pidfile::stop does not reap.
    "r1": (PID, "    if let Some(entry) = signal(path, libc::SIGTERM) {\n        reap_later(entry);\n    }\n",
           "    if let Some(entry) = signal(path, libc::SIGTERM) {\n        let _ = entry;\n    }\n"),
    # F-175: reap_orphans does not reap.
    "r2": (TUN, "                pidfile::reap_later(pidfile::Entry {\n                    pid,\n                    started: String::new(),\n                });\n", ""),
    # F-176: an unknown flag pair ends the name again.
    "f1": (REGION, "            else {\n                continue;\n            };", "            else {\n                return None;\n            };"),
}

if check:
    bad = 0
    for name in sorted(VARIANTS):
        path, old, _ = VARIANTS[name]
        n = path.read_text(encoding="utf-8").count(old)
        print(f"{name}: {n}")
        bad += n != 1
    sys.exit(1 if bad else 0)

if variant == "clean":
    for path in {p for p, _, _ in VARIANTS.values()}:
        rel = path.relative_to(ws)
        subprocess.run(["git", "checkout", "--", str(rel)], cwd=ws, check=False)
    sys.exit(0)

path, old, new = VARIANTS[variant]
text = path.read_text(encoding="utf-8")
n = text.count(old)
if n != 1:
    sys.exit(f"{variant}: {path.name}: the literal matches {n} times, not once")
path.write_text(text.replace(old, new), encoding="utf-8")
