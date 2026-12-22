use super::*;
use creance_vm::secret;
use std::path::Path;

/// Rotate credentials only when their matching replacement disk is ready.
pub fn cmd_identity_reset(memory: u32, cpus: u32) -> i32 {
    crate::lifecycle::run_cli(Operation::IdentityReset { memory, cpus })
}

pub fn bundle_password() -> Result<String, String> {
    match std::env::var("CREANCE_BUNDLE_PASSWORD") {
        // F-R34-4: 环境变量值本身可写 keychain: 引用——/proc/<pid>/environ
        // 对同 uid 进程可读，主密码应走与其他秘密相同的钥匙串通道。
        Ok(p) if !p.is_empty() => creance_vm::secret::resolve(&p),
        _ => Err(
            "主密码从环境变量 CREANCE_BUNDLE_PASSWORD 读取（未设置或为空；可写 keychain: 引用）"
                .to_owned(),
        ),
    }
}

pub fn cmd_bundle_export(file: &str) -> i32 {
    cmd_simple(|| export_archive(Some(file), false, false, false))
}

pub fn cmd_bundle_import(file: &str) -> i32 {
    cmd_simple(|| import_archive(file, false))
}

/// Persona name discipline: a name is a directory under `bundles/` — only
/// [A-Za-z0-9_-] survives; anything else refuses before any path is built.
pub fn persona_dir(profile: &str, name: &str) -> Result<String, String> {
    if !creance_vm::bundle::valid_persona_name(name) {
        return Err(format!("persona 名 {name:?} 非法（仅允许字母数字_-）"));
    }
    Ok(creance_vm::paths::join(
        &creance_vm::paths::join(profile, "bundles"),
        name,
    ))
}

pub fn cmd_persona_save(name: &str) -> i32 {
    cmd_simple(|| save_persona(name, false))
}

pub fn cmd_persona_use(name: &str) -> i32 {
    crate::lifecycle::run_cli(Operation::PersonaUse { name: name.into() })
}

pub fn cmd_migrate_export(file: &str) -> i32 {
    cmd_simple(|| export_archive(Some(file), true, false, false))
}

pub fn cmd_approve(action: &str) -> i32 {
    let cfg = match config::load(&config::config_path()) {
        Ok(c) => c,
        Err(e) => return fail(e),
    };
    match crate::approve::request_approval(&profile(), &cfg, action) {
        Ok(()) => {
            println!("已批准：{action}（10 分钟内对该操作免复批）");
            0
        }
        Err(e) => fail(e),
    }
}

/// 配置了审批通道时要求持有效批条；未配置即放行（通道是加固项）。
pub(super) fn require_grant(
    profile: &str,
    cfg: &config::Config,
    action: &str,
) -> Result<(), String> {
    if crate::approve::has_grant(profile, cfg, action) {
        return Ok(());
    }
    Err(format!(
        "{action} 需手机批准：先 `creance approve {action}` 并在手机上回执"
    ))
}

pub fn cmd_persona_list() -> i32 {
    let dir = creance_vm::paths::join(&profile(), "bundles");
    let Ok(rd) = std::fs::read_dir(&dir) else {
        println!("（无已保存 persona）");
        return 0;
    };
    let mut names: Vec<String> = rd
        .filter_map(|e| e.ok())
        .filter(|e| e.path().is_dir())
        .filter_map(|e| e.file_name().to_str().map(|s| s.to_owned()))
        .collect();
    names.sort();
    for n in &names {
        println!("{n}");
    }
    if names.is_empty() {
        println!("（无已保存 persona）");
    }
    0
}

// Direct keychain commands also work before init. Do not create a profile
// in that case. Existing environments share the proxy writer's lock order.
fn change_keychain(
    env: &Environment,
    label: &str,
    change: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    if matches!(Path::new(env.profile()).symlink_metadata(), Err(e) if e.kind() == std::io::ErrorKind::NotFound)
    {
        return change();
    }
    let target = env.writer(label).map_err(|e| e.to_string())?;
    creance_proxy::with_store_lock(&target.profile, change)
}

/// keychain set：秘密从 stdin 读一行——argv 是 ps 可见的，永不走命令行。
pub fn cmd_keychain_set(entry: &str) -> i32 {
    let mut buf = String::new();
    if std::io::stdin().read_line(&mut buf).is_err() {
        return fail("stdin 读取失败".to_owned());
    }
    let secret = buf.trim_end_matches(['\n', '\r']);
    if secret.is_empty() {
        return fail("秘密为空——从 stdin 传入一行".to_owned());
    }
    match change_keychain(&Environment::current(), "keychain-set", || {
        secret::store(entry, secret)
    }) {
        Ok(()) => {
            println!("已写入钥匙串：keychain:{entry}");
            0
        }
        Err(e) => fail(e),
    }
}

