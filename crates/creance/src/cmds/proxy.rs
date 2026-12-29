use super::*;
use crate::api::RefreshStatus;
use crate::lifecycle::{Category, Stage};
use creance_gate::gate;

pub fn cmd_proxy_start() -> i32 {
    crate::lifecycle::run_cli(Operation::ProxyStart)
}

pub fn cmd_proxy_stop() -> i32 {
    crate::lifecycle::run_cli(Operation::ProxyStop)
}

pub(crate) fn start_core(target: &Target) -> Result<(), Failure> {
    let start = || {
        let profile = &target.profile;
        let path = &target.config_path;
        let dir = crate::serve::gate_instance_dir(profile);
        gate::active_daemon(profile, path, &dir)?;
        creance_proxy::start_with_revocation(profile, path, |port| {
            if let Some(daemon) = gate::active_daemon(profile, path, &dir)?
                && daemon.proxy_port() != port
            {
                return Err("代理端口需要改派，请先停止原环境，再启动代理。".to_owned());
            }
            gate::revoke_config(profile, path)
        })?;
        // The start can rotate the revision. Synchronize the final pair only
        // after releasing the store lock, including on the no-op retry path.
        if let Some(daemon) = gate::active_daemon(profile, path, &dir)? {
            daemon.sync_proxy_revision()?;
        }
        Ok(())
    };
    start().map_err(|e: String| {
        let category = if config::proxy_pending(Path::new(&target.profile)) {
            Category::Recovery
        } else {
            Category::Backend
        };
        Failure::new(Stage::ProxyStart, category, e)
    })
}

// Called under the store lock. An unrelated live daemon is never revoked
// as a side effect of editing a neighbouring configuration.
fn revoke(target: &Target) -> Result<(), String> {
    gate::revoke_config(&target.profile, &target.config_path)
}

pub fn cmd_proxy_recover() -> i32 {
    cmd_simple(|| {
        let env = Environment::current();
        if !config::proxy_pending(Path::new(env.profile())) {
            println!("没有待恢复的代理变更。");
            return Ok(());
        }
        let target = env.lock("proxy-recover").map_err(|e| e.to_string())?;
        println!(
            "{}",
            creance_proxy::recover_revision(&target.profile, &target.config_path)?
        );
        Ok(())
    })
}

pub fn cmd_proxy_status() -> i32 {
    let path = config::config_path();
    let cfg = match config::load(&path) {
        Ok(c) => c,
        Err(e) => return fail(e),
    };
    let profile = profile();
    let store = match creance_proxy::load(&profile) {
        Ok(s) => s,
        Err(e) => return fail(e),
    };
    println!("managed port: {}", store.port);
    println!("sources: {} ({} nodes)", store.sources.len(), store.count());
    match cfg
        .resolved_proxy_url()
        .and_then(|u| creance_proxy::applied(&profile, &u, &cfg.proxy_revision))
    {
        Ok(applied) => {
            let name = applied
                .find(&applied.selected)
                .map(|n| n.name.clone())
                .unwrap_or_default();
            println!("applied: {} ({name})", applied.selected);
            match applied.route() {
                Ok(route) => println!("route: {}", route.join(" -> ")),
                Err(e) => println!("route: unavailable ({e})"),
            }
            println!(
                "core running: {}",
                creance_proxy::service::running(&profile, &applied)
            );
            0
        }
        Err(e) => {
            println!("applied: none ({e})");
            2
        }
    }
}

