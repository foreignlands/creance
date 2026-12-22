//! Exercise both CLI identity writers without access to real VM tools.
#![cfg(all(target_os = "linux", target_arch = "x86_64"))]
use creance_vm::{config, guestprofile::Profile, qemu, vm};
use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::Command;

struct Fixture {
    root: PathBuf,
    instance: PathBuf,
    base: PathBuf,
}

const RESET: &[&str] = &["identity-reset"];
const SWITCH: &[&str] = &["persona-use", "other"];
const OPERATIONS: &str = "state/operations.json";

impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("switch-{}", &creance_vm::token()[..12]));
        let profile = root.to_str().unwrap();
        let workspace = root.join("workspace");
        let state = root.join("state");
        fs::create_dir_all(&workspace).unwrap();
        fs::write(workspace.join("host"), "preserve host").unwrap();
        fs::write(
            root.join("environment.json"),
            serde_json::json!({"directory":workspace}).to_string(),
        )
        .unwrap();
        let mut cfg = config::default_config();
        config::write_private_config(root.join("custom.json").to_str().unwrap(), &cfg).unwrap();
        Profile::load_or_create(profile).unwrap();
        let name = vm::instance_name(profile, workspace.to_str().unwrap());
        let instance = state.join("qemu").join(&name);
        fs::create_dir_all(&instance).unwrap();
        fs::write(instance.join("instance.json"), serde_json::json!({
            "name":name, "version":1, "instance_id":"original", "ssh_local_port":22349,
            "memory_gib":8,"cpus":4,"disk_gib":24,"arch":"amd64","workspace":workspace,"created":"test"
        }).to_string()).unwrap();
        fs::write(instance.join("disk.qcow2"), b"guest data").unwrap();
        fs::write(instance.join("id_ed25519"), b"guest key fixture").unwrap();
        fs::write(state.join("fingerprint.txt"), cfg.guest_fingerprint()).unwrap();
        for name in [
            "environment-ready",
            "toolchain-missing",
            "security-check.json",
            "setup-progress",
        ] {
            fs::write(state.join(name), "old evidence").unwrap();
        }
        let base = PathBuf::from(qemu::image::base_image_path(
            state.to_str().unwrap(),
            qemu::ARCH,
        ));
        fs::create_dir_all(base.parent().unwrap()).unwrap();
        fs::write(&base, "base").unwrap();
        let other = root.join("bundles/other");
        fs::create_dir_all(&other).unwrap();
        cfg.name = "other".into();
        cfg.timezone = "Asia/Shanghai".into();
        config::write_private_config(other.join("config.json").to_str().unwrap(), &cfg).unwrap();
        Profile::load_or_create(other.to_str().unwrap()).unwrap();
        let tools = root.join("bin");
        fs::create_dir(&tools).unwrap();
        for name in [qemu::runner::qemu_binary(), "ssh", "curl", "pgrep"] {
            fs::write(tools.join(name), []).unwrap();
        }
        let fx = Self {
            root,
            instance,
            base,
        };
        fx.tool(
            "ssh-keygen",
            r#"printf dummy > "$8"
printf dummy > "$8.pub""#,
        );
        fx.tool(
            "qemu-img",
            r#"printf x >> calls
printf new > "$6""#,
        );
        fx
    }

    fn tool(&self, name: &str, body: &str) {
        let path = self.root.join("bin").join(name);
        let checks = if name == "qemu-img" && !body.contains("= info") {
            r#"case "$1" in
  info) printf '{"format":"qcow2","backing-filename":"%s","virtual-size":25769803776}' "$BASE"; exit 0 ;;
  check) exit 0 ;;