pub fn cmd_keychain_delete(entry: &str) -> i32 {
    match change_keychain(&Environment::current(), "keychain-delete", || {
        secret::delete(entry)
    }) {
        Ok(()) => {
            println!("已删除：keychain:{entry}");
            0
        }
        Err(e) => fail(e),
    }
}

pub fn cmd_keychain_migrate(resume: bool) -> i32 {
    cmd_simple(|| {
        migrate_credentials(
            &config::config_path(),
            resume,
            secret::lookup,
            secret::store,
            secret::delete,
        )
    })
}

/// Only the user's own single-link private backup can authorize a resume.
/// Keep validation tied to the descriptor whose bytes are actually read.
fn migration_snapshot(path: &str, backup: bool) -> Result<Vec<u8>, String> {
    use std::io::Read;
    use std::os::unix::fs::MetadataExt;
    let invalid = if backup {
        "无法核实私有迁移备份，请保留原件并检查文件、归属和权限。"
    } else {
        "无法核实原配置文件，已停止迁移。"
    };
    let metadata = || {
        Path::new(path).symlink_metadata().ok().filter(|m| {
            m.is_file()
                && m.nlink() == 1
                && (!backup
                    || (m.mode() & 0o077 == 0 && m.uid() == creance_vm::private::current_uid()))
        })
    };
    let initial = metadata().ok_or(invalid)?;
    let file = std::fs::File::open(path).map_err(|_| invalid)?;
    let opened = file.metadata().map_err(|_| invalid)?;
    let same = |m: &std::fs::Metadata| m.dev() == opened.dev() && m.ino() == opened.ino();
    if !same(&initial) {
        return Err(invalid.into());
    }
    let mut bytes = Vec::new();
    (&file)
        .take(config::MAX_CONFIG_SIZE + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| invalid)?;
    if !metadata().as_ref().is_some_and(same) {
        return Err(invalid.into());
    }
    Ok(bytes)
}