pub fn cmd_proxy_import(
    name: String,
    file: Option<String>,
    url: Option<String>,
    interval: u32,
    select: Option<String>,
    host_download: bool,
) -> i32 {
    if interval > 168 {
        return fail("更新间隔应为 0–168 小时，0 表示手动更新".to_owned());
    }
    let env = Environment::current();
    let data = match (&file, &url) {
        (Some(file), _) => {
            use std::io::Read;
            let mut data = Vec::new();
            if let Err(e) = std::fs::File::open(file).and_then(|f| {
                f.take(creance_proxy::MAX_IMPORT as u64 + 1)
                    .read_to_end(&mut data)
            }) {
                return fail(format!("cannot read {file}: {e}"));
            }
            data
        }
        (None, Some(url)) => {
            let cfg = match config::load(env.config_path()) {
                Ok(c) => c,
                Err(e) => return fail(e),
            };
            let fetched = if host_download {
                creance_proxy::fetch::fetch_subscription_host(url)
            } else {
                creance_proxy::fetch::fetch_subscription(&cfg, url)
            };
            match fetched {
                Ok(d) => {
                    println!("fetched {} bytes", d.len());
                    d
                }
                Err(e) => return fail(e),
            }
        }
        (None, None) => return fail("pass --file or --url".to_owned()),
    };
    // Import and optional selection are separate saves. Admit a requested
    // selection before touching the source list and retain the same permit.
    let selection = match select {
        Some(node) => {
            let target = match env.writer("proxy-select") {
                Ok(target) => target,
                Err(e) => return fail(e.to_string()),
            };
            let dir = crate::serve::gate_instance_dir(&target.profile);
            if let Err(e) = gate::active_daemon(&target.profile, &target.config_path, &dir) {
                return fail(e);
            }
            Some((target, node))
        }
        None => None,
    };
    let profile = env.profile().to_owned();
    let imported = creance_proxy::with_store_lock(&profile, || {
        let mut store = creance_proxy::load(&profile)?;
        let count =
            store.import_source(&name, url.as_deref().unwrap_or(""), &data, interval, "cli")?;
        creance_proxy::save(&profile, &store)?;
        Ok(count)
    });
    let count = match imported {
        Ok(c) => c,
        Err(e) => return fail(e),
    };
    println!("imported {count} nodes from {name}");
    if let Some((target, node)) = selection {
        return cmd_simple(|| apply_cli_selection(&target, &node));
    }
    0
}

/// What one refresh of every source that carries a URL came to.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RefreshOutcome {
    pub refreshed: usize,
    /// The sources that were not refreshed, each with why.
    pub failed: Vec<(String, String)>,
}

impl RefreshOutcome {
    pub(crate) fn status(&self) -> RefreshStatus {
        match (self.refreshed, self.failed.is_empty()) {
            (0, true) => RefreshStatus::NoSources,
            (0, false) => RefreshStatus::Failed,
            (_, true) => RefreshStatus::Completed,
            (_, false) => RefreshStatus::Partial,
        }
    }
}

/// Fetches subscriptions outside the store lock. Updates that conflict with
/// a newer edit or would drop the current route are reported under `failed`.
pub fn refresh_sources(profile: &str, config_path: &str) -> Result<RefreshOutcome, String> {
    let cfg = config::load(config_path)?;
    refresh_with(profile, |url| {
        creance_proxy::fetch::fetch_subscription(&cfg, url)
    })
}

fn refresh_with(
    profile: &str,
    mut fetch: impl FnMut(&str) -> Result<Vec<u8>, String>,
) -> Result<RefreshOutcome, String> {
    let store = creance_proxy::load(profile)?;
    let mut outcome = RefreshOutcome::default();
    for source in &store.sources {
        if source.url.is_empty() {
            continue;
        }
        let refreshed = fetch(&source.url).and_then(|data| {
            creance_proxy::with_store_lock(profile, || {
                let mut store = creance_proxy::load(profile)?;
                store.refresh_source(source, &data)?;
                creance_proxy::save(profile, &store)
            })
        });
        match refreshed {
            Ok(()) => outcome.refreshed += 1,
            Err(e) => outcome.failed.push((source.name.clone(), e)),
        }
    }
    config::require_proxy_settled(Path::new(profile))?;
    Ok(outcome)
}

pub fn cmd_proxy_refresh() -> i32 {
    let outcome = match refresh_sources(&profile(), &config::config_path()) {
        Ok(o) => o,
        Err(e) => return fail(e),
    };
    for (name, error) in &outcome.failed {
        eprintln!("{name}: {error}");
    }
    println!("refreshed {} source(s)", outcome.refreshed);
    match outcome.status() {
        RefreshStatus::Completed => 0,
        RefreshStatus::Partial => {
            eprintln!("部分订阅刷新失败，请先检查上方列出的来源。");
            0
        }
        RefreshStatus::Failed => {
            eprintln!("全部订阅刷新失败，请先检查上方的失败原因。");
            2
        }
        RefreshStatus::NoSources => {
            eprintln!("没有可刷新的订阅。");
            2
        }
    }
}

