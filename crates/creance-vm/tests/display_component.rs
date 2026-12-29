#![cfg(target_os = "linux")]
// Only a temporary HOME and a private stand-in for /usr/local/bin.
use creance_vm::display::{SELECT, inspect, update};
use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::Path;
use std::process::Command;

fn run(home: &Path, script: &str) -> std::process::Output {
    let script = script.replace("/usr/local/bin/creance-display", r#"$HOME/system"#);
    Command::new("/bin/bash")
        .env_clear()
        .env("HOME", home)
        .env("PATH", "/usr/bin:/bin")
        .args(["--norc", "-c", &script])
        .output()
        .unwrap()
}

fn status(home: &Path, state: &str, allowed: bool) -> String {
    let out = run(home, &inspect());
    assert!(out.status.success(), "{out:?}");
    let text = String::from_utf8(out.stdout).unwrap();
    let fields: Vec<_> = text.split_whitespace().collect();
    assert_eq!(fields.len(), 3, "{text}");
    assert_eq!(fields[0], state);
    assert_eq!(fields[1], if allowed { "yes" } else { "no" });
    assert_eq!(fields[2].len(), 64);
    fields[2].into()
}

#[test]
fn offline_display_update_preserves_live_binary_on_failure_and_rejects_replays() {
    let home = std::env::temp_dir().join(format!("display home {}", creance_vm::token()));
    fs::create_dir(&home).unwrap();
    let system = home.join("system");
    let path = home.join(".creance-display/creance-display");
    let missing = status(&home, "missing", true);
    assert!(!path.exists());
    let original = "#!/bin/sh\n[ \"$1\" = --check ]\n";
    fs::write(&system, original).unwrap();
    fs::set_permissions(&system, fs::Permissions::from_mode(0o755)).unwrap();
    let old = status(&home, "outdated", true);
    assert_ne!(old, missing);
    assert!(!run(&home, &update(&missing).unwrap()).status.success());
    assert!(!path.exists());
    assert!(update("$(touch bad)").is_err());
    let script = update(&old).unwrap();
    let fail = script.replace("/usr/bin/gcc -std", "/bin/false -std");
    assert!(!run(&home, &fail).status.success());
    assert_eq!(status(&home, "outdated", true), old);
    let out = run(&home, &script);
    assert!(out.status.success(), "{out:?}");
    let new = status(&home, "current", false);
    let binary = fs::read(&path).unwrap();
    assert_ne!(old, new);
    assert!(!run(&home, &script).status.success());
    assert!(!run(&home, &update(&new).unwrap()).status.success());
    let check = run(&home, &format!("{SELECT}\n\"$display_program\" --revision"));
    assert_eq!(
        check.stdout,
        format!("display-{}\n", creance_vm::display::revision()).as_bytes()
    );
    assert_eq!(fs::read(&path).unwrap(), binary);
    assert_eq!(fs::read_to_string(&system).unwrap(), original);
    fs::write(&path, "#!/bin/sh\ntouch \"$HOME/ran-unverified\"\n").unwrap();
    status(&home, "unavailable", false);
    assert!(!home.join("ran-unverified").exists());
    fs::remove_file(&path).unwrap();
    symlink(&system, &path).unwrap();
    status(&home, "unavailable", false);
    assert!(!run(&home, &script).status.success());
    assert!(path.is_symlink());
    assert_eq!(fs::read_to_string(&system).unwrap(), original);
    fs::remove_dir_all(home).unwrap();
}
