#!/usr/bin/python3 -I
"""Applies ONE mutation to the copied workspace. Every replacement is an
exact literal and has to match exactly once, or the variant is refused."""
import pathlib
import sys

variant, ws = sys.argv[1], pathlib.Path(sys.argv[2])
CMDS = ws / "crates/creance/src/cmds/vm.rs"

VARIANTS = {
    # v1: the transport's word decides again (F-158).
    "v1": (CMDS, "    creance_vm::vm::guest_script_ok_within(\n        profile,", "    creance_vm::vm::guest_script_within(\n        profile,"),
    # v2: one try that did not take ends the asking.
    "v2": (CMDS, "        if taken() {\n            return true;\n        }\n        pause();\n", "        if taken() {\n            return true;\n        }\n        return false;\n"),
    # v3: the asking lasts one try's budget.
    "v3": (CMDS, "    until_taken(\n        GATE_SYNC_WINDOW,\n", "    until_taken(\n        GATE_SYNC_BUDGET,\n"),
    # v4: no pause between tries.
    "v4": (CMDS, "        pause();\n    }\n    false\n}", "    }\n    false\n}"),
    # v5: the window is minutes again.
    "v5": (CMDS, "const GATE_SYNC_WINDOW: std::time::Duration = std::time::Duration::from_secs(20);", "const GATE_SYNC_WINDOW: std::time::Duration = std::time::Duration::from_secs(300);"),
    # v6: a loop counted in tries again, the window ignored.
    "v6": (CMDS, "    while std::time::Instant::now() < until {\n", "    for _ in 0..40 {\n"),
    # v7: the window is read backwards: not one try is made.
    "v7": (CMDS, "    while std::time::Instant::now() < until {\n", "    while std::time::Instant::now() > until {\n"),
    # v8: one try waits a minute.
    "v8": (CMDS, "        GATE_SYNC_BUDGET,\n    )\n    .is_ok()", "        std::time::Duration::from_secs(60),\n    )\n    .is_ok()"),
}

if variant == "clean":
    sys.exit(0)
path, old, new = VARIANTS[variant]
text = path.read_text()
if text.count(old) != 1:
    sys.exit(f"{variant}: {path.name}: the literal matches {text.count(old)} times, not once")
path.write_text(text.replace(old, new))
