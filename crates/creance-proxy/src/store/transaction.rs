//! A proxy revision spans two files and, optionally, an OS keychain item.
//! Keep the originals until the final read-back. Recovery never writes to the
//! keychain. It may confirm a fully published pair or undo our own file writes.
use super::{MAX_STORE_SIZE, Store, decode_store, encode_store};
use creance_vm::{
    config::{self, Config, PROXY_RECOVERY},
    private, secret,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Read,
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
};

pub(super) trait Credentials {
    fn read(&self, reference: &str) -> Result<String, String>;
    fn set(&self, entry: &str, value: &str) -> Result<(), String>;
}
pub(super) struct System;
impl Credentials for System {
    fn read(&self, reference: &str) -> Result<String, String> {
        secret::resolve(reference)
    }
    fn set(&self, entry: &str, value: &str) -> Result<(), String> {
        secret::store(entry, value)
    }
}

const REFUSED: &str = "代理资料已变更或无法核对，未覆盖现有文件。";
const UNAVAILABLE: &str = "无法核实原钥匙串条目，请先检查系统钥匙串。";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Intent {
    version: u8,
    binding: String,
    old_config: String,
    old_store: String,
    new_config: String,
    new_store: String,
}

fn digest(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

fn read(path: &Path, limit: u64) -> Result<Vec<u8>, String> {
    let file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
        .map_err(|_| REFUSED)?;
    let meta = file.metadata().map_err(|_| REFUSED)?;
    if !meta.is_file() || meta.nlink() != 1 || meta.len() > limit {
        return Err(REFUSED.into());
    }
    let mut bytes = Vec::new();
    file.take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| REFUSED)?;
    if bytes.len() as u64 > limit {
        return Err(REFUSED.into());
    }
    Ok(bytes)
}
fn sync(dir: &Path) -> Result<(), String> {
    fs::File::open(dir)
        .and_then(|f| f.sync_all())
        .map_err(|_| "无法确认代理资料已写入磁盘。".into())
}

struct Files<'a> {
    profile: &'a Path,
    config: &'a Path,
    store: PathBuf,
    journal: PathBuf,
}
impl<'a> Files<'a> {
    fn new(profile: &'a str, config_path: &'a str) -> Result<Self, String> {
        crate::service::validate_profile_config(profile, config_path)?;
        let root = Path::new(profile);
        let proxy = root.join("proxy");
        if !proxy.symlink_metadata().is_ok_and(|m| m.is_dir()) {
            return Err(REFUSED.into());
        }
        Ok(Self {
            profile: root,
            config: Path::new(config_path),
            store: proxy.join("sources.json"),
            journal: root.join(config::PROXY_JOURNAL),
        })
    }
    fn binding(&self) -> Result<String, String> {
        let root = self.profile.canonicalize().map_err(|_| REFUSED)?;
        Ok(digest(
            root.join(self.config.file_name().ok_or(REFUSED)?)
                .as_os_str()
                .as_encoded_bytes(),
        ))
    }
    fn current(&self) -> Result<(Vec<u8>, Vec<u8>), String> {
        Ok((
            read(self.config, config::MAX_CONFIG_SIZE)?,
            read(&self.store, MAX_STORE_SIZE as u64)?,
        ))
    }
    fn prepare(
        &self,
        cfg: &[u8],
        sources: &[u8],
        next_cfg: &[u8],
        next_sources: &[u8],
    ) -> Result<Intent, String> {
        let intent = Intent {
            version: 1,
            binding: self.binding()?,
            old_config: digest(cfg),
            old_store: digest(sources),
            new_config: digest(next_cfg),
            new_store: digest(next_sources),
        };
        let data = serde_json::to_vec(&intent).map_err(|_| REFUSED)?;
        private::publish_new_dir(&self.journal, |stage| {
            private::write_new_file(&stage.join("config.before"), cfg)?;
            private::write_new_file(&stage.join("sources.before"), sources)?;
            private::write_new_file(&stage.join("intent.json"), &data)?;
            sync(stage)
        })?;
        sync(self.journal.parent().ok_or(REFUSED)?).map_err(|_| PROXY_RECOVERY)?;
        Ok(intent)
    }
    fn finish(&self) -> Result<(), String> {
        // Removing separate backups in place would leave an unreadable journal
        // if the process stopped midway through cleanup.
        let retired = self
            .journal
            .with_file_name(format!(".settled-{}", creance_vm::token()));
        private::move_new(&self.journal, &retired).map_err(|_| PROXY_RECOVERY)?;
        sync(retired.parent().ok_or(REFUSED)?)?;
        for name in ["config.before", "sources.before", "intent.json"] {
            let _ = fs::remove_file(retired.join(name));
        }
        let _ = fs::remove_dir(retired);
        Ok(())
    }
    fn undo(&self, intent: &Intent, old_cfg: &[u8], old_sources: &[u8]) -> Result<(), String> {
        // Check BOTH before changing either. A later editor owns its bytes.
        let (cfg, sources) = self.current()?;
        let c = digest(&cfg);
        let s = digest(&sources);
        if (c != intent.old_config && c != intent.new_config)
            || (s != intent.old_store && s != intent.new_store)
        {
            return Err(PROXY_RECOVERY.into());
        }
        if c == intent.new_config {
            replace(self.config, &c, old_cfg)?;
        }
        if s == intent.new_store {
            replace(&self.store, &s, old_sources)?;
        }
        let (cfg, sources) = self.current()?;
        if cfg != old_cfg || sources != old_sources {
            return Err(PROXY_RECOVERY.into());
        }
        self.finish()
    }
}

