//! The managed proxy: Cage's private proxy sources, the applied node, and the
//! SOCKS5 endpoint the whole guest traffic is pinned to.
//!
//! The store lives at `<profile>/proxy/sources.json`. It is the single source
//! of truth for the endpoint: config.json must name the same endpoint and
//! revision or the gate stays closed.

mod transaction;

use creance_vm::{iso8601_now, token};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::net::{Ipv4Addr, TcpListener};
use std::path::Path;

/// The select-group name every runtime config routes MATCH to. A common
/// generic name, not a product brand — the group string appears in core
/// configs and API responses; "CAGE" was a fleet marker (2026-11-21
/// de-clustering). PROXY is among the most frequent group names in real
/// subscription configs, which is the crowd to blend into.
pub const GROUP: &str = "PROXY";
/// 8 MiB cap per subscription import.
pub const MAX_IMPORT: usize = 8 << 20;
const MAX_STORE_SIZE: usize = 32 << 20;

/// Infrastructure DNS used only to bootstrap the core's own server domains.
/// Guest DNS stays behind the cage egress; there is no host resolver fallback.
pub fn bootstrap_dns_urls() -> Vec<String> {
    vec![
        "https://1.1.1.1/dns-query".to_owned(),
        "https://223.5.5.5/dns-query".to_owned(),
    ]
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Node {
    pub id: String,
    pub name: String,
    #[serde(rename = "type")]
    pub node_type: String,
    pub config: serde_json::Map<String, serde_json::Value>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct NodeIssue {
    pub index: usize,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub r#type: String,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Source {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub url: String,
    pub interval_hours: u32,
    pub updated_at: String,
    pub attempted_at: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub error: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub usage: String,
    pub nodes: Vec<Node>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skipped: Vec<NodeIssue>,
}

impl Source {
    fn from_data(
        id: String,
        name: &str,
        url: &str,
        data: &[u8],
        interval_hours: u32,
        usage: &str,
    ) -> Result<Self, String> {
        let name = name.trim();
        if name.is_empty() || name.len() > 100 {
            return Err("请填写 1–100 字节的来源名称".to_owned());
        }
        let (nodes, skipped) = crate::import::parse_nodes(data, &id)?;
        let now = iso8601_now();
        Ok(Self {
            id,
            name: name.to_owned(),
            url: url.to_owned(),
            interval_hours,
            updated_at: now.clone(),
            attempted_at: now,
            error: String::new(),
            usage: usage.to_owned(),
            nodes,
            skipped,
        })
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Store {
    pub version: u32,
    pub port: u16,
    pub auth: String,
    #[serde(default)]
    pub revision: String,
    #[serde(default)]
    pub selected: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub chain: Vec<String>,
    #[serde(default)]
    pub sources: Vec<Source>,
}

/// The proxy's private directory inside a profile.
pub fn dir(profile: &str) -> String {
    creance_vm::paths::join(profile, "proxy")
}

/// The core's control socket, hash-spaced so profiles never collide.
/// (Unix-only product: macOS + Linux. The last cfg!(windows) branch died
/// with the platform decision, 2026-11-21.)
pub fn socket(profile: &str) -> String {
    let h = Sha256::digest(creance_vm::paths::clean(profile).as_bytes());
    format!(
        "/tmp/managed-core-{}-{}/control.sock",
        users_uid(),
        hex::encode(&h[..4])
    )
}

#[allow(unsafe_code)] // libc::getuid is a trivially safe FFI read
fn users_uid() -> u32 {
    #[cfg(unix)]
    {
        unsafe { libc::getuid() }
    }
}

/// The managed core's loopback port when no store exists yet — the
/// single spelling callers fall back to (main.rs, escape probes).
pub const DEFAULT_PORT: u16 = 17896;

fn loopback_port_available(port: u16) -> bool {
    TcpListener::bind((Ipv4Addr::LOCALHOST, port)).is_ok()
}

fn allocate_loopback_port() -> Result<u16, String> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .map_err(|e| format!("无法分配空闲回环代理端口：{e}"))?;
    listener
        .local_addr()
        .map(|a| a.port())
        .map_err(|e| format!("无法读取回环代理端口：{e}"))
}

/// Moves the managed core away from an occupied loopback port. We never
/// inspect, attach to, or kill the unknown listener; relocation is the only
/// safe recovery. The caller persists the store/config pair under the store
/// lock. Returning false means the original port was available.
fn relocate_port_if_in_use(store: &mut Store) -> Result<bool, String> {
    if loopback_port_available(store.port) {
        return Ok(false);
    }
    store.port = allocate_loopback_port()?;
    Ok(true)
}

fn read_sources(path: &Path) -> std::io::Result<Vec<u8>> {
    use std::io::Read;
    let mut bytes = Vec::new();
    std::fs::File::open(path)?
        .take(MAX_STORE_SIZE as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > MAX_STORE_SIZE {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "代理来源超过 32 MiB",
        ));
    }
    Ok(bytes)
}

/// Loads the store, yielding a fresh one when absent. A malformed store
/// fails loudly: proxy credentials must never be silently reset.
pub fn load(profile: &str) -> Result<Store, String> {
    creance_vm::config::require_proxy_settled(Path::new(profile))?;
    let path = Path::new(&dir(profile)).join("sources.json");
    let bytes = match read_sources(&path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Store::fresh()),
        // Fail closed on permission/IO errors: a fresh store would mint a
        // new random auth and the next save would overwrite the real file.
        Err(e) => return Err(format!("cannot read {}: {e}", path.display())),
    };
    creance_vm::config::require_proxy_settled(Path::new(profile))?;
    decode_store(&bytes)
}

/// Validate an existing store in memory using the same rules as an on-disk
/// store. Only `load` can turn a missing file into a fresh local store.
pub fn decode_store(bytes: &[u8]) -> Result<Store, String> {
    if bytes.len() > MAX_STORE_SIZE {
        return Err("Creance 代理配置无效，请恢复私有配置备份".to_owned());
    }
    let s: Store = serde_json::from_slice(bytes)
        .map_err(|_| "Creance 代理配置无效，请恢复私有配置备份".to_owned())?;
    if s.version != 1 || !(1024..=65535).contains(&s.port) || s.auth.len() != 48 {
        return Err("Creance 代理配置无效，请恢复私有配置备份".to_owned());
    }
    Ok(s)
}

/// Serializes with a two-space indent, the same shape users may inspect.
fn encode_store(store: &Store) -> Result<Vec<u8>, String> {
    let mut bytes = serde_json::to_vec_pretty(store).map_err(|e| e.to_string())?;
    bytes.push(b'\n');
    if bytes.len() > MAX_STORE_SIZE {
        return Err("代理来源配置总大小超过 32 MiB，请减少来源或节点；原配置已保留".to_owned());
    }
    Ok(bytes)
}

pub fn save(profile: &str, store: &Store) -> Result<(), String> {
    creance_vm::config::require_proxy_settled(Path::new(profile))?;
    let bytes = encode_store(store)?;
    write_private(
        Path::new(&dir(profile))
            .join("sources.json")
            .to_str()
            .unwrap_or_default(),
        &bytes,
    )
}

/// Atomically publishes a private file: temp file, fsync, rename.
pub fn write_private(path: &str, data: &[u8]) -> Result<(), String> {
    let parent = creance_vm::paths::join(path.rsplit_once('/').map(|(d, _)| d).unwrap_or("."), "");
    creance_vm::private::ensure_private_dir(&parent).map_err(|e| e.to_string())?;
    let (mut file, tmp) =
        creance_vm::private::create_private_temp(&parent, "proxy").map_err(|e| e.to_string())?;
    use std::io::Write;
    if let Err(e) = file.write_all(data).and_then(|_| file.sync_all()) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e.to_string());
    }
    drop(file);
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        e.to_string()
    })
}