esac"#
        } else {
            ""
        };
        fs::write(&path, format!("#!/bin/sh\nset -eu\n{checks}\n{body}\n")).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
    }

    fn run(&self, args: &[&str], success: bool) -> String {
        let output = Command::new(env!("CARGO_BIN_EXE_creance"))
            .current_dir(&self.root)
            .env("HOME", &self.root)
            .env("CREANCE_CONFIG", self.root.join("custom.json"))
            .env("PATH", self.root.join("bin"))
            .env("BASE", &self.base)
            .env("OLD_DISK", self.instance.join("disk.qcow2"))
            .args(args)
            .output()
            .unwrap();
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(output.status.success(), success, "{args:?}: {text}");
        text
    }

    fn protected(&self) -> Vec<Option<Vec<u8>>> {
        let mut files = vec![
            self.instance.join("disk.qcow2"),
            self.instance.join("instance.json"),
            self.instance.join("id_ed25519"),
            self.base.clone(),
        ];
        files.extend(
            [
                "custom.json",
                "guest-profile.json",
                "proxy/sources.json",
                "workspace/host",
                "state/environment-ready",
                "state/fingerprint.txt",
                "state/setup-progress",
                "state/security-check.json",
                "state/toolchain-missing",
                OPERATIONS,
                "bundles/other/guest-profile.json",
                "bundles/other/config.json",
            ]
            .map(|n| self.root.join(n)),
        );
        files.iter().map(|p| fs::read(p).ok()).collect()
    }

    fn reject(&self, args: &[&str]) -> String {
        let before = self.protected();
        let result = self.run(args, false);
        assert_eq!(
            fs::read(self.instance.join("disk.qcow2")).ok().as_deref(),
            Some(&b"guest data"[..]),
            "original guest disk lost"
        );
        assert!(
            self.protected() == before,
            "host files, disk or evidence changed on failure"
        );
        assert!(!result.contains("已切换到"));
        result
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn apply_writes_only_the_explicit_config_and_preserves_its_default_named_neighbor() {
    let root = std::env::temp_dir().join(format!("custom-apply-{}", creance_vm::token()));
    let selected = root.join("custom.json");
    let neighbor = root.join("config.json");
    let mut cfg = config::default_config();
    config::write_private_config(selected.to_str().unwrap(), &cfg).unwrap();
    fs::write(&neighbor, b"unrelated content").unwrap();
    cfg.name = "from declaration".into();
    fs::write(
        root.join("declaration.json"),
        serde_json::json!({
            "version": 1, "identity_seed": "deterministic-test-seed", "config": cfg
        })
        .to_string(),
    )
    .unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_creance"))
        .current_dir(&root)
        .env("CREANCE_CONFIG", &selected)
        .env("HOME", &root)
        .env("PATH", root.join("no-tools"))
        .args(["apply", "--file", "declaration.json"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(fs::read_to_string(&neighbor).unwrap(), "unrelated content");
    assert_eq!(
        config::load(selected.to_str().unwrap()).unwrap().name,
        cfg.name
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn explicit_identity_operations_keep_their_config_grant_and_lock() {
    use creance::lifecycle::{Category, Environment, Operation, Stage, acquire};
    const CHILD: &str = "CREANCE_EXPLICIT_IDENTITY_TEST";
    let Some(root) = std::env::var_os(CHILD) else {
        let fx = Fixture::new();
        let ambient = fx.root.join("ambient/config.json");
        config::write_private_config(ambient.to_str().unwrap(), &config::default_config()).unwrap();
        let before = fs::read(&ambient).unwrap();
        let out = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "explicit_identity_operations_keep_their_config_grant_and_lock",
                "--nocapture",
            ])
            .current_dir(&fx.root)
            .env(CHILD, &fx.root)
            .env("CREANCE_CONFIG", &ambient)
            .env("HOME", &fx.root)
            .env("BASE", &fx.base)
            .env("PATH", fx.root.join("bin"))
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(fs::read(&ambient).unwrap(), before);
        assert_eq!(fs::read_dir(ambient.parent().unwrap()).unwrap().count(), 1);
        assert_eq!(fs::read(fx.root.join("calls")).unwrap(), b"xx");
        assert_eq!(fs::read(fx.instance.join("disk.qcow2")).unwrap(), b"new");
        assert!(!fx.root.join("config.json").exists());
        return;
    };
    let root = Path::new(&root);
    assert_eq!(root.parent(), Some(std::env::temp_dir().as_path()));
    let env = Environment::from_config(root.join("custom.json").to_str().unwrap());
    let operations = || {
        [
            Operation::IdentityReset { memory: 8, cpus: 4 },
            Operation::PersonaUse {
                name: "other".into(),
            },
        ]
    };
    let guard = acquire(env.profile(), "fixture").unwrap();
    for operation in operations() {
        let error = env.execute(operation).unwrap_err().public();
        assert_eq!(error.stage, Stage::Lock);
        assert_eq!(error.category, Category::Busy);
    }
    drop(guard);
    let cfg = config::load(env.config_path()).unwrap();
    let mut protected = cfg.clone();
    protected.approval_bot_token = "keychain:fixture_approval".into();
    protected.approval_chat_id = "1234".into();
    config::write_private_config(env.config_path(), &protected).unwrap();
    for operation in operations() {
        let error = env.execute(operation).unwrap_err().public();
        assert_eq!(error.category, Category::Approval);
    }
    assert!(!root.join("calls").exists());
    config::write_private_config(env.config_path(), &cfg).unwrap();
    for operation in operations() {
        env.execute(operation).unwrap();
    }
    assert_eq!(config::load(env.config_path()).unwrap().name, "other");
}

#[test]
fn missing_tools_never_remove_the_disk_or_rotate_the_live_identity() {
    for args in [SWITCH, RESET] {
        let fx = Fixture::new();
        fs::remove_file(fx.root.join("bin/qemu-img")).unwrap();
        fx.reject(args);
    }
}

#[test]
fn overlay_failure_preserves_active_records_and_does_not_install_snapshot_sources() {
    let fx = Fixture::new();
    let saved = fx.root.join("bundles/other");
    let store = creance_proxy::load(saved.to_str().unwrap()).unwrap();
    creance_proxy::save(saved.to_str().unwrap(), &store).unwrap();
    fx.tool(
        "qemu-img",
        r#"printf x >> calls
printf partial > "$6"
exit 11"#,
    );
    fx.reject(SWITCH);
    assert_eq!(fs::read(fx.root.join("calls")).unwrap(), b"x");
    assert!(!fx.root.join("state/identity-switch").exists());
}

#[test]
fn zero_length_candidate_is_not_a_successful_reset() {
    let fx = Fixture::new();
    fx.tool("qemu-img", r#": > "$6""#);
    fx.reject(RESET);
}

#[test]
fn missing_base_uncertain_pid_and_interrupted_transaction_refuse_before_build() {
    for danger in [
        "missing-base",
        "unknown-pid",
        "interrupted",
        "bad-report",
        "bad-history",
        "missing-guest",
    ] {
        let fx = Fixture::new();
        match danger {
            "missing-base" => fs::remove_file(&fx.base).unwrap(),
            "unknown-pid" => fs::write(fx.instance.join("qemu.pid"), b"unreadable").unwrap(),
            "interrupted" => fs::create_dir(fx.root.join("state/identity-switch")).unwrap(),
            "bad-report" => {
                let report = fx.root.join("state/security-check.json");
                fs::remove_file(&report).unwrap();
                std::os::unix::fs::symlink("missing", report).unwrap();
            }
            "bad-history" => {
                std::os::unix::fs::symlink("missing", fx.root.join(OPERATIONS)).unwrap()
            }
            _ => fs::remove_file(fx.root.join("guest-profile.json")).unwrap(),
        }
        fx.reject(RESET);
        assert!(!fx.root.join("calls").exists());
    }
}

#[test]
fn journal_blocks_launch_and_export_even_with_a_valid_stamp() {
    let fx = Fixture::new();
    fs::create_dir(fx.root.join("state/identity-switch")).unwrap();
    for args in [&["up"][..], &["bundle-export", "--dry-run"]] {
        let result = fx.reject(args);
        assert!(result.contains("切换"), "{result}");
    }
}

#[test]
fn late_config_edits_cannot_be_silently_overwritten() {
    let fx = Fixture::new();
    fx.tool(
        "qemu-img",
        r#"printf ' ' >> custom.json
printf new > "$6""#,
    );
    let mut before = fx.protected();
    before[4].as_mut().unwrap().push(b' ');
    fx.run(SWITCH, false);
    assert!(
        fx.protected() == before,
        "concurrent config or active data lost"
    );
}

fn only_entry(parent: &Path) -> PathBuf {
    let files = fs::read_dir(parent)
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert_eq!(files.len(), 1);
    files[0].path()
}

#[test]
fn both_identity_commands_build_beside_the_original_then_keep_it_recoverable() {
    for args in [SWITCH, RESET] {
        let fx = Fixture::new();
        let history = br#"{"runs":[{"action":"up","run_id":17}]}"#;
        fs::write(fx.root.join(OPERATIONS), history).unwrap();
        let original = fx.protected();
        let old_disk = fx.instance.join("disk.qcow2");
        let inode = old_disk.metadata().unwrap().ino();
        fx.tool(
            "qemu-img",
            r#"test -f "$OLD_DISK"
printf x >> calls
printf new > "$6""#,
        );
        let output = fx.run(args, true);
        assert_eq!(fs::read(&old_disk).unwrap(), b"new");
        assert_ne!(old_disk.metadata().unwrap().ino(), inode);
        assert_eq!(fs::read(fx.root.join("calls")).unwrap(), b"x");
        let backup = only_entry(&fx.root.join("state/identity-backups"));
        assert!(output.contains(backup.to_str().unwrap()));
        assert_eq!(backup.metadata().unwrap().mode() & 0o777, 0o700);
        let previous = backup.join("previous");
        assert!(!fx.root.join(OPERATIONS).exists());
        assert_eq!(fs::read(previous.join(OPERATIONS)).unwrap(), history);
        let kept = previous.join(fx.instance.strip_prefix(&fx.root).unwrap());
        assert_eq!(kept.join("disk.qcow2").metadata().unwrap().ino(), inode);
        for (i, path) in ["disk.qcow2", "instance.json", "id_ed25519"]
            .iter()
            .enumerate()
        {
            assert!(fs::read(kept.join(path)).ok() == original[i]);
        }
        for (i, path) in ["custom.json", "guest-profile.json"].iter().enumerate() {
            assert!(fs::read(previous.join(path)).ok() == original[4 + i]);
        }
        let active = fx.protected();
        assert!(active[5] != original[5]);
        assert!(active[7] == original[7] && active[3] == original[3]);
        for i in [8, 11, 12] {
            assert!(active[i].is_none());
        }
        assert!(!fx.root.join("state/identity-switch").exists());
        let cfg = config::load(fx.root.join("custom.json").to_str().unwrap()).unwrap();
        assert_eq!(
            fs::read_to_string(fx.root.join("state/fingerprint.txt")).unwrap(),
            cfg.guest_fingerprint()
        );
        assert_eq!(cfg.name == "other", args == SWITCH);
        fx.run(&["setup"], false);
    }
}

#[test]
fn publication_failure_restores_operation_history_to_the_original_identity() {
    let fx = Fixture::new();
    let history = fx.root.join(OPERATIONS);
    fs::write(&history, b"old operation history").unwrap();
    let inode = history.metadata().unwrap().ino();
    // The config follows the old evidence into previous/. Occupying its
    // destination forces rollback after the history has been withdrawn.
    fx.tool(
        "qemu-img",
        r#"stage="${6%/next/state/qemu/*}"
test -d "$stage/previous"
printf collision > "$stage/previous/custom.json"
printf new > "$6""#,
    );
    fx.reject(SWITCH);
    let failed = only_entry(&fx.root.join("state/identity-backups"));
    assert_eq!(
        fs::read(failed.join("previous/custom.json")).unwrap(),
        b"collision"
    );
    assert_eq!(history.metadata().unwrap().ino(), inode);
    assert!(!failed.join("previous").join(OPERATIONS).exists());
    assert!(!fx.root.join("state/identity-switch").exists());
}

#[test]
fn interrupted_switch_never_initializes_an_in_flight_config_gap() {
    let fx = Fixture::new();
    let journal = fx.root.join("state/identity-switch/previous");
    fs::create_dir_all(&journal).unwrap();
    fs::rename(fx.root.join("custom.json"), journal.join("custom.json")).unwrap();
    assert!(fx.reject(&["init"]).contains("切换"));
    assert!(!fx.root.join("custom.json").exists());
}

#[test]
fn direct_up_never_reaches_the_backend_when_pid_cannot_be_verified() {
    let fx = Fixture::new();
    fs::write(fx.instance.join("qemu.pid"), b"?").unwrap();
    let result = fx.reject(&["up"]);
    assert!(result.contains("运行状态"), "{result}");
    assert!(!fx.instance.join(".up.lock").exists());
}

#[test]
fn archive_directory_replaced_during_staging_cannot_redirect_private_data() {
    let fx = Fixture::new();
    let outside = fx.root.join("outside");
    fs::create_dir(&outside).unwrap();
    fx.tool(
        "qemu-img",
        r#"/bin/mv state/identity-backups state/old-backups
/bin/ln -s ../outside state/identity-backups
printf new > "$6""#,
    );
    fx.reject(SWITCH);
    assert_eq!(fs::read_dir(outside).unwrap().count(), 0);
}

#[test]
fn overlay_must_not_share_the_inode_of_the_active_disk() {
    let fx = Fixture::new();
    fx.tool("qemu-img", r#"/bin/ln -f "$OLD_DISK" "$6""#);
    fx.reject(RESET);
}

#[test]
fn successful_switch_is_repeatable_without_recycling_a_previous_backup() {
    let fx = Fixture::new();
    fx.run(SWITCH, true);
    let backups = fx.root.join("state/identity-backups");
    let kept = only_entry(&backups)
        .join("previous")
        .join(fx.instance.strip_prefix(&fx.root).unwrap());
    let original = fs::read(kept.join("instance.json")).unwrap();
    fx.run(RESET, true);
    assert_eq!(fs::read_dir(backups).unwrap().count(), 2);
    assert_eq!(fs::read(kept.join("instance.json")).unwrap(), original);
    assert_eq!(fs::read(kept.join("disk.qcow2")).unwrap(), b"guest data");
    assert_eq!(fs::read(fx.root.join("calls")).unwrap(), b"xx");
}

#[test]
fn previous_exit_evidence_is_archived_with_the_old_identity() {
    let fx = Fixture::new();
    let path = "state/exit-evidence.json";
    fs::write(fx.root.join(path), b"old exit").unwrap();
    fx.run(SWITCH, true);
    assert!(!fx.root.join(path).exists());
    let previous = only_entry(&fx.root.join("state/identity-backups")).join("previous");
    assert_eq!(fs::read(previous.join(path)).unwrap(), b"old exit");
}

#[test]
fn an_overlay_reporting_a_different_backing_image_never_goes_live() {
    let fx = Fixture::new();
    fx.tool("qemu-img", r#"if test "$1" = info; then
    for arg do
      if test "$arg" = "$OLD_DISK"; then
        printf '{"format":"qcow2","backing-filename":"%s","virtual-size":25769803776}' "$BASE"
        exit 0
      fi
    done
    printf '%s\n' '{"format":"qcow2","backing-filename":"unexpected.img","virtual-size":25769803776}'
    exit 0
fi
printf invalid > "$6""#);
    fx.reject(RESET);
}

#[test]
fn conflicting_archive_parent_preserves_the_entire_original() {
    let fx = Fixture::new();
    // A target parent on the wrong side of an intervening writer must
    // never receive the original guest or be overwritten.
    fx.tool(
        "qemu-img",
        r#"/bin/mv state/identity-backups state/old-backups
printf conflict > state/identity-backups
printf new > "$6""#,
    );
    fx.reject(SWITCH);
    assert_eq!(
        fs::read(fx.root.join("state/identity-backups")).unwrap(),
        b"conflict"
    );
}

#[test]
fn missing_provisioned_guest_identity_refuses_up_before_backend_or_regeneration() {
    let fx = Fixture::new();
    fs::remove_file(fx.root.join("guest-profile.json")).unwrap();
    let result = fx.reject(&["up"]);
    assert!(result.contains("身份"), "{result}");
    assert!(!fx.instance.join(".up.lock").exists());
}

#[test]
fn refuse_to_move_a_disk_when_its_backing_chain_would_break() {
    let fx = Fixture::new();
    fx.tool(
        "qemu-img",
        r#"if test "$1" = info; then
  for arg do
    if test "$arg" = "$OLD_DISK"; then BASE=../../images/relative.img; fi
  done
  printf '{"format":"qcow2","backing-filename":"%s","virtual-size":25769803776}' "$BASE"
  exit 0
fi
if test "$1" = check; then exit 0; fi
printf x >> calls
printf new > "$6""#,
    );
    fx.reject(RESET);
    assert!(!fx.root.join("calls").exists());
}