/// Removes a source and its nodes. The same order as a selection
/// (`cmd_proxy_select`): the open gate is revoked first and fatally — the
/// core is about to lose nodes — then the store and the config change
/// together, and the next `proxy-start` restarts the core without them.
/// What removing a source came to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Removed {
    /// How many nodes left with the source.
    pub nodes: usize,
    /// A core was running: it was restarted without the removed nodes.
    pub core_restarted: bool,
}

/// Removes a source and its nodes, applied the way a selection is
/// (`cmd_proxy_select`) and then some. A source the current route runs
/// through is refused before anything happens; then the open gate is revoked
/// first and fatally — the core is about to lose nodes — and store and config
/// change together. A running core still lists the removed nodes (`running`
/// compares the selection, the port and the rules, never the node list), so
/// it is stopped and started again; a stopped one is left stopped.
pub fn remove_source(profile: &str, config_path: &str, name: &str) -> Result<Removed, String> {
    let name = name.trim();
    let target = Environment::bound(profile, config_path)
        .and_then(|env| env.writer("proxy-remove"))
        .map_err(|e| e.summary())?;
    let was_running = creance_proxy::service::running(profile, &creance_proxy::load(profile)?);
    let nodes =
        creance_proxy::remove_with_revocation(profile, config_path, name, || revoke(&target))?;
    if was_running {
        creance_proxy::service::stop(profile)?;
        start_core(&target).map_err(|e| e.summary())?;
    }
    Ok(Removed {
        nodes,
        core_restarted: was_running,
    })
}

pub fn cmd_proxy_remove(name: String) -> i32 {
    cmd_simple(|| {
        let profile = profile();
        let name = name.trim();
        let removed = remove_source(&profile, &config::config_path(), name)?;
        println!("removed {name} ({} node(s))", removed.nodes);
        if removed.core_restarted {
            println!("the running core was restarted without them");
        }
        Ok(())
    })
}

/// The managed-core port of this profile (store); the default when no
/// store exists yet.
pub fn proxy_store_port(profile: &str) -> u16 {
    creance_proxy::load(profile)
        .map(|s| s.port)
        .unwrap_or(creance_proxy::DEFAULT_PORT)
}

pub(crate) fn select_proxy(target: &Target, node: &str) -> Result<(), String> {
    if node.trim().is_empty() {
        return Err("node required".into());
    }
    creance_proxy::select_with_revocation(&target.profile, &target.config_path, node, || {
        revoke(target)
    })?;
    Ok(())
}

pub fn cmd_proxy_select(node: String) -> i32 {
    cmd_simple(|| {
        let target = Environment::current()
            .writer("proxy-select")
            .map_err(|e| e.to_string())?;
        apply_cli_selection(&target, &node)
    })
}