impl Store {
    fn fresh() -> Self {
        Self {
            version: 1,
            port: DEFAULT_PORT,
            auth: token(),
            ..Default::default()
        }
    }

    /// Restore sources and a valid route preference. The local endpoint and
    /// revision belong to the destination, which must apply the route again.
    pub fn for_restore(&self) -> Result<Self, String> {
        if !self.selected.is_empty() {
            self.route()?;
        } else if !self.chain.is_empty() {
            return Err("代理链缺少最终出口，无法恢复".to_owned());
        }
        Ok(Self {
            sources: self.sources.clone(),
            selected: self.selected.clone(),
            chain: self.chain.clone(),
            ..Self::fresh()
        })
    }

    /// The SOCKS5 endpoint guests are pinned to: loopback only, a generic
    /// username (no product brand — the credentials appear in core logs
    /// and configs), a 48-hex password from the store.
    pub fn endpoint(&self) -> String {
        format!("socks5://session:{}@127.0.0.1:{}", self.auth, self.port)
    }

    /// Validate the same snapshot that supplied the displayed node list.
    pub fn check_applied(&self, endpoint: &str, revision: &str) -> Result<(), String> {
        if self.find(&self.selected).is_none() {
            return Err("尚未选择代理节点，请在网络与代理中添加来源并选择节点".to_owned());
        }
        if revision.is_empty()
            || self.revision.is_empty()
            || revision != self.revision
            || endpoint != self.endpoint()
        {
            return Err("代理节点尚未应用或配置不一致，请重新应用节点；外网保持关闭".to_owned());
        }
        self.route()?;
        Ok(())
    }

    pub fn find(&self, id: &str) -> Option<&Node> {
        self.sources
            .iter()
            .flat_map(|s| s.nodes.iter())
            .find(|n| n.id == id)
    }

    pub fn count(&self) -> usize {
        self.sources.iter().map(|s| s.nodes.len()).sum()
    }

    /// The actual hops from entry to exit. An explicit chain overrides
    /// node-level dialers without touching subscription credentials.
    pub fn route(&self) -> Result<Vec<String>, String> {
        if self.find(&self.selected).is_none() {
            return Err("请先选择有效的最终出口".to_owned());
        }
        if !self.chain.is_empty() {
            if self.chain.last().map(String::as_str) != Some(self.selected.as_str()) {
                return Err("代理链与最终出口不一致，请重新配置代理".to_owned());
            }
            let mut seen = std::collections::HashSet::new();
            for id in &self.chain {
                if self.find(id).is_none() {
                    return Err("代理链中的节点已被移除，请重新选择；原配置已保留".to_owned());
                }
                if !seen.insert(id.clone()) {
                    return Err("代理链不能重复使用同一个节点".to_owned());
                }
            }
            return Ok(self.chain.clone());
        }
        let mut reversed = Vec::new();
        let mut seen = std::collections::HashSet::new();
        let mut id = self.selected.clone();
        while !id.is_empty() {
            let Some(node) = self.find(&id) else {
                return Err("导入的代理链存在循环或缺失节点，请检查来源配置".to_owned());
            };
            if !seen.insert(id.clone()) {
                return Err("导入的代理链存在循环或缺失节点，请检查来源配置".to_owned());
            }
            reversed.push(id.clone());
            id = node
                .config
                .get("dialer-proxy")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_owned();
        }
        reversed.reverse();
        Ok(reversed)
    }

