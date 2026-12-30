#![cfg(target_os = "linux")]

#[test]
fn service_kit_is_self_contained_and_never_opens_the_profile() {
    use std::{
        io::Write,
        process::{Command, Stdio},
    };
    let config = std::env::temp_dir()
        .join(format!("creance-kit-{}", creance_vm::token()))
        .join("config.json");
    let output = Command::new(env!("CARGO_BIN_EXE_creance"))
        .env("CREANCE_CONFIG", &config)
        .arg("desktop-service-kit")
        .output()
        .unwrap();
    assert!(output.status.success(), "{:?}", output.stderr);
    assert!(!config.parent().unwrap().exists());
    let mut child = Command::new("python3")
        .args([
            "-IB",
            "-c",
            r#"
import sys
from pathlib import Path
import ast
s, probe = sys.stdin.read().split("\n---PROBE---\n")
kit = {'__name__':'kit'}
exec(compile(s, '<desktop-service-kit>', 'exec'), kit)
setup = kit['payload']()
for name in ('installer.py','request','trust.json'):
    assert (Path('../creance-vm/src/desktop')/name).read_text()+'\n' in setup
assert '@SESSION@' in setup and '@REQUEST@' not in setup
# Compare the real generated shell payload without executing any guest checks here.
assert probe.startswith("/usr/bin/python3 -IB - <<'CREANCE_VERIFY'\n")
assert probe.endswith("\nCREANCE_VERIFY\n")
body = probe.split("\n", 1)[1].removesuffix("\nCREANCE_VERIFY\n")
call = ast.parse(body).body[-1].value.args[0]
assert call.func.id == 'verify_live'
units, expected = map(ast.literal_eval, call.args[1:])
for tag in ('SERVICE', 'SOCKET', 'DESKTOP_ARMOR'):
    assert kit['section'](setup, tag) == kit['section'](units, tag)
assert expected == kit['digests'](kit['service_files'](setup))

"#,
        ])
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    stdin.write_all(&output.stdout).unwrap();
    writeln!(stdin, "\n---PROBE---").unwrap();
    stdin
        .write_all(creance_vm::provision::desktop_service_probe().as_bytes())
        .unwrap();
    drop(stdin);
    assert!(child.wait().unwrap().success());
}
