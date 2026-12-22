//! 声明式重建（配置即数据 ③）：一个声明文件完整描述一套 persona——
//! 身份种子、config、订阅来源。先用 `creance init` 初始化配置，
//! 再用 `creance apply` 在未建盘的环境中准备身份。
//!
//! 声明文件（JSON）：
//! ```json
//! {
//!   "version": 1,
//!   "identity_seed": "keychain:identity_seed",
//!   "config": { "proxy_url": "keychain:proxy_url", "timezone": "auto", ... },
//!   "sources": [{"name": "main", "url": "https://…"}]
//! }
//! ```
//!
//! 安全纪律：seed 是根秘密（泄露=身份可克隆）——允许 `keychain:` 引用，
//! 明文直写也行但会警告。seed 只用于派生，绝不写进任何持久化文件。

use crate::cmds::switch;
use crate::lifecycle::{Category, Failure, Stage, Target};
use creance_vm::{
    config,
    guestprofile::{FILENAME, Profile},
    private,
};
use serde::Deserialize;
use std::path::Path;

#[derive(Deserialize)]
pub struct Declaration {
    pub version: u32,
    pub identity_seed: String,
    #[serde(default)]
    pub config: Option<creance_vm::config::Config>,
    #[serde(default)]
    pub sources: Vec<DeclSource>,
}

#[derive(Deserialize)]
pub struct DeclSource {
    pub name: String,
    pub url: String,
}

pub fn load_declaration(path: &str) -> Result<Declaration, String> {
    use std::io::Read;
    const LIMIT: u64 = 256 * 1024;
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .and_then(|file| file.take(LIMIT + 1).read_to_end(&mut bytes))
        .map_err(|e| format!("声明文件读取失败：{e}"))?;
    if bytes.len() as u64 > LIMIT {
        return Err("声明文件过大".to_owned());
    }
    let decl: Declaration =
        serde_json::from_slice(&bytes).map_err(|e| format!("声明文件解析失败：{e}"))?;
    if decl.version != 1 {
        return Err("声明文件 version 须为 1".to_owned());
    }
    if decl.identity_seed.len() < 16 && !creance_vm::secret::is_reference(&decl.identity_seed) {
        return Err("identity_seed 太短（<16）——弱种子的身份可被枚举".to_owned());
    }
    Ok(decl)
}

/// The CLI has already locked this target and checked its active grant.
pub(crate) fn apply_locked(target: &Target, decl: &Declaration) -> Result<Vec<String>, String> {
    let root = Path::new(&target.profile);
    let name = Path::new(&target.config_path)
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or("配置文件名无效")?;
    // Use the same reserved names and file types as persona switching.
    creance_vm::bundle::Archive::capture(root, name, false, false)?;
    Profile::load(&target.profile)?;
    if let Some(cfg) = &decl.config {
        config::encode(cfg)?;
    }
    let mut notes = Vec::new();
    let seed = creance_vm::secret::resolve(&decl.identity_seed)?;
    if !creance_vm::secret::is_reference(&decl.identity_seed) {
        notes.push("警告：identity_seed 明文写在声明文件里——建议挪入 keychain 改用引用".to_owned());
    }
    let guest = Profile::derive(&seed);
    guest.validate()?;
    let destination = root.join(switch::BACKUPS).join(creance_vm::token());
    let commit = |store: Option<&creance_proxy::Store>| {
        publish(
            target,
            name,
            &guest,
            decl.config.as_ref(),
            store,
            &destination,
        )
    };
    if decl.sources.is_empty() && decl.config.is_none() {
        commit(None)?;
    } else if decl.sources.is_empty() {
        // Selecting/removing a node writes this same config under the store lock.
        creance_proxy::with_store_lock(&target.profile, || commit(None))?;
    } else {
        let prepare = || -> Result<_, String> {
            if switch::version(&root.join("sources.json"), false)?.is_some() {
                return Err("检测到旧版来源文件，请核对并迁移后再应用声明。".into());
            }
            let mut store = creance_proxy::load(&target.profile)?;
            for source in &decl.sources {
                store.declare_source(&source.name, &source.url)?;
            }
            Ok(store)
        };
        // Invalid input must not create proxy/ or its lock. Reload under
        // the lock so a concurrent import is part of the committed store.
        prepare()?;
        creance_proxy::with_store_lock(&target.profile, || commit(Some(&prepare()?)))?;
    }
    notes.push(format!(
        "身份派生：{} / {}（session token 已轮换）",
        guest.hostname, guest.username
    ));
    if decl.config.is_some() {
        notes.push("所选配置文件已按声明写入".to_owned());
    }
    for s in &decl.sources {
        notes.push(format!("订阅已登记：{}（proxy-refresh 后可用）", s.name));
    }
    notes.push(format!("原身份资料已归档至 {}。", destination.display()));
    Ok(notes)
}