    /// Registers a subscription source WITHOUT fetching it (声明式重建)：
    /// the declaration is pure disk state — nodes appear after the next
    /// `proxy-refresh`. Name collisions update the URL in place.
    pub fn declare_source(&mut self, name: &str, url: &str) -> Result<(), String> {
        let name = name.trim();
        if name.is_empty() || name.len() > 100 {
            return Err("请填写 1–100 字节的来源名称".to_owned());
        }
        if !url.starts_with("https://") && !url.starts_with("http://") {
            return Err("订阅 url 须为 http(s)".to_owned());
        }
        if let Some(existing) = self.sources.iter_mut().find(|s| s.name == name) {
            existing.url = url.to_owned();
            return Ok(());
        }
        self.sources.push(Source {
            id: token()[..16].to_owned(),
            name: name.to_owned(),
            url: url.to_owned(),
            interval_hours: 0,
            updated_at: String::new(),
            attempted_at: String::new(),
            error: String::new(),
            usage: "declared".to_owned(),
            nodes: Vec::new(),
            skipped: Vec::new(),
        });
        Ok(())
    }

    /// Add one source and return the number of nodes imported from it.
    pub fn import_source(
        &mut self,
        name: &str,
        url: &str,
        data: &[u8],
        interval_hours: u32,
        usage: &str,
    ) -> Result<usize, String> {
        let source = Source::from_data(
            token()[..16].to_owned(),
            name,
            url,
            data,
            interval_hours,
            usage,
        )?;
        let count = source.nodes.len();
        self.sources.push(source);
        Ok(count)
    }

    /// Commit only if this exact source survived the unlocked fetch. Other
    /// sources may have changed, and timestamps alone have second precision.
    pub fn refresh_source(&mut self, expected: &Source, data: &[u8]) -> Result<(), String> {
        let i = self
            .sources
            .iter()
            .position(|s| s == expected)
            .ok_or("来源在刷新期间已被修改或删除，未写入本次结果")?;
        let source = Source::from_data(
            expected.id.clone(),
            &expected.name,
            &expected.url,
            data,
            expected.interval_hours,
            "refresh",
        )?;
        // A refresh must retain every hop of the current route.
        let route = if self.selected.is_empty() {
            Vec::new()
        } else {
            self.route()?
        };
        let available: std::collections::HashSet<&str> =
            source.nodes.iter().map(|n| n.id.as_str()).collect();
        for old in &self.sources[i].nodes {
            if route.contains(&old.id) && !available.contains(old.id.as_str()) {
                let reason = source
                    .skipped
                    .iter()
                    .find(|issue| issue.name == old.name)
                    .map(|issue| issue.reason.clone())
                    .unwrap_or_else(|| "节点未包含在更新中".to_owned());
                return Err(format!(
                    "订阅更新移除或跳过了当前出口或中转节点 {:?}：{}；原配置已保留，请先应用其他节点再更新",
                    old.name, reason
                ));
            }
        }
        self.sources[i] = source;
        Ok(())
    }

    /// The generated mihomo configuration (see `runtime`).
    pub fn runtime_yaml(&self, profile: &str) -> Result<Vec<u8>, String> {
        crate::runtime::generate(self, profile)
    }

    /// Removes one source by name, its nodes with it. The current route must
    /// not run through it: the owner applies another node first, the rule a
    /// refresh follows too ([`Store::refresh_source`]). Answers how many nodes left.
    pub fn remove_source(&mut self, name: &str) -> Result<usize, String> {
        let name = name.trim();
        // The bound every source name is created under; it also bounds what
        // the refusal echoes back.
        if name.is_empty() || name.len() > 100 {
            return Err("来源名称须为 1–100 字节".to_owned());
        }
        let Some(i) = self.sources.iter().position(|s| s.name == name) else {
            return Err(format!("来源 {name:?} 不存在"));
        };
        let route = if self.selected.is_empty() {
            Vec::new()
        } else {
            self.route()?
        };
        if self.sources[i].nodes.iter().any(|n| route.contains(&n.id)) {
            return Err("当前出口或中转节点在这个来源里：请先应用其他节点，再删除来源".to_owned());
        }
        Ok(self.sources.remove(i).nodes.len())
    }
}

/// An exclusive flock on the profile's store lock file. Hold it across a
/// whole load → modify → save sequence so concurrent importers, refreshes,
/// and selections cannot overwrite each other's sources (FINDING-014).
pub struct StoreLock {
    fd: std::os::unix::io::RawFd,
}

#[allow(unsafe_code)] // libc::flock/close on our own private lock file
impl Drop for StoreLock {
    fn drop(&mut self) {
        unsafe {
            libc::flock(self.fd, libc::LOCK_UN);
            libc::close(self.fd);
        }
    }
}

enum LockMode {
    Write,
    Recover,
    Check,
}

/// Gate checks must never wait behind a writer that is revoking the gate.
pub fn try_with_store_lock<T>(
    profile: &str,
    f: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    let _guard = store_lock(profile, LockMode::Check)?;
    f()
}

/// Takes the profile's store lock (an exclusive flock on `proxy/.lock`).
#[allow(unsafe_code)] // libc::flock/close on our own private lock file
fn store_lock(profile: &str, mode: LockMode) -> Result<StoreLock, String> {
    let check_pending = || {
        if !matches!(mode, LockMode::Recover) {
            creance_vm::config::require_proxy_settled(Path::new(profile))?;
        }
        if creance_vm::config::identity_pending(Path::new(profile)) {
            return Err("身份切换记录需要核对，已停止修改代理配置。".to_owned());
        }
        Ok(())
    };
    check_pending()?;
    let d = dir(profile);
    let checking = matches!(mode, LockMode::Check);
    if checking {
        if !std::fs::symlink_metadata(&d).is_ok_and(|m| m.is_dir()) {
            return Err("代理目录不可用。".to_owned());
        }
    } else {
        creance_vm::private::ensure_private_dir(&d).map_err(|e| e.to_string())?;
    }
    let path = Path::new(&d).join(".lock");
    use std::os::unix::fs::OpenOptionsExt;
    let file = std::fs::OpenOptions::new()
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .mode(0o600)
        .create(true)
        .write(true)
        .truncate(false)
        .open(&path)
        .map_err(|e| format!("cannot open store lock: {e}"))?;
    let fd = std::os::unix::io::IntoRawFd::into_raw_fd(file);
    unsafe {
        if libc::flock(fd, libc::LOCK_EX | if checking { libc::LOCK_NB } else { 0 }) != 0 {
            let err = std::io::Error::last_os_error();
            libc::close(fd);
            return Err(format!("cannot lock store: {err}"));
        }
    }
    let guard = StoreLock { fd };
    // A competing switch may have left a journal while we waited.
    check_pending()?;
    Ok(guard)
}

