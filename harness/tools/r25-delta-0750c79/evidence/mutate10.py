#!/usr/bin/python3 -I
"""Applies ONE mutation to the copied workspace. Every replacement is an
exact literal and has to match exactly once, or the variant is refused."""
import pathlib
import sys

variant, ws = sys.argv[1], pathlib.Path(sys.argv[2])
VM = ws / "crates/creance-vm/src/vm.rs"
CORE = ws / "crates/creance-gate/src/gate/core.rs"
CMDS = ws / "crates/creance/src/cmds/vm.rs"

O = '        .arg("-o")\n'
VARIANTS = {
    # s1: the connection reads the host's configuration again.
    "s1": (VM, '    cmd.arg("-F").arg("/dev/null");\n', ""),
    # s2, s3: control sockets come back (F-157).
    "s2": (VM, O + '        .arg("ControlMaster=no")\n', ""),
    "s3": (VM, O + '        .arg("ControlPath=none")\n', ""),
    # s4 … s7: something of the host follows the connection into the guest.
    "s4": (VM, O + '        .arg("ForwardAgent=no")\n', ""),
    "s5": (VM, O + '        .arg("ForwardX11=no")\n', ""),
    "s6": (VM, O + '        .arg("PermitLocalCommand=no");', "        ;"),
    "s7": (VM, O + '        .arg("ForwardX11Trusted=no")\n', ""),
    # g1: the material is written under the session's umask (F-156).
    "g1": (CORE, '"{before}umask 077; {write} >', '"{before}{write} >'),
    # g2: a write nobody read back counts as landed (F-150).
    "g2": (CORE, ' && [ \\"$(cat \\"{file}\\")\\" = \\"$({write})\\" ] && {{ {after}; }}"', ' && {{ {after}; }}"'),
    # v1: the transport's word decides again (F-158).
    "v1": (CMDS, "    creance_vm::vm::guest_script_ok_within(\n        profile,", "    creance_vm::vm::guest_script_within(\n        profile,"),
    # v2: one try that did not take ends the asking.
    "v2": (CMDS, "        if taken() {\n            return true;\n        }\n        pause();\n", "        if taken() {\n            return true;\n        }\n        return false;\n"),
    # v3: `up` asks once.
    "v3": (CMDS, "\n        40,\n", "\n        1,\n"),
    # v5: no pause between tries.
    "v5": (CMDS, "        pause();\n    }\n    false\n}", "    }\n    false\n}"),
}

if variant == "clean":
    sys.exit(0)
path, old, new = VARIANTS[variant]
text = path.read_text()
if text.count(old) != 1:
    sys.exit(f"{variant}: {path.name}: the literal matches {text.count(old)} times, not once")
path.write_text(text.replace(old, new))
