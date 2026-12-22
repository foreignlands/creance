//! Portable backup acceptance. All configuration, sources, CLI processes and
//! destination directories live under a unique scratch directory.
use creance_vm::{config, guestprofile::Profile};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("creance-backup-{}", creance_vm::token()));
        fs::create_dir(&dir).unwrap();
        let root = dir.join("src");
        fs::create_dir(&root).unwrap();
        let profile = root.to_str().unwrap();
        config::write_private_config(
            root.join("config.json").to_str().unwrap(),
            &config::default_config(),
        )
        .unwrap();
        Profile::load_or_create(profile).unwrap();
        fs::create_dir(root.join("state")).unwrap();
        fs::write(root.join("state/disk.qcow2"), b"guest fixture").unwrap();
        fs::write(root.join("project"), b"host fixture").unwrap();
        Self(dir)
    }

    fn sources(&self) -> creance_proxy::Store {
        let root = self.0.join("src");
        let profile = root.to_str().unwrap();
        let mut store = creance_proxy::load(profile).unwrap();
        store.import_source("test", "https://example.invalid/private-fixture", b"proxies:\n  - {name: sample, type: ss, server: 192.0.2.1, port: 4000, cipher: aes-128-gcm, password: fixture-password}\n", 0, "cli").unwrap();
        store.selected = store.sources[0].nodes[0].id.clone();
        store.revision = "fixture-revision".into();
        store.port = 38467;
        creance_proxy::save(profile, &store).unwrap();
        let mut cfg = config::default_config();
        cfg.proxy_url = store.endpoint();
        cfg.proxy_revision = store.revision.clone();
        cfg.name = "fixture".into();
        config::write_private_config(root.join("config.json").to_str().unwrap(), &cfg).unwrap();
        store
    }

    fn cli(&self, profile: &str, args: &[&str], success: bool) -> String {
        let out = Command::new(env!("CARGO_BIN_EXE_creance"))
            .current_dir(&self.0)
            .env("HOME", &self.0)
            .env("PATH", self.0.join("no-tools"))
            .env("CREANCE_CONFIG", self.0.join(profile))
            .env("CREANCE_BUNDLE_PASSWORD", "synthetic-backup-test")
            .args(args)
            .output()
            .unwrap();
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        for secret in [
            "private-fixture",
            "fixture-password",
            "synthetic-backup-test",
        ] {
            assert!(
                !text.contains(secret),
                "report includes fixture credentials"
            );
        }
        assert_eq!(out.status.success(), success, "{args:?} {text}");
        text
    }

    fn export(&self, args: &[&str]) -> String {
        self.cli("src/config.json", args, true)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn restored(root: &Path, original: &creance_proxy::Store) {
    let dir = root.to_str().unwrap();
    let store = creance_proxy::load(dir).unwrap();
    assert_eq!(store.count(), 1);
    assert_eq!(
        serde_json::to_value(&store.sources).unwrap(),
        serde_json::to_value(&original.sources).unwrap()
    );
    assert_eq!(store.route().unwrap(), original.route().unwrap());
    assert_ne!(store.auth, original.auth);
    assert_ne!(store.port, original.port);
    assert!(store.revision.is_empty());
    let cfg = config::load(root.join("config.json").to_str().unwrap()).unwrap();
    assert_eq!(cfg.name, "fixture");
    assert!(cfg.proxy_revision.is_empty());
    assert!(creance_proxy::applied(dir, &cfg.proxy_url, &cfg.proxy_revision).is_err());
    assert!(!root.join("state").exists());
    assert!(!root.join("project").exists());
    assert!(!root.join("sources.json").exists());
}

#[test]
fn current_store_and_saved_persona_round_trip_only_when_selected() {
    let fx = Fixture::new();
    let store = fx.sources();
    let guest = Profile::load(fx.0.join("src").to_str().unwrap())
        .unwrap()
        .unwrap();
    fx.export(&["persona-save", "work", "--include-sources"]);
    fx.export(&["migrate-export", "--file", "mv.crb", "--include-sources"]);
    let preview = fx.cli(
        "dst/config.json",
        &["bundle-import", "--file", "mv.crb", "--dry-run"],
        true,
    );
    assert!(
        preview.contains("v2")
            && preview.contains("work")
            && preview.contains("proxy/sources.json")
    );
    assert!(!fx.0.join("dst").exists());
    fx.cli(
        "dst/config.json",
        &["bundle-import", "--file", "mv.crb"],
        true,
    );
    for root in [fx.0.join("dst"), fx.0.join("dst/bundles/work")] {
        restored(&root, &store);
        let read = Profile::load(root.to_str().unwrap()).unwrap().unwrap();
        assert_eq!(
            (read.hostname.as_str(), read.username.as_str()),
            (guest.hostname.as_str(), guest.username.as_str())
        );
        assert_ne!(read.session_token, guest.session_token);
    }
}

#[test]
fn missing_and_omitted_stores_are_distinct_and_dry_run_is_read_only() {
    let fx = Fixture::new();
    let report = fx.export(&["bundle-export", "--dry-run", "--include-sources"]);
    assert!(report.contains("缺失") && report.contains("虚拟机") && report.contains("工作区"));
    assert!(!fx.0.join("src/proxy").exists());
    let store = fx.sources();
    let report = fx.export(&["bundle-export", "--file", "copy.crb"]);
    assert!(report.contains("未选择") && report.contains("--include-sources"));
    assert!(!report.contains(&store.auth));
    let report = fx.cli(
        "dst/config.json",
        &["bundle-import", "--file", "copy.crb"],
        true,
    );
    assert!(report.contains("未选择"));
    assert!(!fx.0.join("dst/proxy").exists());
    assert!(
        !fs::read_to_string(fx.0.join("dst/config.json"))
            .unwrap()
            .contains(&store.auth)
    );
}

#[test]
fn legacy_store_moves_to_current_location_and_conflicting_copies_stop() {
    let fx = Fixture::new();
    let store = fx.sources();
    let legacy = fx.0.join("src/sources.json");
    fs::rename(fx.0.join("src/proxy/sources.json"), &legacy).unwrap();
    fx.export(&["bundle-export", "--file", "old.crb", "--include-sources"]);
    fx.cli(
        "dst/config.json",
        &["bundle-import", "--file", "old.crb"],
        true,
    );
    restored(&fx.0.join("dst"), &store);
    fx.sources();
    fx.cli(
        "src/config.json",
        &["bundle-export", "--file", "bad.crb", "--include-sources"],
        false,
    );
    assert!(!fx.0.join("bad.crb").exists());
}

#[test]
fn neither_export_nor_import_can_merge_into_an_existing_target() {
    let fx = Fixture::new();
    let file = fx.0.join("old.crb");
    fs::write(&file, "previous").unwrap();
    fx.cli(
        "src/config.json",
        &["bundle-export", "--file", "old.crb"],
        false,
    );
    assert_eq!(fs::read(file).unwrap(), b"previous");
    fx.export(&["bundle-export", "--file", "new.crb"]);
    let target = fx.0.join("dst");
    fs::create_dir(&target).unwrap();
    fs::write(target.join("other"), "keep").unwrap();
    fx.cli(
        "dst/config.json",
        &["bundle-import", "--file", "new.crb"],
        false,
    );
    assert_eq!(fs::read_dir(target).unwrap().count(), 1);
    fx.export(&["persona-save", "same"]);
    fx.cli("src/config.json", &["persona-save", "same"], false);
}

#[test]
fn custom_config_names_map_to_the_config_selected_at_each_end() {
    let fx = Fixture::new();
    fs::rename(fx.0.join("src/config.json"), fx.0.join("src/chosen.json")).unwrap();
    fs::write(fx.0.join("src/config.json"), "irrelevant").unwrap();
    fx.cli(
        "src/chosen.json",
        &["bundle-export", "--file", "custom.crb"],
        true,
    );
    fx.cli(
        "dst/new.json",
        &["bundle-import", "--file", "custom.crb"],
        true,
    );
    config::load(fx.0.join("dst/new.json").to_str().unwrap()).unwrap();
    assert!(!fx.0.join("dst/config.json").exists());
}

#[test]
fn switching_does_not_mix_in_a_different_node_library() {
    let fx = Fixture::new();
    let mut different = fx.sources();
    fx.export(&["persona-save", "work", "--include-sources"]);
    let root = fx.0.join("src");
    different.sources[0].name = "other-library".into();
    creance_proxy::save(root.to_str().unwrap(), &different).unwrap();
    let read = || {
        ["config.json", "guest-profile.json", "proxy/sources.json"]
            .map(|n| fs::read(root.join(n)).unwrap())
    };
    let before = read();
    let message = fx.cli("src/config.json", &["persona-use", "work"], false);
    assert!(read() == before, "persona preflight wrote to active files");
    assert!(message.contains("节点库"));
    assert!(!root.join("state/setup-progress").exists());
}

#[test]
fn invalid_source_records_and_linked_inputs_never_publish() {
    let fx = Fixture::new();
    fx.sources();
    let root = fx.0.join("src");
    fs::write(root.join("proxy/sources.json"), "{}").unwrap();
    fx.cli(
        "src/config.json",
        &["bundle-export", "--file", "bad.crb", "--include-sources"],
        false,
    );
    assert!(!fx.0.join("bad.crb").exists());
    fs::rename(root.join("config.json"), root.join("real.json")).unwrap();
    std::os::unix::fs::symlink("real.json", root.join("config.json")).unwrap();
    fx.cli(
        "src/config.json",
        &["bundle-export", "--file", "link.crb"],
        false,
    );
    assert!(!fx.0.join("link.crb").exists());
}

#[test]
fn empty_store_is_distinct_from_absence_and_keychain_references_stay_opaque() {
    let fx = Fixture::new();
    let root = fx.0.join("src");
    let dir = root.to_str().unwrap();
    creance_proxy::save(dir, &creance_proxy::load(dir).unwrap()).unwrap();
    let mut cfg = config::default_config();
    cfg.proxy_url = "keychain:fixture_proxy".into();
    config::write_private_config(root.join("config.json").to_str().unwrap(), &cfg).unwrap();
    let report = fx.export(&["bundle-export", "--file", "empty.crb", "--include-sources"]);
    assert!(report.contains("0 个节点") && report.contains("钥匙串引用"));
    fx.cli(
        "dst/config.json",
        &["bundle-import", "--file", "empty.crb"],
        true,
    );
    assert!(fx.0.join("dst/proxy/sources.json").is_file());
    let read = config::load(fx.0.join("dst/config.json").to_str().unwrap()).unwrap();
    assert_eq!(read.proxy_url, cfg.proxy_url);
}

#[test]
fn wrong_password_or_incomplete_package_does_not_leave_a_destination() {
    let fx = Fixture::new();
    fx.export(&["bundle-export", "--file", "pack.crb"]);
    let bytes = fs::read(fx.0.join("pack.crb")).unwrap();
    let target = fx.0.join("missing");
    assert!(creance_vm::bundle::import(target.to_str().unwrap(), "wrong", &bytes).is_err());
    assert!(!target.exists());
    fs::write(fx.0.join("short.crb"), &bytes[..bytes.len() / 2]).unwrap();
    fx.cli(
        "missing/config.json",
        &["bundle-import", "--file", "short.crb"],
        false,
    );
    assert!(!target.exists());
}

#[test]
fn export_refuses_to_snapshot_an_identity_while_it_is_being_changed() {
    let fx = Fixture::new();
    let source = fx.0.join("src");
    let _guard = creance::lifecycle::acquire(source.to_str().unwrap(), "identity").unwrap();
    fx.cli(
        "src/config.json",
        &["bundle-export", "--file", "busy.crb"],
        false,
    );
    assert!(!fx.0.join("busy.crb").exists());
}

#[test]
fn invalid_persona_data_cannot_create_a_partially_restored_target() {
    use creance_vm::bundle::Archive;
    let fx = Fixture::new();
    fx.export(&["persona-save", "test"]);
    let mut archive = Archive::capture(&fx.0.join("src"), "config.json", true, false).unwrap();
    archive.saved.get_mut("test").unwrap().guest = Some("{}".into());
    let bytes = archive.seal("synthetic-backup-test").unwrap();
    fs::write(fx.0.join("invalid.crb"), bytes).unwrap();
    fx.cli(
        "dst/config.json",
        &["bundle-import", "--file", "invalid.crb"],
        false,
    );
    assert!(!fx.0.join("dst").exists());
}

#[test]
fn personal_loopback_proxy_is_not_mistaken_for_an_applied_store() {
    let fx = Fixture::new();
    let mut cfg = config::default_config();
    cfg.proxy_url = "socks5://session:example@127.0.0.1:38000".into();
    config::write_private_config(fx.0.join("src/config.json").to_str().unwrap(), &cfg).unwrap();
    fx.export(&["bundle-export", "--file", "manual.crb"]);
    fx.cli(
        "dst/config.json",
        &["bundle-import", "--file", "manual.crb"],
        true,
    );
    let read = config::load(fx.0.join("dst/config.json").to_str().unwrap()).unwrap();
    assert!(read.proxy_url == cfg.proxy_url);
}

#[test]
fn missing_identity_does_not_reserve_a_snapshot_name() {
    let fx = Fixture::new();
    fs::remove_file(fx.0.join("src/guest-profile.json")).unwrap();
    fx.cli("src/config.json", &["persona-save", "test"], false);
    assert!(!fx.0.join("src/bundles/test").exists());
}

#[test]
fn unusable_workspace_does_not_cause_a_partial_identity_switch() {
    let fx = Fixture::new();
    let root = fx.0.join("src");
    fx.export(&["persona-save", "work"]);
    let before = fs::read(root.join("guest-profile.json")).unwrap();
    fs::write(
        root.join("environment.json"),
        serde_json::json!({"directory":root.join("project")}).to_string(),
    )
    .unwrap();
    fx.cli("src/config.json", &["persona-use", "work"], false);
    assert!(fs::read(root.join("guest-profile.json")).unwrap() == before);
    assert!(!root.join("state/setup-progress").exists());
}