/// Runs `f` while holding the profile's store lock, serializing every
/// load → modify → save sequence against the same profile (FINDING-014).
/// Callers must not nest this: `select_with_revocation` and `start_with_revocation` lock
/// internally, so wrap only their own unlocked steps.
pub fn with_store_lock<T>(
    profile: &str,
    f: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    let _guard = store_lock(profile, LockMode::Write)?;
    f()
}

/// Explicit, local-only recovery. Never restarts the proxy or replays a credential write.
pub fn recover_revision(profile: &str, config_path: &str) -> Result<&'static str, String> {
    crate::service::validate_profile_config(profile, config_path)?;
    if !creance_vm::config::proxy_pending(Path::new(profile)) {
        return Ok("没有待恢复的代理变更。");
    }
    let _guard = store_lock(profile, LockMode::Recover)?;
    transaction::recover(profile, config_path, &transaction::System).map_err(|_| {
        "无法确认代理恢复结果。请保留 proxy/pending-revision，核对原配置路径、两份文件和钥匙串，勿删除记录或重复应用。".to_owned()
    })
}

/// The single source of truth for the private endpoint used by cage: the
/// store must agree with config.json down to the revision.
pub fn applied(profile: &str, endpoint: &str, revision: &str) -> Result<Store, String> {
    let store = load(profile)?;
    store.check_applied(endpoint, revision)?;
    Ok(store)
}

/// Applies the named (or hashed) node as the selected exit end-to-end: store
/// selection, revision rotation, and the config.json fields that [`applied`]
/// later verifies.
pub fn select_with_revocation(
    profile: &str,
    config_path: &str,
    node: &str,
    before_rotate: impl FnOnce() -> Result<(), String>,
) -> Result<Store, String> {
    crate::service::validate_profile_config(profile, config_path)?;
    let _guard = store_lock(profile, LockMode::Write)?;
    let mut revision = transaction::Revision::open(profile, config_path)?;
    let store = &mut revision.store;
    let resolved = store
        .sources
        .iter()
        .flat_map(|s| s.nodes.iter())
        .find(|n| n.id == node || n.name == node)
        .map(|n| n.id.clone())
        .ok_or_else(|| format!("节点 {node} 不存在于任何来源"))?;
    store.selected = resolved;
    store.route()?;
    before_rotate()?;
    revision.commit(true, &transaction::System)
}

/// Removes one source, its nodes with it, and applies that the way a
/// selection is applied: the revision rotates into the config. A running
/// core still lists the removed nodes — [`crate::service::running`] compares the
/// selection, the port and the rules, never the node list — so the caller
/// is the one that stops and starts it. Refuses when the current route runs
/// through that source.
pub fn remove_with_revocation(
    profile: &str,
    config_path: &str,
    name: &str,
    before_rotate: impl FnOnce() -> Result<(), String>,
) -> Result<usize, String> {
    crate::service::validate_profile_config(profile, config_path)?;
    let _guard = store_lock(profile, LockMode::Write)?;
    let mut revision = transaction::Revision::open(profile, config_path)?;
    let store = &mut revision.store;
    let removed = store.remove_source(name)?;
    before_rotate()?;
    revision.commit(true, &transaction::System)?;
    Ok(removed)
}

/// Starts the managed core for the profile's applied node. An already
/// running, matching core is a no-op (no rotation, no gate disturbance) —
/// the revision rotates only when a real restart is about to happen, so a
/// stale record can never re-open a gate.
pub fn start_with_revocation(
    profile: &str,
    config_path: &str,
    before_rotate: impl FnOnce(u16) -> Result<(), String>,
) -> Result<(), String> {
    crate::service::validate_profile_config(profile, config_path)?;
    let _guard = store_lock(profile, LockMode::Write)?;
    let mut revision = transaction::Revision::open(profile, config_path)?;
    let store = &mut revision.store;
    let config = &revision.config;
    store.check_applied(&config.resolved_proxy_url()?, &config.proxy_revision)?;
    let core_running = crate::service::running(profile, store);
    // Fast path (Go proxyCommand): same physical binding and a running,
    // matching core means nothing to do.
    let config_yaml = creance_vm::paths::join(&dir(profile), "config.yaml");
    let bound = crate::runtime::bound_interface(&config_yaml).unwrap_or_default();
    let physical = crate::service::physical_interface().unwrap_or_default();
    if !physical.is_empty() && bound == physical && core_running {
        return Ok(());
    }
    let relocated = !core_running && relocate_port_if_in_use(store)?;
    before_rotate(store.port)?;
    let store = revision.commit(relocated, &transaction::System)?;
    crate::service::start(profile, config_path, &store)
}

#[cfg(test)]
mod tests {
    use super::*;
    use creance_vm::civil_from_days;
    use serde_json::json;

    fn node(id: &str, name: &str, dialer: &str) -> Node {
        let mut config = serde_json::Map::new();
        config.insert("server".to_owned(), json!("1.2.3.4"));
        if !dialer.is_empty() {
            config.insert("dialer-proxy".to_owned(), json!(dialer));
        }
        Node {
            id: id.to_owned(),
            name: name.to_owned(),
            node_type: "ss".to_owned(),
            config,
        }
    }

    fn store_with(nodes: Vec<Node>, selected: &str, chain: Vec<String>) -> Store {
        Store {
            version: 1,
            port: 17896,
            auth: token(),
            revision: "rev-1".to_owned(),
            selected: selected.to_owned(),
            chain,
            sources: vec![Source {
                id: "src".to_owned(),
                name: "Test Source".to_owned(),
                url: String::new(),
                interval_hours: 0,
                updated_at: String::new(),
                attempted_at: String::new(),
                error: String::new(),
                usage: String::new(),
                nodes,
                skipped: Vec::new(),
            }],
        }
    }

