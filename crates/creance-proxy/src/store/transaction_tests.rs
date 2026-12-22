use super::super::*;
use super::{Credentials, Files, replace};
use creance_vm::config;
use std::cell::{Cell, RefCell};
use std::fs;

struct Fake {
    value: RefCell<String>,
    mode: Cell<&'static str>,
    writes: Cell<usize>,
    root: std::path::PathBuf,
}

impl Credentials for Fake {
    fn read(&self, reference: &str) -> Result<String, String> {
        assert_eq!(reference, "keychain:fixture");
        if self.mode.get() == "edit-during-recovery" {
            fs::write(self.file(), b"independent").unwrap();
        }
        if self.mode.get() == "unavailable" {
            return Err("sensitive-backend-message".into());
        }
        Ok(self.value.borrow().clone())
    }
    fn set(&self, entry: &str, value: &str) -> Result<(), String> {
        assert_eq!(entry, "fixture");
        self.writes.set(self.writes.get() + 1);
        assert!(
            self.root
                .join("proxy/pending-revision/intent.json")
                .is_file()
        );
        let live = config::decode(&fs::read(self.root.join("cfg.json")).unwrap()).unwrap();
        let source =
            decode_store(&fs::read(self.root.join("proxy/sources.json")).unwrap()).unwrap();
        assert_eq!(source.revision, live.proxy_revision);
        assert_eq!(live.proxy_url, "keychain:fixture");
        if self.mode.get() == "denied" {
            return Err("sensitive-backend-message".into());
        }
        *self.value.borrow_mut() = value.to_owned();
        match self.mode.replace("") {
            "interrupted" => panic!("simulated restart after external write"),
            "ambiguous" => Err("sensitive-backend-message".into()),
            "conflict" => {
                *self.value.borrow_mut() = "changed-independently".into();
                Err("sensitive-backend-message".into())
            }
            _ => Ok(()),
        }
    }
}
impl Drop for Fake {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}
fn fixture(mode: &'static str) -> (Fake, Store, config::Config) {
    let root = std::env::temp_dir().join(token());
    let cfg = config::Config {
        proxy_url: "keychain:fixture".into(),
        ..config::default_config()
    };
    config::write_private_config(root.join("cfg.json").to_str().unwrap(), &cfg).unwrap();
    let cfg = config::load(root.join("cfg.json").to_str().unwrap()).unwrap();
    let mut store = Store::fresh();
    store.import_source("test","",b"proxies:\n  - {name: demo, type: ss, server: 192.0.2.1, port: 4000, cipher: aes-128-gcm, password: fixture}\n",0,"cli").unwrap();
    save(root.to_str().unwrap(), &store).unwrap();
    store.selected = store.sources[0].nodes[0].id.clone();
    (
        Fake {
            value: RefCell::new("old-external-only".into()),
            mode: Cell::new(mode),
            writes: Cell::new(0),
            root,
        },
        store,
        cfg,
    )
}
impl Fake {
    fn file(&self) -> String {
        self.root.join("cfg.json").to_str().unwrap().into()
    }
    fn profile(&self) -> &str {
        self.root.to_str().unwrap()
    }
    fn snapshot(&self) -> (Vec<u8>, Vec<u8>) {
        (
            fs::read(self.file()).unwrap(),
            fs::read(self.root.join("proxy/sources.json")).unwrap(),
        )
    }
    fn commit(&self, store: &mut Store, cfg: config::Config) -> Result<(), String> {
        let path = self.file();
        let mut revision = transaction::Revision::open(self.profile(), &path)?;
        assert_eq!(revision.config, cfg);
        revision.store = store.clone();
        *store = revision.commit(true, self)?;
        Ok(())
    }
}
#[test]
fn keychain_failures_restore_both_originals_without_leaking_backend_detail() {
    for mode in ["unavailable", "denied", "ambiguous"] {
        let (fake, mut store, cfg) = fixture(mode);
        let before = fake.snapshot();
        let err = fake.commit(&mut store, cfg).unwrap_err();
        assert!(!err.contains("sensitive") && !err.contains("external-only"));
        assert_eq!(fake.snapshot(), before);
        assert_eq!(fake.value.borrow().as_str(), "old-external-only");
        assert!(!config::proxy_pending(&fake.root));
    }
}
#[test]
fn successful_reference_update_keeps_the_reference_and_does_not_repeat_a_write() {
    let (fake, mut store, cfg) = fixture("");
    fake.commit(&mut store, cfg).unwrap();
    let cfg = config::load(&fake.file()).unwrap();
    assert_eq!(cfg.proxy_url, "keychain:fixture");
    assert_eq!(*fake.value.borrow(), store.endpoint());
    load(fake.profile())
        .unwrap()
        .check_applied(&fake.value.borrow(), &cfg.proxy_revision)
        .unwrap();
    fake.commit(&mut store, cfg).unwrap();
    assert_eq!(fake.writes.get(), 1);
}
#[test]
fn restart_after_keychain_write_finishes_verified_pair_without_replay() {
    let (fake, mut store, cfg) = fixture("interrupted");
    let crash = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        fake.commit(&mut store, cfg)
    }));
    assert!(crash.is_err());
    assert!(config::proxy_pending(&fake.root));
    for entry in fs::read_dir(fake.root.join("proxy/pending-revision")).unwrap() {
        assert!(
            !String::from_utf8_lossy(&fs::read(entry.unwrap().path()).unwrap())
                .contains("old-external-only")
        );
    }
    let neighbor = fake.root.join("neighbor.json");
    fs::copy(fake.file(), &neighbor).unwrap();
    assert!(transaction::recover(fake.profile(), neighbor.to_str().unwrap(), &fake).is_err());
    assert!(transaction::recover(fake.profile(), &fake.file(), &fake).is_ok());
    assert_eq!(fake.writes.get(), 1);
    let loaded = config::load(&fake.file()).unwrap();
    let applied = applied(fake.profile(), &fake.value.borrow(), &loaded.proxy_revision).unwrap();
    assert_eq!(applied.selected, store.selected);
    assert!(!loaded.proxy_revision.is_empty());
    assert!(!config::proxy_pending(&fake.root));
}
#[test]
fn concurrent_external_edit_is_not_overwritten_by_compensation() {
    let (fake, mut store, cfg) = fixture("conflict");
    assert!(fake.commit(&mut store, cfg).is_err());
    assert_eq!(fake.writes.get(), 1);
    assert_eq!(fake.value.borrow().as_str(), "changed-independently");
    assert!(config::proxy_pending(&fake.root));
    fs::write(fake.file(), "concurrent-edit").unwrap();
    assert!(transaction::recover(fake.profile(), &fake.file(), &fake).is_err());
    assert_eq!(fs::read(fake.file()).unwrap(), b"concurrent-edit");
    assert!(config::proxy_pending(&fake.root));
}