fn replace(path: &Path, expected: &str, bytes: &[u8]) -> Result<(), String> {
    if digest(&read(path, MAX_STORE_SIZE as u64)?) != expected {
        return Err(REFUSED.into());
    }
    creance_vm::write_private_atomic(path.to_str().ok_or(REFUSED)?, bytes)?;
    sync(
        path.parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new(".")),
    )
}

/// Hold the exact inputs from before revocation. A revision string alone
/// cannot detect a concurrent import or an edit by another program.
pub(super) struct Revision<'a> {
    files: Files<'a>,
    old_cfg: Vec<u8>,
    old_sources: Vec<u8>,
    old_endpoint: String,
    pub config: Config,
    pub store: Store,
}

impl<'a> Revision<'a> {
    pub fn open(profile: &'a str, config_path: &'a str) -> Result<Self, String> {
        let files = Files::new(profile, config_path)?;
        let (old_cfg, old_sources) = files.current()?;
        let config = config::decode(&old_cfg)?;
        let store = decode_store(&old_sources)?;
        let old_endpoint = store.endpoint();
        Ok(Self {
            files,
            old_cfg,
            old_sources,
            old_endpoint,
            config,
            store,
        })
    }

    /// All callers hold the store lock. Never expose credential backend errors.
    pub fn commit(self, update_endpoint: bool, keys: &impl Credentials) -> Result<Store, String> {
        let Self {
            files,
            old_cfg,
            old_sources,
            old_endpoint,
            config: mut cfg,
            mut store,
        } = self;
        let was_applied = !cfg.proxy_revision.is_empty();
        store.revision = creance_vm::token();
        cfg.proxy_revision = store.revision.clone();
        let endpoint = store.endpoint();
        let external = secret::is_reference(&cfg.proxy_url);
        if update_endpoint && !external {
            cfg.proxy_url = endpoint.clone();
        }
        let next_cfg = config::encode(&cfg)?;
        let next_sources = encode_store(&store)?;
        let prior = if external {
            Some(keys.read(&cfg.proxy_url).map_err(|_| UNAVAILABLE)?)
        } else {
            None
        };
        if was_applied && prior.as_ref().is_some_and(|value| value != &old_endpoint) {
            return Err("钥匙串内容与原托管端点不一致，已停止修改。".into());
        }
        if !update_endpoint && prior.as_ref().unwrap_or(&cfg.proxy_url) != &endpoint {
            return Err(REFUSED.into());
        }
        let (live_cfg, live_sources) = files.current()?;
        if live_cfg != old_cfg || live_sources != old_sources {
            return Err(REFUSED.into());
        }
        let intent = files.prepare(&old_cfg, &old_sources, &next_cfg, &next_sources)?;
        let verify = || {
            let (config, sources) = files.current()?;
            if config != next_cfg || sources != next_sources {
                return Err(REFUSED.to_owned());
            }
            Ok(())
        };
        let mut attempted = false;
        let result = (|| {
            replace(&files.store, &intent.old_store, &next_sources)?;
            replace(files.config, &intent.old_config, &next_cfg)?;
            verify()?;
            if let Some(old) = prior.as_ref() {
                if keys.read(&cfg.proxy_url).as_ref() != Ok(old) {
                    return Err(UNAVAILABLE.to_owned());
                }
                if old != &endpoint {
                    attempted = true;
                    keys.set(&cfg.proxy_url[secret::PREFIX.len()..], &endpoint)
                        .map_err(|_| UNAVAILABLE)?;
                }
                if keys.read(&cfg.proxy_url).as_ref() != Ok(&endpoint) {
                    return Err(UNAVAILABLE.to_owned());
                }
                verify()?;
            }
            Ok(())
        })();
        if result.is_err() {
            if let Some(old) = prior {
                // A failed set may have taken effect. Compensate only a value we
                // attempted to write and can still identify, then read it back.
                let current = keys.read(&cfg.proxy_url).map_err(|_| PROXY_RECOVERY)?;
                if current != old {
                    if !attempted || current != endpoint {
                        return Err(PROXY_RECOVERY.into());
                    }
                    keys.set(&cfg.proxy_url[secret::PREFIX.len()..], &old)
                        .map_err(|_| PROXY_RECOVERY)?;
                    if keys.read(&cfg.proxy_url).as_ref() != Ok(&old) {
                        return Err(PROXY_RECOVERY.into());
                    }
                }
            }
            files
                .undo(&intent, &old_cfg, &old_sources)
                .map_err(|_| PROXY_RECOVERY)?;
            return Err("代理变更失败，已核对并恢复原资料。".into());
        }
        files.finish()?;
        Ok(store)
    }
}