    #[test]
    fn restore_keeps_route_preferences_but_requires_local_application() {
        let root = std::env::temp_dir().join(format!("creance-restore-{}", token()));
        let src = root.join("from");
        let dst = root.join("to");
        let (src, dst) = (src.to_str().unwrap(), dst.to_str().unwrap());
        let mut original = store_with(
            vec![node("via", "Transit", ""), node("out", "Exit", "")],
            "out",
            vec!["via".into(), "out".into()],
        );
        original.port = 42001;
        original.sources[0].url = "https://example.invalid/sub".into();
        save(src, &original).unwrap();
        let path = Path::new(&dir(src)).join("sources.json");
        let bytes = std::fs::read(&path).unwrap();
        let decoded = decode_store(&bytes).unwrap();
        assert_eq!(json!(decoded), json!(load(src).unwrap()));
        let restored = decoded.for_restore().unwrap();
        save(dst, &restored).unwrap();
        let saved = load(dst).unwrap();
        assert_eq!(json!(saved.sources), json!(original.sources));
        assert_eq!(saved.selected, original.selected);
        assert_eq!(saved.chain, original.chain);
        assert_eq!(saved.route().unwrap(), ["via", "out"]);
        assert_eq!(saved.port, DEFAULT_PORT);
        assert_ne!(saved.auth, original.auth);
        assert_ne!(saved.auth, decoded.for_restore().unwrap().auth);
        assert!(saved.revision.is_empty());
        assert!(applied(dst, &saved.endpoint(), &original.revision).is_err());
        assert_eq!(std::fs::read(path).unwrap(), bytes);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn restore_accepts_no_selection_but_rejects_broken_routes() {
        let root = std::env::temp_dir().join(format!("creance-routes-{}", token()));
        let profile = root.to_str().unwrap();
        let mut s = store_with(vec![node("out", "Exit", "missing")], "", vec![]);
        let restore = |s: &Store| {
            save(profile, s).unwrap();
            load(profile).unwrap().for_restore()
        };
        assert!(restore(&s).is_ok());
        s.chain = vec!["out".into()];
        assert!(restore(&s).is_err(), "chain without selection");
        s.selected = "out".into();
        s.chain.insert(0, "missing".into());
        assert!(restore(&s).is_err(), "missing explicit hop");
        s.chain.clear();
        assert!(restore(&s).is_err(), "missing implicit hop");
        s.selected = "missing".into();
        assert!(restore(&s).is_err(), "unknown selection");
        let blank = store_with(vec![node("", "Empty ID", "")], "", vec![String::new()]);
        assert!(restore(&blank).is_err(), "blank IDs cannot supply an exit");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn restore_decoding_matches_disk_validation_without_defaulting() {
        assert!(decode_store(b"{}").unwrap_err().contains("Creance"));
        let root = std::env::temp_dir().join(format!("creance-decode-{}", token()));
        let profile = root.to_str().unwrap();
        let fresh = load(profile).unwrap();
        assert!(fresh.sources.is_empty());
        assert_eq!(fresh.port, DEFAULT_PORT);
        assert!(!root.exists());
        let file = Path::new(&dir(profile)).join("sources.json");
        for (field, value) in [
            ("version", json!(2)),
            ("port", json!(0)),
            ("auth", json!("short")),
        ] {
            let mut bad = json!(fresh);
            bad[field] = value;
            let bytes = serde_json::to_vec(&bad).unwrap();
            write_private(file.to_str().unwrap(), &bytes).unwrap();
            assert_eq!(
                decode_store(&bytes).unwrap_err(),
                load(profile).unwrap_err()
            );
        }
        assert!(decode_store(b"").is_err());
        std::fs::remove_dir_all(root).unwrap();
    }

    /// A source with nothing but an id, a name and its nodes.
    fn source(id: &str, name: &str, nodes: Vec<Node>) -> Source {
        Source {
            id: id.to_owned(),
            name: name.to_owned(),
            url: String::new(),
            interval_hours: 0,
            updated_at: String::new(),
            attempted_at: String::new(),
            error: String::new(),
            usage: String::new(),
            nodes,
            skipped: Vec::new(),
        }
    }

    #[test]
    fn route_walks_dialer_proxy_backwards() {
        // dialer-proxy points back toward the entry: exit dials through
        // transit, transit through entry. Walking from the exit and
        // reversing yields entry -> transit -> exit.
        let s = store_with(
            vec![
                node("exit", "exit", "transit"),
                node("transit", "transit", "entry"),
                node("entry", "entry", ""),
            ],
            "exit",
            Vec::new(),
        );
        assert_eq!(s.route().unwrap(), vec!["entry", "transit", "exit"]);
    }

    #[test]
    fn route_rejects_cycles_and_missing() {
        let s = store_with(
            vec![node("a", "a", "b"), node("b", "b", "a")],
            "a",
            Vec::new(),
        );
        assert!(s.route().is_err());
        let s2 = store_with(vec![node("a", "a", "ghost")], "a", Vec::new());
        assert!(s2.route().is_err());
        let s3 = store_with(Vec::new(), "a", Vec::new());
        assert!(s3.route().is_err());
    }

    #[test]
    fn route_explicit_chain_overrides() {
        let s = store_with(
            vec![
                node("exit", "exit", ""),
                node("mid", "mid", "exit"),
                node("alt", "alt", ""),
            ],
            "exit",
            vec!["alt".to_owned(), "mid".to_owned(), "exit".to_owned()],
        );
        assert_eq!(s.route().unwrap(), vec!["alt", "mid", "exit"]);
        // A chain whose last hop is not the selected exit is inconsistent.
        let mut broken = s.clone();
        broken.chain = vec!["alt".to_owned()];
        assert!(broken.route().is_err());
        // Duplicate hop.
        let mut dup = s.clone();
        dup.chain = vec!["alt".to_owned(), "alt".to_owned(), "exit".to_owned()];
        assert!(dup.route().is_err());
    }

    #[test]
    fn import_refresh_may_not_drop_the_current_route() {
        let mut s = Store {
            version: 1,
            port: 17896,
            auth: token(),
            ..Default::default()
        };
        let chain = "proxies:\n  - name: exit\n    type: ss\n    server: 1.2.3.4\n    port: 1\n    cipher: aes-128-gcm\n    password: x\n    dialer-proxy: transit\n  - name: transit\n    type: ss\n    server: 5.6.7.8\n    port: 1\n    cipher: aes-128-gcm\n    password: x\n";
        s.import_source("src", "", chain.as_bytes(), 0, "").unwrap();
        // Select the exit node (first in the chain, dials through transit).
        s.selected = s.sources[0].nodes[0].id.clone();
        let route = s.route().unwrap();
        assert_eq!(route.len(), 2, "{route:?}");
        let expected = s.sources[0].clone();

        // A refresh whose payload loses the transit hop must be refused and
        // must leave the old source untouched.
        let losing = "proxies:\n  - name: exit\n    type: ss\n    server: 1.2.3.4\n    port: 1\n    cipher: aes-128-gcm\n    password: x\n";
        let err = s
            .refresh_source(&expected, losing.as_bytes())
            .expect_err("route hop dropped");
        assert!(err.contains("中转节点"), "{err}");
        assert_eq!(s.route().unwrap(), route, "route intact");

        // A refresh keeping every route hop succeeds.
        s.refresh_source(&expected, chain.as_bytes())
            .expect("route preserved");
        assert_eq!(s.sources[0].nodes.len(), 2);
        assert_eq!(s.route().unwrap(), route);
    }

    #[test]
    fn endpoint_is_loopback_only() {
        let s = store_with(Vec::new(), "", Vec::new());
        let e = s.endpoint();
        assert!(e.starts_with("socks5://session:"));
        assert!(e.ends_with("@127.0.0.1:17896"));
        assert_eq!(s.auth.len(), 48);
    }

    #[test]
    fn occupied_loopback_port_is_relocated_not_claimed() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let occupied = listener.local_addr().unwrap().port();
        let mut s = Store {
            version: 1,
            port: occupied,
            auth: token(),
            ..Default::default()
        };
        assert!(relocate_port_if_in_use(&mut s).unwrap());
        assert_ne!(s.port, occupied);
        assert!(s.endpoint().ends_with(&format!("@127.0.0.1:{}", s.port)));
        assert!(loopback_port_available(s.port));
        drop(listener);
    }

    #[test]
    fn free_loopback_port_is_kept() {
        let port = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let mut s = Store {
            version: 1,
            port,
            auth: token(),
            ..Default::default()
        };
        assert!(!relocate_port_if_in_use(&mut s).unwrap());
        assert_eq!(s.port, port);
    }

    #[test]
    fn check_applied_uses_the_observed_store_even_when_disk_changes() {
        let root = std::env::temp_dir().join(format!("creance-observed-store-{}", token()));
        let profile = root.to_str().unwrap();
        let mut saved = store_with(vec![node("out", "Exit", "")], "out", vec![]);
        save(profile, &saved).unwrap();
        let observed = load(profile).unwrap();
        saved.revision = "rev-2".into();
        save(profile, &saved).unwrap();
        assert!(
            observed
                .check_applied(&observed.endpoint(), "rev-1")
                .is_ok()
        );
        assert!(
            observed
                .check_applied(&observed.endpoint(), "rev-2")
                .is_err()
        );
        assert!(applied(profile, &observed.endpoint(), "rev-1").is_err());
        assert!(applied(profile, &observed.endpoint(), "rev-2").is_ok());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn applied_demands_consistency() {
        let tmp = std::env::temp_dir().join(format!("cage-applied-{}", std::process::id()));
        std::fs::create_dir_all(&tmp).unwrap();
        let profile = tmp.to_string_lossy().into_owned();
        let mut s = store_with(vec![node("exit", "exit", "")], "exit", Vec::new());
        save(&profile, &s).unwrap();
        // No revision in config yet.
        assert!(applied(&profile, &s.endpoint(), "").is_err());
        s.revision = token();
        save(&profile, &s).unwrap();
        assert!(applied(&profile, &s.endpoint(), &s.revision).is_ok());
        // Endpoint mismatch closes the gate.
        assert!(applied(&profile, "socks5://session:wrong@127.0.0.1:1", &s.revision).is_err());
        std::fs::remove_dir_all(&tmp).unwrap();
    }

    #[test]
    fn civil_dates_are_sane() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(19_723), (2024, 1, 1));
        let now = iso8601_now();
        assert!(now.ends_with('Z') && now.len() == 20, "{now}");
    }