#[test]
fn denial_while_revoking_never_changes_files_and_holds_the_store_lock() {
    let (fake, _, _) = fixture("");
    let before = fake.snapshot();
    let result = select_with_revocation(fake.profile(), &fake.file(), "demo", || {
        assert!(try_with_store_lock(fake.profile(), || Ok(())).is_err());
        Err("revocation denied".into())
    });
    assert_eq!(result.unwrap_err(), "revocation denied");
    assert_eq!(fake.snapshot(), before);
    assert!(!config::proxy_pending(&fake.root));
}

#[test]
fn a_same_revision_edit_during_revocation_is_never_overwritten() {
    let (fake, _, mut cfg) = fixture("");
    // Use plaintext to keep even the failure path off the system keychain.
    cfg.proxy_url = config::default_config().proxy_url;
    config::write_private_config(&fake.file(), &cfg).unwrap();
    let source = fake.root.join("proxy/sources.json");
    let mut independent = load(fake.profile()).unwrap();
    independent.sources[0].name = "edited".into();
    let changed = encode_store(&independent).unwrap();
    let before = fake.snapshot().0;
    let result = select_with_revocation(fake.profile(), &fake.file(), "demo", || {
        fs::write(&source, &changed).unwrap();
        Ok(())
    });
    assert!(result.is_err());
    assert_eq!(fake.snapshot(), (before, changed));
    assert!(!config::proxy_pending(&fake.root));
}

#[test]
fn restart_after_only_one_rename_restores_exact_bytes_and_rejects_lost_evidence() {
    for damage in [false, true] {
        let (fake, mut store, mut cfg) = fixture("");
        cfg.proxy_url = config::default_config().proxy_url;
        config::write_private_config(&fake.file(), &cfg).unwrap();
        let before = fake.snapshot();
        let file = fake.file();
        let paths = Files::new(fake.profile(), &file).unwrap();
        store.revision = token();
        cfg.proxy_revision = store.revision.clone();
        cfg.proxy_url = store.endpoint();
        let next = encode_store(&store).unwrap();
        let intent = paths
            .prepare(&before.0, &before.1, &config::encode(&cfg).unwrap(), &next)
            .unwrap();
        replace(&paths.store, &intent.old_store, &next).unwrap();
        if damage {
            fs::write(paths.journal.join("sources.before"), b"broken").unwrap();
            assert!(recover_revision(fake.profile(), &file).is_err());
            assert_eq!(fake.snapshot(), (before.0, next));
            assert!(config::proxy_pending(&fake.root));
        } else {
            recover_revision(fake.profile(), &file).unwrap();
            assert_eq!(fake.snapshot(), before);
            assert!(!config::proxy_pending(&fake.root));
        }
    }
}

#[test]
fn an_applied_reference_with_an_independent_new_value_is_not_reclaimed() {
    let (fake, mut store, cfg) = fixture("");
    fake.commit(&mut store, cfg).unwrap();
    let before = fake.snapshot();
    *fake.value.borrow_mut() = "independent".into();
    assert!(
        fake.commit(&mut store, config::load(&fake.file()).unwrap())
            .is_err()
    );
    assert_eq!(fake.snapshot(), before);
    assert_eq!(fake.writes.get(), 1);
    assert_eq!(fake.value.borrow().as_str(), "independent");
}

#[test]
fn recovery_rechecks_files_after_a_blocking_credential_lookup() {
    let (fake, mut store, cfg) = fixture("interrupted");
    let crash = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        fake.commit(&mut store, cfg)
    }));
    assert!(crash.is_err());
    fake.mode.set("edit-during-recovery");
    assert!(transaction::recover(fake.profile(), &fake.file(), &fake).is_err());
    assert!(config::proxy_pending(&fake.root));
    assert_eq!(fake.writes.get(), 1);
    assert_eq!(fs::read(fake.file()).unwrap(), b"independent");
}
