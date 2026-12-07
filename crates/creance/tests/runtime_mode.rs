//! CLI coverage for the persistent runtime-mode surface. The subprocesses
//! carry their own environment, so override precedence is tested without
//! mutating the test process.

mod util;

use std::process::Command;

fn run(config_path: &str, args: &[&str], envs: &[(&str, &str)]) -> std::process::Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_creance"));
    cmd.env("CREANCE_CONFIG", config_path).args(args);
    for (key, value) in envs {
        cmd.env(key, value);
    }
    cmd.output().unwrap()
}

#[cfg(target_os = "linux")]
#[test]
fn runtime_mode_persists_sealed_pair_and_restores_canonical_default() {
    let (profile, config_path) = util::fresh_profile();

    let out = run(&config_path, &["runtime-mode"], &[]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("persistent runtime_network=nat control_transport=ip"),
        "{stdout}"
    );
    assert!(
        stdout.contains("next boot network=nat control=ip env_overrides=none"),
        "{stdout}"
    );

    let out = run(&config_path, &["runtime-mode", "none"], &[]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let raw = std::fs::read_to_string(&config_path).unwrap();
    let json: serde_json::Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(json["runtime_network"], "none");
    assert_eq!(json["control_transport"], "vsock");
    creance_vm::private::check_private_file(&config_path).unwrap();

    // The network-shape override is QEMU-specific and intentionally ignored
    // on macOS; keep that assertion on the platform whose backend consumes it.
    #[cfg(target_os = "linux")]
    {
        let out = run(
            &config_path,
            &["runtime-mode"],
            &[
                ("CREANCE_QEMU_RUNTIME_NETWORK", "nat"),
                ("CREANCE_CONTROL_TRANSPORT", "ip"),
            ],
        );
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(
            stdout.contains("persistent runtime_network=none control_transport=vsock"),
            "{stdout}"
        );
        assert!(
            stdout.contains("next boot network=nat control=ip env_overrides=network+control"),
            "{stdout}"
        );
    }

    let out = run(&config_path, &["runtime-mode", "nat"], &[]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let raw = std::fs::read_to_string(&config_path).unwrap();
    let json: serde_json::Value = serde_json::from_str(&raw).unwrap();
    assert!(json.get("runtime_network").is_none(), "{raw}");
    assert!(json.get("control_transport").is_none(), "{raw}");

    let out = run(&config_path, &["runtime-mode", "bogus"], &[]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("runtime-mode 只支持 nat/none"));

    std::fs::remove_dir_all(profile).unwrap();
}

#[cfg(target_os = "macos")]
#[test]
fn runtime_mode_none_is_rejected_on_macos() {
    let (profile, config_path) = util::fresh_profile();
    let out = run(&config_path, &["runtime-mode", "none"], &[]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("macOS/Lima"));
    let raw = std::fs::read_to_string(&config_path).unwrap();
    assert!(!raw.contains("runtime_network"), "{raw}");

    let out = run(&config_path, &["runtime-mode"], &[]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        String::from_utf8_lossy(&out.stdout)
            .contains("persistent runtime_network=nat control_transport=ip")
    );
    std::fs::remove_dir_all(profile).unwrap();
}