    fn sub_yaml(name: &str, server: &str) -> String {
        format!(
            "proxies:\n  - name: {name}\n    type: ss\n    server: {server}\n    port: 1\n    cipher: aes-128-gcm\n    password: x\n"
        )
    }

    /// The CLI/workbench import entry is load → import → save. Two concurrent
    /// importers (FINDING-014) must not overwrite each other's source: the
    /// entry sequence runs under [`with_store_lock`], so both sources survive.
    #[test]
    fn concurrent_importers_do_not_lose_sources() {
        let tmp = std::env::temp_dir().join(format!("cage-c1-{}", std::process::id()));
        std::fs::create_dir_all(&tmp).unwrap();
        let profile = tmp.to_string_lossy().into_owned();
        let yaml_a = sub_yaml("nodeA", "1.1.1.1");
        let yaml_b = sub_yaml("nodeB", "2.2.2.2");
        let run = |name: &str, yaml: &str, profile: &str| -> Result<(), String> {
            with_store_lock(profile, || {
                let mut s = load(profile)?;
                s.import_source(name, "", yaml.as_bytes(), 0, "")?;
                save(profile, &s)
            })
        };
        let p1 = profile.clone();
        let p2 = profile.clone();
        let h1 = std::thread::spawn(move || run("srcA", &yaml_a, &p1));
        let h2 = std::thread::spawn(move || run("srcB", &yaml_b, &p2));
        h1.join().unwrap().unwrap();
        h2.join().unwrap().unwrap();
        let s = load(&profile).unwrap();
        let names: Vec<&str> = s.sources.iter().map(|x| x.name.as_str()).collect();
        assert!(
            names.contains(&"srcA") && names.contains(&"srcB"),
            "both concurrent imports must survive: {names:?}"
        );
        std::fs::remove_dir_all(&tmp).unwrap();
    }