/// Prepare every replacement before withdrawing any live file. Use the
/// same recovery fence, exclusive moves and rollback as persona switching.
fn publish(
    target: &Target,
    name: &str,
    guest: &Profile,
    config: Option<&config::Config>,
    store: Option<&creance_proxy::Store>,
    destination: &Path,
) -> Result<(), String> {
    let root = Path::new(&target.profile);
    let mut replacements = vec![FILENAME];
    if config.is_some() {
        replacements.push(name);
    }
    if store.is_some() {
        replacements.push("proxy/sources.json");
    }
    let records = replacements
        .iter()
        .copied()
        .chain(switch::STALE)
        .chain(["state/setup-progress"])
        .map(|file| Ok((file, switch::version(&root.join(file), false)?)))
        .collect::<Result<Vec<_>, String>>()?;
    let journal = root.join(config::IDENTITY_JOURNAL);
    let history = root.join(switch::BACKUPS);
    switch::directory(&history)?;
    let backup_dir = switch::version(&history, true)?.ok_or("无法核对备份目录")?;
    let storage = |e| Failure::new(Stage::Publish, Category::Storage, e);
    let check_history = || {
        if switch::version(&history, true).map_err(storage)?.as_ref() != Some(&backup_dir) {
            return Err(storage("备份目录发生变化，已中止应用声明。".into()));
        }
        Ok(())
    };
    private::publish_new_dir(&journal, |stage| {
        let previous = stage.join("previous");
        let next = stage.join("next");
        switch::directory(&previous)?;
        switch::directory(&previous.join("state"))?;
        switch::directory(&next)?;
        let bytes = serde_json::to_vec_pretty(guest).map_err(|e| e.to_string())?;
        private::write_new_file(&next.join(FILENAME), &bytes)?;
        if let Some(cfg) = config {
            let path = next.join(name);
            let path = path.to_str().ok_or("配置路径无效")?;
            config::write_private_config(path, cfg)?;
            config::load(path)?;
        }
        if let Some(store) = store {
            switch::directory(&previous.join("proxy"))?;
            creance_proxy::save(next.to_str().ok_or("暂存路径无效")?, store)?;
        }
        // Recheck before the journal becomes visible, after waiting for
        // the store lock and staging potentially large sources.
        if crate::cmds::creation_state(&target.profile, &target.instance, None)
            != crate::cmds::CreationState::Empty
        {
            return Err("环境已有实例或待恢复的记录，已停止应用声明。".into());
        }
        Ok(())
    })?;
    let previous = journal.join("previous");
    let next = journal.join("next");
    switch::publish_candidate(
        &journal,
        &history,
        destination,
        |moves| {
            for (file, expected) in records {
                let path = root.join(file);
                if switch::version(&path, false).map_err(storage)? != expected {
                    return Err(storage("身份资料已变化，已中止应用声明。".into()));
                }
                if expected.is_some() {
                    moves.transfer(&path, &previous.join(file))?;
                }
            }
            for file in replacements {
                moves.transfer(&next.join(file), &root.join(file))?;
            }
            Ok(())
        },
        check_history,
        || true,
    )
    .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lifecycle::{Environment, Target};
    use creance_vm::{config, guestprofile::FILENAME};
    use std::{fs, path::PathBuf};

    struct Scratch(PathBuf);
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn fixture() -> (Scratch, Target, Declaration) {
        let root = std::env::temp_dir().join(format!("creance-apply-{}", creance_vm::token()));
        let env = Environment::from_config(root.join("custom.json").to_str().unwrap());
        config::write_private_config(env.config_path(), &config::default_config()).unwrap();
        creance_vm::guestprofile::Profile::load_or_create(env.profile()).unwrap();
        let target = env.writer("apply").unwrap();
        let decl = Declaration {
            version: 1,
            identity_seed: "test-seed-deterministic-16+".into(),
            config: Some(config::Config {
                name: "replacement".into(),
                ..config::default_config()
            }),
            sources: vec![DeclSource {
                name: "main".into(),
                url: "https://example.invalid/new".into(),
            }],
        };
        (Scratch(root), target, decl)
    }

    fn assert_refused(target: &Target, decl: &Declaration) {
        let config = fs::read(&target.config_path).unwrap();
        let guest = PathBuf::from(&target.profile).join(FILENAME);
        let previous = fs::read(&guest).unwrap();
        assert!(apply_locked(target, decl).is_err());
        assert!(
            fs::read(&guest).unwrap() == previous,
            "guest identity changed"
        );
        assert!(
            fs::read(&target.config_path).unwrap() == config,
            "config changed"
        );
    }

    #[test]
    fn invalid_config_keeps_the_previous_identity() {
        let (scratch, target, mut decl) = fixture();
        decl.config.as_mut().unwrap().locale = "invalid".into();
        assert_refused(&target, &decl);
        assert!(!scratch.0.join("proxy").exists());
    }

    #[test]
    fn an_oversized_config_is_rejected_before_preparing_any_storage() {
        let (scratch, target, mut decl) = fixture();
        decl.config.as_mut().unwrap().proxy_revision = "x".repeat(config::MAX_CONFIG_SIZE as usize);
        assert_refused(&target, &decl);
        assert!(!scratch.0.join("proxy").exists());
        assert!(!scratch.0.join(switch::BACKUPS).exists());
    }

    #[test]
    fn a_bad_last_source_cannot_publish_a_partial_declaration() {
        let (scratch, target, mut decl) = fixture();
        decl.sources.push(DeclSource {
            name: String::new(),
            url: decl.sources[0].url.clone(),
        });
        assert_refused(&target, &decl);
        assert!(!scratch.0.join("proxy").exists());
    }

    #[test]
    fn a_damaged_store_is_never_reset_by_apply() {
        let (scratch, target, decl) = fixture();
        fs::create_dir(scratch.0.join("proxy")).unwrap();
        let path = scratch.0.join("proxy/sources.json");
        fs::write(&path, b"damaged store").unwrap();
        assert_refused(&target, &decl);
        assert_eq!(fs::read(path).unwrap(), b"damaged store");
        assert!(!scratch.0.join("proxy/.lock").exists());
    }

    #[test]
    fn config_only_changes_also_wait_for_proxy_writers() {
        let (scratch, target, mut decl) = fixture();
        decl.sources.clear();
        fs::create_dir_all(scratch.0.join("proxy/.lock")).unwrap();
        assert_refused(&target, &decl);
    }

    #[test]
    fn source_changes_require_the_store_lock() {
        let (scratch, target, decl) = fixture();
        fs::create_dir_all(scratch.0.join("proxy/.lock")).unwrap();
        assert_refused(&target, &decl);
        assert!(!scratch.0.join("proxy/sources.json").exists());
    }

    #[test]
    fn an_existing_directory_cannot_be_archived_as_a_stale_file() {
        let (scratch, target, mut decl) = fixture();
        decl.sources.clear();
        let dir = scratch.0.join("state/operations.json");
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("keep"), b"other data").unwrap();
        assert_refused(&target, &decl);
        assert_eq!(fs::read(dir.join("keep")).unwrap(), b"other data");
        assert!(!scratch.0.join(config::IDENTITY_JOURNAL).exists());
    }

    #[test]
    fn a_late_archive_collision_rolls_back_every_published_file() {
        let (scratch, target, decl) = fixture();
        let root = &scratch.0;
        let old = creance_proxy::load(&target.profile).unwrap();
        creance_proxy::save(&target.profile, &old).unwrap();
        fs::write(root.join("state/operations.json"), b"previous result").unwrap();
        let before = [
            "custom.json",
            FILENAME,
            "proxy/sources.json",
            "state/operations.json",
        ]
        .map(|name| (name, fs::read(root.join(name)).unwrap()));
        let collision = root.join(switch::BACKUPS).join("occupied");
        fs::create_dir_all(&collision).unwrap();
        fs::write(collision.join("keep"), b"backup").unwrap();
        let guest = Profile::derive(&decl.identity_seed);
        let error = creance_proxy::with_store_lock(&target.profile, || {
            let mut candidate = creance_proxy::load(&target.profile)?;
            candidate.declare_source("new", "https://example.invalid/new")?;
            publish(
                &target,
                "custom.json",
                &guest,
                decl.config.as_ref(),
                Some(&candidate),
                &collision,
            )
        })
        .unwrap_err();
        assert!(error.contains("无法归档原身份"), "{error}");
        assert_eq!(fs::read(collision.join("keep")).unwrap(), b"backup");
        assert!(!root.join(config::IDENTITY_JOURNAL).exists());
        for (name, bytes) in before {
            assert!(fs::read(root.join(name)).unwrap() == bytes, "{name}");
        }
    }

    #[test]
    fn applying_an_identity_archives_only_replaced_files_and_stale_records() {
        let (scratch, target, decl) = fixture();
        let root = &scratch.0;
        let mut old = creance_proxy::load(&target.profile).unwrap();
        old.declare_source("retained", "https://example.invalid/old")
            .unwrap();
        creance_proxy::save(&target.profile, &old).unwrap();
        fs::write(root.join("config.json"), b"other config").unwrap();
        fs::write(root.join("state/unrelated"), b"host data").unwrap();
        fs::write(root.join("state/operations.json"), b"old operation").unwrap();
        fs::write(root.join("state/setup-progress"), b"old progress").unwrap();
        let before = [
            "custom.json",
            FILENAME,
            "proxy/sources.json",
            "state/operations.json",
            "state/setup-progress",
        ]
        .map(|name| (name, fs::read(root.join(name)).unwrap()));

        let notes = apply_locked(&target, &decl).unwrap();
        assert!(!notes.join(" ").contains(&decl.identity_seed));
        for name in [FILENAME, "custom.json", "proxy/sources.json"] {
            assert!(
                !fs::read_to_string(root.join(name))
                    .unwrap()
                    .contains(&decl.identity_seed)
            );
        }
        assert_eq!(
            config::load(&target.config_path).unwrap().name,
            "replacement"
        );
        assert_eq!(fs::read(root.join("config.json")).unwrap(), b"other config");
        assert_eq!(
            fs::read(root.join("state/unrelated")).unwrap(),
            b"host data"
        );
        let store = creance_proxy::load(&target.profile).unwrap();
        assert_eq!(store.sources.len(), 2);
        assert_eq!(store.auth, old.auth);
        assert!(!root.join("state/operations.json").exists());
        assert!(!root.join("state/setup-progress").exists());
        assert!(!root.join(config::IDENTITY_JOURNAL).exists());
        let mut backups = fs::read_dir(root.join("state/identity-backups")).unwrap();
        let previous = backups.next().unwrap().unwrap().path().join("previous");
        assert!(backups.next().is_none());
        for (name, bytes) in before {
            assert!(fs::read(previous.join(name)).unwrap() == bytes, "{name}");
        }
    }

    #[test]
    fn declaration_validation_rejects_weak_seeds_and_bad_versions() {
        let dir =
            Scratch(std::env::temp_dir().join(format!("creance-decl-{}", creance_vm::token())));
        fs::create_dir(&dir.0).unwrap();
        let file = dir.0.join("d.json");
        std::fs::write(&file, r#"{"version":1,"identity_seed":"short"}"#).unwrap();
        assert!(load_declaration(file.to_str().unwrap()).is_err());
        std::fs::write(
            &file,
            r#"{"version":2,"identity_seed":"long-enough-seed-value"}"#,
        )
        .unwrap();
        assert!(load_declaration(file.to_str().unwrap()).is_err());
        std::fs::write(
            &file,
            r#"{"version":1,"identity_seed":"long-enough-seed-value"}"#,
        )
        .unwrap();
        assert!(load_declaration(file.to_str().unwrap()).is_ok());
        fs::write(&file, vec![b' '; 256 * 1024 + 1]).unwrap();
        assert_eq!(
            load_declaration(file.to_str().unwrap()).err().as_deref(),
            Some("声明文件过大")
        );
    }

    #[test]
    fn apply_derives_identity_and_is_deterministic() {
        let (scratch, target, mut decl) = fixture();
        decl.config = None;
        decl.sources.clear();
        let saved = fs::read(&target.config_path).unwrap();
        let run = || {
            apply_locked(&target, &decl).unwrap();
            Profile::load(&target.profile).unwrap().unwrap()
        };
        let first = run();
        let second = run();
        assert_eq!(first.hostname, second.hostname);
        assert_eq!(first.username, second.username);
        assert_ne!(first.session_token, second.session_token);
        assert_eq!(
            first.hostname,
            Profile::derive(&decl.identity_seed).hostname
        );
        assert_eq!(fs::read(&target.config_path).unwrap(), saved);
        assert!(!scratch.0.join("proxy").exists());
    }
}