fn migrate_credentials(
    path: &str,
    resume: bool,
    read: impl Fn(&str) -> Result<Option<String>, String>,
    put: impl Fn(&str, &str) -> Result<(), String>,
    delete: impl Fn(&str) -> Result<(), String>,
) -> Result<(), String> {
    let backup = format!("{path}.pre-keychain-bak");
    if resume && Path::new(&backup).symlink_metadata().is_err() {
        return Err("找不到可核实的迁移备份，请检查原配置路径。".into());
    }
    let env = Environment::from_config(path);
    let target = env.writer("keychain-migrate").map_err(|e| e.to_string())?;
    creance_proxy::with_store_lock(&target.profile, || {
        let live = migration_snapshot(path, false)?;
        let bytes = if resume {
            migration_snapshot(&backup, true)?
        } else {
            live.clone()
        };
        let mut cfg = config::decode(&bytes)?;
        let mut entries = Vec::new();
        for (name, field) in [
            ("proxy_url", &mut cfg.proxy_url),
            ("approval_bot_token", &mut cfg.approval_bot_token),
        ] {
            if field.is_empty()
                || secret::is_reference(field)
                || (name == "proxy_url" && !proxy_url_has_password(field))
            {
                continue;
            }
            entries.push((name, std::mem::replace(field, format!("keychain:{name}"))));
        }
        if entries.is_empty() {
            if resume {
                return Err("备份中没有可迁移的明文凭据，请检查原配置路径。".into());
            }
            println!("无需迁移，未发现明文凭据。");
            return Ok(());
        }
        if cfg.proxy_url == cfg.approval_bot_token {
            return Err("代理和审批令牌不能共用同一个钥匙串条目。".into());
        }
        let candidate = config::encode(&cfg)?;
        // A crash can occur after publication. A missing key at this point
        // could be an intentional deletion. Only verify, never recreate it.
        let published = resume && live == candidate;
        if !published && live != bytes {
            return Err("当前配置与迁移备份或迁移结果不符，未作修改。".into());
        }
        if !resume
            && !matches!(Path::new(&backup).symlink_metadata(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound)
        {
            return Err("已有迁移备份或路径不可访问。若此前中断，请核对原件后使用 keychain-migrate --resume。".into());
        }
        let unchanged = || migration_snapshot(path, false).is_ok_and(|now| now == live);
        let intact = || migration_snapshot(&backup, true).is_ok_and(|now| now == bytes);
        // Entry names are shared by profiles. Check every destination before
        // the first write and recheck missing entries just before creating.
        let mut missing = Vec::new();
        for (name, value) in &entries {
            match read(name).map_err(|_| "无法读取钥匙串，已停止迁移。")? {
                None if published => return Err(format!("配置已迁移但条目 {name} 缺失，未补写。")),
                None => missing.push((*name, value.as_str())),
                Some(current) if current == *value => {}
                Some(_) => return Err(format!("钥匙串条目 {name} 已有不同内容，未覆盖。")),
            }
        }
        if published {
            if !unchanged() || !intact() {
                return Err("核对期间配置或备份已变化，请检查原件和钥匙串。".into());
            }
            println!("迁移结果已核实。请妥善保管含原始凭据的配置备份 {backup}。");
            return Ok(());
        }
        if !resume {
            creance_vm::private::write_new_file(Path::new(&backup), &bytes)
                .map_err(|e| format!("无法新建配置备份 {backup}（{e}），未迁移。"))?;
        }
        let mut attempted = Vec::new();
        let publish = || -> Result<(), String> {
            for (name, value) in missing {
                if read(name)?.is_some() || !unchanged() || !intact() {
                    return Err("条目、配置或备份已变化".into());
                }
                // A backend may return an error after persisting the value.
                attempted.push((name, value));
                put(name, value)?;
            }
            for (name, value) in &entries {
                if read(name)?.as_ref() != Some(value) {
                    return Err("条目回读不一致".into());
                }
            }
            if !unchanged() || !intact() {
                return Err("原配置或备份已变化".into());
            }
            config::write_private_config(path, &cfg)?;
            if migration_snapshot(path, false)? != candidate || !intact() {
                return Err("配置回读不一致".into());
            }
            Ok(())
        };
        if publish().is_err() {
            // Never delete a value a changed configuration might reference.
            let mut restored = unchanged();
            if restored {
                for (name, value) in attempted.into_iter().rev() {
                    restored &= match read(name) {
                        Ok(None) => true,
                        Ok(Some(current)) if current == value && unchanged() => {
                            delete(name).is_ok() && matches!(read(name), Ok(None))
                        }
                        _ => false,
                    };
                }
            }
            return Err(if restored && unchanged() && intact() {
                format!("迁移失败，原配置和备份 {backup} 已保留。")
            } else {
                format!("迁移失败，无法确认恢复结果。请保留备份 {backup} 并核对配置和钥匙串。")
            });
        }
        println!("已迁移。请妥善保管含原始凭据的配置备份 {backup}。");
        Ok(())
    })
}

/// scheme://user:pass@host 且 pass 非空。
fn proxy_url_has_password(url: &str) -> bool {
    let Some(rest) = url.split("://").nth(1) else {
        return false;
    };
    let Some(authority) = rest.split('/').next() else {
        return false;
    };
    let Some(userinfo) = authority
        .split('@')
        .next()
        .filter(|_| authority.contains('@'))
    else {
        return false;
    };
    userinfo
        .split_once(':')
        .is_some_and(|(_, pass)| !pass.is_empty())
}

/// apply prepares an empty environment. Replacing the host identity of an
/// existing disk would separate the guest from its provisioned identity.
pub fn cmd_apply(file: &str) -> i32 {
    let decl = match crate::apply::load_declaration(file) {
        Ok(d) => d,
        Err(e) => return fail(e),
    };
    let env = Environment::current();
    let target = match Target::for_apply(&env) {
        Ok(target) => target,
        Err(message) => return fail(message.to_string()),
    };
    // F-R35-1: apply 覆盖整套身份+config——与 identity-reset/persona-use
    // 同级的身份变更，审批纪律必须一致（配置了审批通道时）。
    if let Err(e) = config::load(&target.config_path)
        .and_then(|cfg| require_grant(&target.profile, &cfg, "apply"))
    {
        return fail(e);
    }
    match crate::apply::apply_locked(&target, &decl) {
        Ok(notes) => {
            for n in &notes {
                println!("{n}");
            }
            0
        }
        Err(e) => fail(e),
    }
}

#[cfg(test)]
mod backup_tests {
    use super::*;
    use std::{cell::RefCell, collections::HashMap, fs, os::unix::fs::PermissionsExt};

    fn fixture(check: impl FnOnce(&str, &str, &[u8])) {
        let root = std::env::temp_dir().join(format!("creance-migrate-{}", creance_vm::token()));
        fs::create_dir(&root).unwrap();
        let file = root.join("custom.json");
        let path = file.to_str().unwrap();
        let mut cfg = config::default_config();
        cfg.proxy_url = "socks5://test:example@127.0.0.1:23890".into();
        cfg.approval_bot_token = "123:abcdefghijklmnopqrstuvwxyz0123456789".into();
        cfg.approval_chat_id = "1".into();
        config::write_private_config(path, &cfg).unwrap();
        check(
            path,
            &format!("{path}.pre-keychain-bak"),
            &fs::read(path).unwrap(),
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn migration_rechecks_backup_and_config_after_keychain_preflight() {
        for replace_backup in [true, false] {
            fixture(|path, backup, before| {
                let writes = std::cell::Cell::new(0);
                let result = migrate_credentials(
                    path,
                    false,
                    |name| {
                        if name == "proxy_url" && Path::new(backup).exists() {
                            fs::write(if replace_backup { backup } else { path }, "changed")
                                .unwrap();
                        }
                        Ok(None)
                    },
                    |_, _| {
                        writes.set(writes.get() + 1);
                        Ok(())
                    },
                    |_| panic!("nothing written"),
                );
                assert!(result.is_err());
                assert_eq!(writes.get(), 0);
                let (edited, intact) = if replace_backup {
                    (backup, path)
                } else {
                    (path, backup)
                };
                assert_eq!(fs::read(edited).unwrap(), b"changed");
                assert!(fs::read(intact).unwrap() == before);
            });
        }
    }

    #[test]
    fn migration_does_not_publish_if_backup_changed_after_new_entries() {
        fixture(|path, backup, before| {
            let keys = RefCell::new(HashMap::new());
            let result = migrate_credentials(
                path,
                false,
                |name| Ok(keys.borrow().get(name).cloned()),
                |name, value| {
                    keys.borrow_mut().insert(name.to_owned(), value.to_owned());
                    if name == "approval_bot_token" {
                        fs::write(backup, "replaced").unwrap();
                    }
                    Ok(())
                },
                |name| {
                    keys.borrow_mut().remove(name);
                    Ok(())
                },
            );
            assert!(result.is_err());
            assert!(keys.borrow().is_empty());
            assert!(fs::read(path).unwrap() == before);
            assert_eq!(fs::read(backup).unwrap(), b"replaced");
        });
    }

    #[test]
    fn resume_migration_completes_only_missing_keys_and_rechecks_after_publication() {
        use std::os::unix::fs::MetadataExt;
        for completed in 0..=2 {
            fixture(|path, backup, before| {
                creance_vm::private::write_new_file(Path::new(backup), before).unwrap();
                let cfg = config::decode(before).unwrap();
                let entries = [
                    ("proxy_url".to_owned(), cfg.proxy_url),
                    ("approval_bot_token".to_owned(), cfg.approval_bot_token),
                ];
                let keys =
                    RefCell::new(HashMap::from_iter(entries.iter().take(completed).cloned()));
                let run = || {
                    migrate_credentials(
                        path,
                        true,
                        |name| Ok(keys.borrow().get(name).cloned()),
                        |name, value| {
                            assert!(fs::read(path).unwrap() == before);
                            assert!(
                                keys.borrow_mut()
                                    .insert(name.to_owned(), value.to_owned())
                                    .is_none()
                            );
                            Ok(())
                        },
                        |_| panic!("must not delete previous keys"),
                    )
                };
                run().unwrap();
                assert!(*keys.borrow() == HashMap::from(entries));
                let published = fs::File::open(path).unwrap();
                let cfg = config::load(path).unwrap();
                assert_eq!(cfg.proxy_url, "keychain:proxy_url");
                assert_eq!(cfg.approval_bot_token, "keychain:approval_bot_token");
                run().unwrap();
                assert_eq!(
                    fs::metadata(path).unwrap().ino(),
                    published.metadata().unwrap().ino()
                );
                keys.borrow_mut().remove("approval_bot_token");
                assert!(run().is_err());
                assert_eq!(keys.borrow().len(), 1);
                assert!(fs::read(backup).unwrap() == before);
            });
        }
    }

    #[test]
    fn resume_migration_requires_an_intact_private_backup_and_matching_config_before_lookup() {
        fixture(|path, backup, before| {
            let check = || {
                assert!(
                    migrate_credentials(
                        path,
                        true,
                        |_| panic!("unexpected keychain access"),
                        |_, _| panic!(),
                        |_| panic!(),
                    )
                    .is_err()
                );
            };
            check();
            std::os::unix::fs::symlink(path, backup).unwrap();
            check();
            fs::remove_file(backup).unwrap();
            let copy = format!("{backup}.copy");
            creance_vm::private::write_new_file(Path::new(backup), before).unwrap();
            fs::hard_link(backup, &copy).unwrap();
            check();
            fs::remove_file(copy).unwrap();
            fs::set_permissions(backup, fs::Permissions::from_mode(0o640)).unwrap();
            check();
            fs::set_permissions(backup, fs::Permissions::from_mode(0o600)).unwrap();
            fs::write(path, [before, b" "].concat()).unwrap();
            check();
            assert!(fs::read(backup).unwrap() == before);
            assert!(fs::read(path).unwrap() == [before, b" "].concat());
        });
    }

    #[test]
    fn resume_migration_preserves_reused_entries_on_conflict_or_failure() {
        fixture(|path, backup, before| {
            creance_vm::private::write_new_file(Path::new(backup), before).unwrap();
            let cfg = config::decode(before).unwrap();
            for conflict in [false, true] {
                let attempted = std::cell::Cell::new(false);
                let message = migrate_credentials(
                    path,
                    true,
                    |name| match name {
                        "proxy_url" => Ok(Some(cfg.proxy_url.clone())),
                        _ if conflict => Ok(Some("other-profile".into())),
                        _ => Ok(None),
                    },
                    |name, _| {
                        assert!(!conflict && name == "approval_bot_token");
                        attempted.set(true);
                        Err("fake-failure".to_owned())
                    },
                    |_| panic!("must not delete a reused credential"),
                )
                .unwrap_err();
                assert_eq!(attempted.get(), !conflict);
                assert!(!message.contains("fake-failure") && !message.contains("other-profile"));
                assert!(fs::read(path).unwrap() == before && fs::read(backup).unwrap() == before);
            }
        });
    }

    #[test]
    fn ordinary_migration_with_existing_backup_does_not_prompt_keychain() {
        fixture(|path, backup, before| {
            creance_vm::private::write_new_file(Path::new(backup), before).unwrap();
            let message = migrate_credentials(
                path,
                false,
                |_| panic!("only an explicit resume may consult the keychain"),
                |_, _| panic!(),
                |_| panic!(),
            )
            .unwrap_err();
            assert!(message.contains("--resume"));
            assert!(fs::read(path).unwrap() == before && fs::read(backup).unwrap() == before);
        });
    }

    #[test]
    fn keychain_migration_preserves_previous_backups_before_any_external_write() {
        fixture(|path, backup, before| {
            let existing = config::decode(before).unwrap().approval_bot_token;
            let keys = RefCell::new(HashMap::from([("approval_bot_token".to_owned(), existing)]));
            let run = || {
                migrate_credentials(
                    path,
                    false,
                    |name| Ok(keys.borrow().get(name).cloned()),
                    |name, value| {
                        assert_eq!(name, "proxy_url");
                        assert!(fs::read(backup).unwrap() == before);
                        assert_eq!(
                            fs::metadata(backup).unwrap().permissions().mode() & 0o777,
                            0o600
                        );
                        let env = Environment::from_config(path);
                        assert!(
                            crate::lifecycle::acquire(env.profile(), "identity-reset").is_err()
                        );
                        assert!(
                            keys.borrow_mut()
                                .insert(name.to_owned(), value.to_owned())
                                .is_none()
                        );
                        Ok(())
                    },
                    |_| panic!("no cleanup on success"),
                )
            };
            fs::write(backup, "previous").unwrap();
            assert!(run().is_err());
            assert!(fs::read(path).unwrap() == before);
            assert_eq!(fs::read(backup).unwrap(), b"previous");
            fs::remove_file(backup).unwrap();
            run().unwrap();
            let cfg = config::load(path).unwrap();
            assert_eq!(cfg.proxy_url, "keychain:proxy_url");
            assert_eq!(cfg.approval_bot_token, "keychain:approval_bot_token");
            run().unwrap();
        });
    }

    #[test]
    fn migration_preflights_all_entries_and_refuses_backend_errors() {
        fixture(|path, backup, before| {
            for conflict in [Err("fake-failure".into()), Ok(Some("other-profile".into()))] {
                let err = migrate_credentials(
                    path,
                    false,
                    |name| {
                        if name == "proxy_url" {
                            Ok(None)
                        } else {
                            conflict.clone()
                        }
                    },
                    |_, _| panic!("must preflight both entries"),
                    |_| panic!("must preserve existing keys"),
                )
                .unwrap_err();
                assert!(!err.contains("other-profile") && !err.contains("fake-failure"));
                assert!(fs::read(path).unwrap() == before);
                assert!(!Path::new(backup).exists());
            }
        });
    }

    #[test]
    fn migration_failure_does_not_leave_first_credential() {
        for fail_after_write in [false, true] {
            fixture(|path, backup, before| {
                let entries = RefCell::new(HashMap::new());
                let error = migrate_credentials(
                    path,
                    false,
                    |name| Ok(entries.borrow().get(name).cloned()),
                    |name, value| {
                        if name == "proxy_url" || fail_after_write {
                            entries
                                .borrow_mut()
                                .insert(name.to_owned(), value.to_owned());
                        }
                        if name == "approval_bot_token" {
                            return Err("fake-failure".into());
                        }
                        Ok(())
                    },
                    |name| {
                        entries.borrow_mut().remove(name);
                        Ok(())
                    },
                )
                .unwrap_err();
                assert!(fs::read(path).unwrap() == before);
                assert!(fs::read(backup).unwrap() == before);
                assert!(
                    entries.borrow().is_empty(),
                    "migration left a new key behind"
                );
                assert!(!error.contains("fake-failure"));
            });
        }
    }

    #[test]
    fn migration_readback_protects_reused_and_concurrently_changed_entries() {
        fixture(|path, backup, before| {
            let entries = RefCell::new(HashMap::from([(
                "proxy_url".to_owned(),
                config::decode(before).unwrap().proxy_url,
            )]));
            let error = migrate_credentials(
                path,
                false,
                |name| Ok(entries.borrow().get(name).cloned()),
                |name, _| {
                    assert_eq!(name, "approval_bot_token");
                    entries
                        .borrow_mut()
                        .insert(name.to_owned(), "other-profile".into());
                    Ok(())
                },
                |_| panic!("must not delete reused or replaced entries"),
            )
            .unwrap_err();
            assert!(error.contains("无法确认") && !error.contains("other-profile"));
            assert!(fs::read(path).unwrap() == before && fs::read(backup).unwrap() == before);
        });
    }

    #[test]
    fn migration_publication_failure_requires_verified_cleanup() {
        for incomplete in [false, true] {
            fixture(|path, backup, before| {
                let journal = Path::new(path)
                    .parent()
                    .unwrap()
                    .join(config::PROXY_JOURNAL);
                let entries = RefCell::new(HashMap::new());
                let error = migrate_credentials(
                    path,
                    false,
                    |name| Ok(entries.borrow().get(name).cloned()),
                    |name, value| {
                        entries
                            .borrow_mut()
                            .insert(name.to_owned(), value.to_owned());
                        if name == "approval_bot_token" {
                            fs::create_dir(&journal).unwrap();
                        }
                        Ok(())
                    },
                    |name| {
                        if !incomplete || name == "proxy_url" {
                            entries.borrow_mut().remove(name);
                        }
                        Ok(())
                    },
                )
                .unwrap_err();
                assert_eq!(error.contains("无法确认"), incomplete);
                assert_eq!(entries.borrow().len(), usize::from(incomplete));
                assert!(fs::read(path).unwrap() == before && fs::read(backup).unwrap() == before);
                assert!(journal.exists());
            });
        }
    }

    #[test]
    fn pending_proxy_blocks_keychain_changes_before_backend_access() {
        fixture(|path, backup, before| {
            let env = Environment::from_config(path);
            fs::create_dir_all(Path::new(env.profile()).join(config::PROXY_JOURNAL)).unwrap();
            for op in ["keychain-set", "keychain-delete"] {
                assert!(
                    change_keychain(&env, op, || panic!("unexpected keychain access")).is_err()
                );
            }
            assert!(
                migrate_credentials(path, false, |_| panic!(), |_, _| panic!(), |_| panic!())
                    .is_err()
            );
            assert!(fs::read(path).unwrap() == before && !Path::new(backup).exists());
        });
    }
}