fn apply_cli_selection(target: &Target, node: &str) -> Result<(), String> {
    select_proxy(target, node)?;
    println!("applied {node}; run `creance proxy-start` to launch the core");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use creance_proxy::{Store, load, save, with_store_lock};

    const URL: &str = "https://example.invalid/subscription";
    const PAYLOAD: &[u8] =
        b"proxies:\n  - {name: fresh, type: socks5, server: 192.0.2.1, port: 1080}\n";

    // Interleave a second writer deterministically, without waiting on a remote server.
    fn refresh_during(change: impl Fn(&mut Store)) -> (RefreshOutcome, Store) {
        let root = std::env::temp_dir().join(format!("creance-refresh-{}", creance_vm::token()));
        let profile = root.to_str().unwrap();
        let mut initial = load(profile).unwrap();
        initial.declare_source("active", URL).unwrap();
        save(profile, &initial).unwrap();
        let outcome = refresh_with(profile, |url| {
            assert_eq!(url, URL);
            with_store_lock(profile, || {
                let mut current = load(profile)?;
                change(&mut current);
                save(profile, &current)
            })?;
            Ok(PAYLOAD.to_vec())
        })
        .unwrap();
        let current = load(profile).unwrap();
        std::fs::remove_dir_all(root).unwrap();
        (outcome, current)
    }

    #[test]
    fn refresh_distinguishes_partial_and_complete_without_replacing_failed_nodes() {
        let root = std::env::temp_dir().join(format!("creance-refresh-{}", creance_vm::token()));
        let profile = root.to_str().unwrap();
        let mut store = load(profile).unwrap();
        let prior =
            b"proxies:\n  - {name: previous, type: socks5, server: 192.0.2.2, port: 1080}\n";
        let other = "https://example.invalid/other";
        for (name, url) in [("active", URL), ("spare", other)] {
            store.import_source(name, url, prior, 0, "cli").unwrap();
        }
        save(profile, &store).unwrap();
        let mixed = refresh_with(profile, |url| {
            if url == other {
                return Err("offline".into());
            }
            assert_eq!(url, URL);
            Ok(PAYLOAD.to_vec())
        })
        .unwrap();
        let after_mixed = load(profile).unwrap();
        let all = refresh_with(profile, |_| Ok(PAYLOAD.to_vec())).unwrap();
        let after_all = load(profile).unwrap();
        std::fs::remove_dir_all(root).unwrap();

        assert_eq!(serde_json::to_value(mixed.status()).unwrap(), "partial");
        assert_eq!(mixed.refreshed, 1);
        assert_eq!(mixed.failed, vec![("spare".into(), "offline".into())]);
        assert_eq!(after_mixed.sources[0].nodes[0].name, "fresh");
        assert_eq!(after_mixed.sources[1].nodes[0].name, "previous");
        assert_eq!(serde_json::to_value(all.status()).unwrap(), "completed");
        assert_eq!(all.refreshed, 2);
        assert!(all.failed.is_empty());
        assert_eq!(after_all.sources[1].nodes[0].name, "fresh");
    }

    #[test]
    fn refresh_does_not_recreate_a_deleted_source() {
        let (outcome, store) = refresh_during(|store| {
            store.remove_source("active").unwrap();
        });
        assert!(store.sources.is_empty());
        assert_eq!(outcome.refreshed, 0);
        assert_eq!(outcome.failed.len(), 1);
        assert_eq!(outcome.failed[0].0, "active");
        assert!(!outcome.failed[0].1.contains(URL));
    }

    #[test]
    fn refresh_keeps_a_changed_subscription() {
        let next = "https://example.invalid/replacement";
        let (outcome, store) = refresh_during(|store| {
            store.declare_source("active", next).unwrap();
        });
        assert_eq!(store.sources[0].url, next);
        assert!(store.sources[0].nodes.is_empty());
        assert_eq!(outcome.refreshed, 0);
        assert_eq!(outcome.failed.len(), 1);
        assert!(!outcome.failed[0].1.contains(next));
    }

    #[test]
    fn refresh_keeps_newer_nodes_even_with_the_same_url_and_timestamp() {
        let (outcome, store) = refresh_during(|store| {
            let source = &mut store.sources[0];
            source.nodes = creance_proxy::import::parse_nodes(PAYLOAD, &source.id)
                .unwrap()
                .0;
            source.nodes[0].name = "newer".into();
        });
        assert_eq!(store.sources[0].nodes[0].name, "newer");
        assert_eq!(outcome.refreshed, 0);
        assert_eq!(outcome.failed.len(), 1);
    }

    #[test]
    fn refresh_accepts_an_unchanged_source_alongside_unrelated_edits() {
        let (outcome, store) = refresh_during(|store| {
            store
                .declare_source("other", "https://example.invalid/other")
                .unwrap();
        });
        assert_eq!(outcome.refreshed, 1);
        assert!(outcome.failed.is_empty());
        assert_eq!(store.sources[0].nodes[0].name, "fresh");
        assert_eq!(store.sources[1].name, "other");
    }
}