pub(super) fn recover(
    profile: &str,
    config_path: &str,
    keys: &impl Credentials,
) -> Result<&'static str, String> {
    let files = Files::new(profile, config_path)?;
    let meta = files
        .journal
        .symlink_metadata()
        .map_err(|_| PROXY_RECOVERY)?;
    if !meta.is_dir() || meta.mode() & 0o077 != 0 || meta.uid() != private::current_uid() {
        return Err(PROXY_RECOVERY.into());
    }
    let data = read(&files.journal.join("intent.json"), 4096)?;
    let intent: Intent = serde_json::from_slice(&data).map_err(|_| PROXY_RECOVERY)?;
    if intent.version != 1 || intent.binding != files.binding()? {
        return Err("恢复记录版本或配置身份不符，已保留现场。".into());
    }
    let old_cfg = read(
        &files.journal.join("config.before"),
        config::MAX_CONFIG_SIZE,
    )?;
    let old_sources = read(&files.journal.join("sources.before"), MAX_STORE_SIZE as u64)?;
    if digest(&old_cfg) != intent.old_config || digest(&old_sources) != intent.old_store {
        return Err(PROXY_RECOVERY.into());
    }
    let previous = config::decode(&old_cfg)?;
    let original = decode_store(&old_sources)?;
    let (cfg, sources) = files.current()?;
    let complete = digest(&cfg) == intent.new_config && digest(&sources) == intent.new_store;
    let actual = if secret::is_reference(&previous.proxy_url) {
        Some(keys.read(&previous.proxy_url).map_err(|_| PROXY_RECOVERY)?)
    } else {
        None
    };
    // A credential lookup can wait on the user. Data observed before
    // that wait no longer proves which pair is present at retirement.
    if actual.is_some() {
        let (live_cfg, live_sources) = files.current()?;
        if live_cfg != cfg || live_sources != sources {
            return Err(PROXY_RECOVERY.into());
        }
    }
    if complete {
        let current = config::decode(&cfg)?;
        let store = decode_store(&sources)?;
        let reference_matches = if actual.is_some() {
            current.proxy_url == previous.proxy_url
        } else {
            !secret::is_reference(&current.proxy_url)
        };
        if reference_matches
            && !store.revision.is_empty()
            && store.revision == current.proxy_revision
            && actual.as_ref().unwrap_or(&current.proxy_url) == &store.endpoint()
        {
            files.finish()?;
            return Ok("代理配置、来源和端点已核对。未重启服务或重试原操作。");
        }
    }
    // If a crash lost the in-memory old credential, the old managed endpoint
    // is the only proof available. Never guess an unrelated external value.
    if actual.is_some_and(|value| value != original.endpoint()) {
        return Err(PROXY_RECOVERY.into());
    }
    files.undo(&intent, &old_cfg, &old_sources)?;
    Ok("已恢复原代理配置和来源，未重试原操作。")
}

#[cfg(test)]
#[path = "transaction_tests.rs"]
mod tests;
