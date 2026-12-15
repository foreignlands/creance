use super::*;
use creance_gate::gate;

pub fn cmd_proxy_start() -> i32 {
    cmd_simple(|| {
        // F-036: tell the running gates FIRST — a changed exit closes the
        // gate while the OLD core is still serving, so there is never a
        // moment of "open gate + already-swapped exit". Restarting first
        // left exactly that window (and the sync error was swallowed).
        if let Ok(client) = gate::GateClient::open(&gate_instance_dir()) {
            let _ = client.sync_proxy_revision();
        }
        creance_proxy::start_managed(&profile(), &config::config_path())
    })
}

pub fn cmd_proxy_status() -> i32 {
    cmd_proxy_status_impl(false)
}

pub fn cmd_proxy_readiness() -> i32 {
    cmd_proxy_status_impl(true)
}

fn cmd_proxy_status_impl(readiness_only: bool) -> i32 {
    let path = config::config_path();
    let cfg = match config::load(&path) {
        Ok(c) => c,
        Err(_) if readiness_only => return readiness_result("profile_unavailable", 2),
        Err(e) => return fail(e),
    };
    let profile = profile();
    let store = match creance_proxy::load(&profile) {
        Ok(s) => s,
        Err(_) if readiness_only => return readiness_result("store_unavailable", 2),
        Err(e) => return fail(e),
    };
    if !readiness_only {
        println!("endpoint: {}", store.endpoint());
        println!("sources: {} ({} nodes)", store.sources.len(), store.count());
    }
    match cfg
        .resolved_proxy_url()
        .and_then(|u| creance_proxy::applied(&profile, &u, &cfg.proxy_revision))
    {
        Ok(applied) => {
            if readiness_only {
                return match creance_proxy::service::check_running(&profile, &applied) {
                    Ok(()) => readiness_result("ready", 0),
                    Err(reason) => readiness_result(readiness_reason(&reason), 3),
                };
            }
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
        Err(_) if readiness_only => readiness_result("no_matching_applied_node", 2),
        Err(e) => {
            println!("applied: none ({e})");
            2
        }
    }
}

fn readiness_result(value: &str, code: i32) -> i32 {
    println!("core readiness: {value}");
    code
}

/// Keep only bounded reason codes. Never print dynamic probe errors.
fn readiness_reason(reason: &str) -> &'static str {
    match reason {
        "readiness: no bound interface" => "missing_binding",
        "readiness: port" => "port_mismatch",
        "readiness: interface" => "interface_mismatch",
        "readiness: mode" => "mode_mismatch",
        "readiness: unified-delay" => "delay_mode_mismatch",
        "readiness: selection" => "selection_mismatch",
        "readiness: rules" => "rules_mismatch",
        _ => "probe_unavailable",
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
    let data = match (&file, &url) {
        (Some(file), _) => match std::fs::read(file) {
            Ok(d) => d,
            Err(e) => return fail(format!("cannot read {file}: {e}")),
        },
        (None, Some(url)) => {
            let cfg = match config::load(&config::config_path()) {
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
    let profile = profile();
    let imported = creance_proxy::with_store_lock(&profile, || {
        let mut store = creance_proxy::load(&profile)?;
        store.import(
            &name,
            url.as_deref().unwrap_or(""),
            &data,
            "",
            interval,
            "cli",
        )?;
        let count = store.count();
        creance_proxy::save(&profile, &store)?;
        Ok(count)
    });
    let count = match imported {
        Ok(c) => c,
        Err(e) => return fail(e),
    };
    println!("imported {count} nodes from {name}");
    if let Some(node) = select {
        return cmd_proxy_select(node);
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

/// Fetches every source that carries a URL again and imports it under the
/// store lock. A source whose update would drop the current route keeps its
/// old nodes and is reported under `failed` (see `Store::import`).
pub fn refresh_sources(profile: &str, config_path: &str) -> Result<RefreshOutcome, String> {
    let cfg = config::load(config_path)?;
    let store = creance_proxy::load(profile)?;
    let mut outcome = RefreshOutcome::default();
    for source in &store.sources {
        if source.url.is_empty() {
            continue;
        }
        let refreshed =
            creance_proxy::fetch::fetch_subscription(&cfg, &source.url).and_then(|data| {
                creance_proxy::with_store_lock(profile, || {
                    let mut store = creance_proxy::load(profile)?;
                    store.import(
                        &source.name,
                        &source.url,
                        &data,
                        &source.id,
                        source.interval_hours,
                        "refresh",
                    )?;
                    creance_proxy::save(profile, &store)
                })
            });
        match refreshed {
            Ok(()) => outcome.refreshed += 1,
            Err(e) => outcome.failed.push((source.name.clone(), e)),
        }
    }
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
    if outcome.refreshed > 0 { 0 } else { 2 }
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
    creance_proxy::load(profile)?.remove_source(name)?;
    gate::close_gates(profile)?;
    let was_running = creance_proxy::service::running(profile, &creance_proxy::load(profile)?);
    let nodes = creance_proxy::remove_source_and_apply(profile, config_path, name)?;
    if was_running {
        creance_proxy::service::stop(profile)?;
        creance_proxy::start_managed(profile, config_path)?;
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

pub fn cmd_proxy_select(node: String) -> i32 {
    cmd_simple(|| {
        let profile = profile();
        // F-043/F-047: revoking the OLD gate's evidence comes FIRST and
        // its failure is fatal to the switch (Go's applyProxy is
        // transactional: close fails → nothing lands). Selecting first
        // and swallowing the close error left an open gate behind a
        // config already declaring a different exit, reported as success.
        gate::close_gates(&profile)?;
        creance_proxy::select_and_apply(&profile, &config::config_path(), &node)?;
        println!("applied {node}; run `creance proxy-start` to launch the core");
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::readiness_reason;

    #[test]
    fn readiness_codes_never_echo_dynamic_probe_details() {
        for (input, expected) in [
            ("readiness: no bound interface", "missing_binding"),
            ("readiness: port", "port_mismatch"),
            ("readiness: interface", "interface_mismatch"),
            ("readiness: mode", "mode_mismatch"),
            ("readiness: unified-delay", "delay_mode_mismatch"),
            ("readiness: selection", "selection_mismatch"),
            ("readiness: rules", "rules_mismatch"),
            (
                "unrecognized diagnostic with private text",
                "probe_unavailable",
            ),
            ("readiness: port and extra data", "probe_unavailable"),
        ] {
            assert_eq!(readiness_reason(input), expected);
        }
    }
}