    #[test]
    fn interrupted_revision_blocks_reads_and_all_follow_up_writes() {
        let tmp = std::env::temp_dir().join(token());
        let profile = tmp.to_str().unwrap();
        let cfg = tmp.join("custom.json");
        let path = cfg.to_str().unwrap();
        let store = store_with(vec![node("a", "Active", "")], "a", vec![]);
        save(profile, &store).unwrap();
        let config = creance_vm::config::default_config();
        creance_vm::config::write_private_config(path, &config).unwrap();
        let old = std::fs::read(&cfg).unwrap();
        std::fs::create_dir(tmp.join("proxy/pending-revision")).unwrap();
        assert!(load(profile).is_err());
        assert!(creance_vm::config::load(path).is_err());
        assert!(creance_vm::config::write_private_config(path, &config).is_err());
        assert!(with_store_lock(profile, || Ok(())).is_err());
        assert!(save(profile, &store).is_err());
        assert!(select_with_revocation(profile, path, "a", || Ok(())).is_err());
        assert_eq!(std::fs::read(cfg).unwrap(), old);
        std::fs::remove_dir_all(tmp).unwrap();
    }

    #[test]
    fn pending_identity_prevents_proxy_writes_before_taking_the_lock() {
        let root = std::env::temp_dir().join(token());
        std::fs::create_dir_all(root.join(creance_vm::config::IDENTITY_JOURNAL)).unwrap();
        let profile = root.to_str().unwrap();
        assert!(with_store_lock(profile, || Ok(())).is_err());
        assert!(!root.join("proxy").exists());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn selection_and_removal_reject_a_different_profiles_config() {
        let tmp = std::env::temp_dir().join(token());
        let profile = tmp.to_str().unwrap();
        let config = creance_vm::paths::join(profile, "other/custom.json");
        let mut store = store_with(vec![node("a", "Active", "")], "a", vec![]);
        store
            .sources
            .push(source("spare", "Spare", vec![node("b", "Spare", "")]));
        save(profile, &store).unwrap();
        creance_vm::config::write_private_config(&config, &creance_vm::config::default_config())
            .unwrap();
        let before = std::fs::read(&config).unwrap();
        let original = std::fs::read(tmp.join("proxy/sources.json")).unwrap();
        assert!(select_with_revocation(profile, &config, "a", || Ok(())).is_err());
        assert!(remove_with_revocation(profile, &config, "Spare", || Ok(())).is_err());
        assert_eq!(std::fs::read(&config).unwrap(), before);
        assert_eq!(
            std::fs::read(tmp.join("proxy/sources.json")).unwrap(),
            original
        );
        std::fs::remove_dir_all(tmp).unwrap();
    }

    #[test]
    fn relocation_can_be_refused_before_either_file_changes() {
        let tmp = std::env::temp_dir().join(token());
        let profile = tmp.to_str().unwrap();
        let config = creance_vm::paths::join(profile, "custom.json");
        let occupied = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let mut store = store_with(vec![node("a", "Exit", "")], "a", vec![]);
        store.port = occupied.local_addr().unwrap().port();
        save(profile, &store).unwrap();
        let mut cfg = creance_vm::config::default_config();
        cfg.proxy_url = store.endpoint();
        cfg.proxy_revision = store.revision.clone();
        creance_vm::config::write_private_config(&config, &cfg).unwrap();
        let before = std::fs::read(&config).unwrap();
        let result = start_with_revocation(profile, &config, |port| {
            assert_ne!(port, store.port);
            Err("active daemon".to_owned())
        });
        assert_eq!(result.unwrap_err(), "active daemon");
        assert_eq!(
            std::fs::read(tmp.join("proxy/sources.json")).unwrap(),
            encode_store(&store).unwrap()
        );
        assert_eq!(std::fs::read(&config).unwrap(), before);
        std::fs::remove_dir_all(tmp).unwrap();
    }

    #[test]
    fn invalid_selection_cannot_relocate_or_rewrite_the_config_on_start() {
        let tmp = std::env::temp_dir().join(token());
        let profile = tmp.to_str().unwrap();
        let config = creance_vm::paths::join(profile, "custom.json");
        let occupied = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let mut store = store_with(vec![], "", vec![]);
        store.port = occupied.local_addr().unwrap().port();
        save(profile, &store).unwrap();
        creance_vm::config::write_private_config(&config, &creance_vm::config::default_config())
            .unwrap();
        let before = std::fs::read(&config).unwrap();
        assert!(start_with_revocation(profile, &config, |_| panic!("invalid selection")).is_err());
        assert_eq!(load(profile).unwrap().port, store.port);
        assert_eq!(std::fs::read(&config).unwrap(), before);
        std::fs::remove_dir_all(tmp).unwrap();
    }

    #[test]
    fn selection_rejects_chain_conflict_before_changing_either_file() {
        let tmp = std::env::temp_dir().join(format!("creance-select-{}", token()));
        let profile = tmp.to_str().unwrap();
        let config = creance_vm::paths::join(profile, "config.json");
        let path = tmp.join("proxy/sources.json");
        let original = store_with(
            vec![
                node("via", "Transit", ""),
                node("out", "Exit", ""),
                node("other", "Other", ""),
            ],
            "out",
            vec!["via".into(), "out".into()],
        );
        save(profile, &original).unwrap();
        creance_vm::config::write_private_config(&config, &creance_vm::config::default_config())
            .unwrap();
        let before_store = std::fs::read(&path).unwrap();
        let before_config = std::fs::read(&config).unwrap();
        let Err(err) = select_with_revocation(profile, &config, "Other", || Ok(())) else {
            panic!("accepted an exit that conflicts with the saved chain");
        };
        assert!(err.contains("代理链"), "{err}");
        assert_eq!(std::fs::read(&path).unwrap(), before_store);
        assert_eq!(std::fs::read(&config).unwrap(), before_config);
        select_with_revocation(profile, &config, "Exit", || Ok(())).unwrap();
        let applied_config = creance_vm::config::load(&config).unwrap();
        let current = applied(
            profile,
            &applied_config.proxy_url,
            &applied_config.proxy_revision,
        )
        .unwrap();
        assert_eq!(current.route().unwrap(), original.chain);
        std::fs::remove_dir_all(tmp).unwrap();
    }

    /// select_with_revocation (FINDING-014, part 2): a config that cannot be loaded
    /// must leave the store untouched — no selected/revision written that
    /// applied() would then refuse.
    #[test]
    fn select_with_revocation_leaves_store_untouched_when_config_is_unreadable() {
        let tmp = std::env::temp_dir().join(format!("cage-c1b-{}", std::process::id()));
        std::fs::create_dir_all(&tmp).unwrap();
        let profile = tmp.to_string_lossy().into_owned();
        let mut s = store_with(vec![node("exit", "exit", "")], "exit", Vec::new());
        s.revision = "old-rev".to_owned();
        save(&profile, &s).unwrap();
        let config_path = creance_vm::paths::join(&profile, "missing.json");
        assert!(
            select_with_revocation(&profile, &config_path, "exit", || Ok(())).is_err(),
            "unreadable config must fail the select"
        );
        let after = load(&profile).unwrap();
        assert_eq!(after.selected, "exit", "selection unchanged");
        assert_eq!(after.revision, "old-rev", "revision unchanged");
        std::fs::remove_dir_all(&tmp).unwrap();
    }

    /// A removed source takes its own nodes and nothing else. The sources
    /// the current route walks through stay — the exit's and a transit hop's
    /// — and a name nothing has is refused.
    #[test]
    fn remove_source_takes_its_nodes_and_spares_the_route() {
        let mut s = store_with(vec![node("exit", "exit", "transit")], "exit", Vec::new());
        s.sources.push(source(
            "route",
            "Route",
            vec![node("transit", "transit", "")],
        ));
        s.sources.push(source(
            "spare",
            "Spare",
            vec![node("a", "a", ""), node("b", "b", "")],
        ));
        assert_eq!(s.remove_source("Spare").unwrap(), 2, "two nodes left");
        assert_eq!(s.sources.len(), 2);
        assert!(
            s.remove_source("Route").is_err(),
            "a transit hop's source stays"
        );
        assert!(
            s.remove_source("Test Source").is_err(),
            "the exit's source stays"
        );
        assert!(
            s.remove_source("No Such").is_err(),
            "an unknown name is refused"
        );
        assert!(s.remove_source("").is_err(), "no name is refused");
        assert!(
            s.remove_source(&"x".repeat(101)).is_err(),
            "a name over the bound is refused without being echoed"
        );
        assert_eq!(s.sources.len(), 2, "a refusal removes nothing");
        assert!(s.route().is_ok(), "the route still walks");
        s.selected = String::new();
        assert_eq!(
            s.remove_source("Test Source").unwrap(),
            1,
            "no route, nothing to spare"
        );
    }

    /// remove_with_revocation is a selection's equal: the revision turns up
    /// in the config, and a config that cannot be read leaves the source in
    /// place with the revision it had.
    #[test]
    fn remove_with_revocation_rotates_the_revision_or_leaves_everything() {
        let tmp = std::env::temp_dir().join(format!("cage-rm-{}", std::process::id()));
        std::fs::create_dir_all(&tmp).unwrap();
        let profile = tmp.to_string_lossy().into_owned();
        let mut s = store_with(vec![node("exit", "exit", "")], "exit", Vec::new());
        s.sources
            .push(source("spare", "Spare", vec![node("a", "a", "")]));
        save(&profile, &s).unwrap();
        let missing = creance_vm::paths::join(&profile, "missing.json");
        assert!(
            remove_with_revocation(&profile, &missing, "Spare", || Ok(())).is_err(),
            "an unreadable config must fail the removal"
        );
        let after = load(&profile).unwrap();
        assert_eq!(after.sources.len(), 2, "the source is still there");
        assert_eq!(after.revision, "rev-1", "revision unchanged");
        let config_path = creance_vm::paths::join(&profile, "config.json");
        std::fs::write(
            &config_path,
            serde_json::to_vec(&creance_vm::config::default_config()).unwrap(),
        )
        .unwrap();
        assert!(
            remove_with_revocation(&profile, &config_path, "Test Source", || Ok(())).is_err(),
            "the exit's source stays, config or no config"
        );
        assert_eq!(
            remove_with_revocation(&profile, &config_path, "Spare", || Ok(())).unwrap(),
            1
        );
        let after = load(&profile).unwrap();
        assert_eq!(after.sources.len(), 1);
        assert_eq!(after.selected, "exit", "the selection is not touched");
        assert_ne!(after.revision, "rev-1", "the revision rotated");
        let config = creance_vm::config::load(&config_path).unwrap();
        assert_eq!(
            config.proxy_revision, after.revision,
            "the config says so too"
        );
        std::fs::remove_dir_all(&tmp).unwrap();
    }
}
