use super::client::*;
use super::daemon::*;
use super::probe::*;
use super::*;
use sha2::Digest;
use std::fs;

fn prepare_profile() -> (String, String) {
    let profile = std::env::temp_dir()
        .join(format!("gate-{}", creance_proxy::token()[..12].to_owned()))
        .to_string_lossy()
        .into_owned();
    let config_path = creance_vm::paths::join(&profile, "config.json");
    fs::create_dir_all(&profile).unwrap();
    fs::create_dir_all(creance_vm::paths::join(&profile, "proxy")).unwrap();
    let mut store = creance_proxy::load(&profile).unwrap();
    store.sources.push(creance_proxy::Source {
        id: "src".to_owned(),
        name: "s".to_owned(),
        url: String::new(),
        interval_hours: 0,
        updated_at: String::new(),
        attempted_at: String::new(),
        error: String::new(),
        usage: String::new(),
        nodes: vec![creance_proxy::Node {
            id: "node-1".to_owned(),
            name: "exit".to_owned(),
            node_type: "ss".to_owned(),
            config: {
                let mut m = serde_json::Map::new();
                m.insert("server".to_owned(), serde_json::json!("192.0.2.1"));
                m.insert("port".to_owned(), serde_json::json!(8388));
                m.insert("cipher".to_owned(), serde_json::json!("aes-128-gcm"));
                m.insert("password".to_owned(), serde_json::json!("x"));
                m
            },
        }],
        skipped: Vec::new(),
    });
    store.selected = "node-1".to_owned();
    store.revision = creance_proxy::token();
    creance_proxy::save(&profile, &store).unwrap();
    let mut config = config::default_config();
    config.proxy_url = store.endpoint();
    config.proxy_revision = store.revision.clone();
    config::write_private_config(&config_path, &config).unwrap();
    (profile, config_path)
}

#[test]
fn gate_lifecycle_over_the_private_socket() {
    let (profile, config_path) = prepare_profile();
    let instance_dir = creance_vm::paths::join(&profile, "lima/test-vm");
    fs::create_dir_all(&instance_dir).unwrap();
    let handle = Gate::start(
        &instance_dir,
        &config_path,
        &profile,
        "gate-test-inst",
        17896,
    )
    .unwrap();
    let record = handle.record.clone();
    let client = active_daemon(&profile, &config_path, &instance_dir)
        .unwrap()
        .unwrap();

    // Starts closed with the safety contract attached.
    let status = client.status().unwrap();
    assert_eq!(status.state, GateState::Closed);
    assert_eq!(status.policy, POLICY);
    assert_eq!(status.run_id, record.run_id);
    assert_eq!(status.wire.state, WireState::Off);

    // Checking opens the check window and issues its id. Wire health is
    // computed synchronously by the daemon: no marker yet means syncing,
    // never a hopeful ready.
    let status = client.begin_check().unwrap();
    assert_eq!(status.state, GateState::Checking);
    assert_eq!(status.wire.state, WireState::Syncing);
    let check_id = status.check_id.clone();

    // A synced fallback marker plus an owned live ssh pid used to be the
    // whole ready shape. F-144: those are exactly the facts that stay true
    // after an environment restart while the guest's own route is gone, so
    // they now only bring the wire up to "waiting for the guest". The guest
    // is probed while Open (see the F-144 tests below); a Checking window
    // therefore tops out at syncing, and killing the transport still
    // degrades without moving the marker.
    fs::write(
        creance_vm::paths::join(&instance_dir, ".wire-synced"),
        "PORT=17896\nMIGRATE-v1",
    )
    .unwrap();
    let mut owned = std::process::Command::new("tail")
        .args(["-f", "/dev/null"])
        .spawn()
        .unwrap();
    let tunnel_pid = creance_vm::pidfile::proxy_pid_file(&profile, "tunnel.pid");
    creance_vm::pidfile::write(&tunnel_pid, owned.id() as i32).unwrap();
    assert_eq!(client.status().unwrap().wire.state, WireState::Syncing);
    owned.kill().unwrap();
    owned.wait().unwrap();
    assert_eq!(client.status().unwrap().wire.state, WireState::Degraded);
    let _ = fs::remove_file(&tunnel_pid);
    assert!(!check_id.is_empty());

    // A grant bound to this window but missing required checks: refused
    // WITHOUT closing (the report can be completed and resubmitted).
    let bad = serde_json::json!({
        "action": "grant",
        "report_id": check_id,
        "report": {"report_id": check_id, "checks": {}},
    });
    let raw = call_raw(&record, &bad.to_string()).unwrap();
    assert!(raw.0.starts_with("409"), "{raw:?}");
    assert_eq!(client.status().unwrap().state, GateState::Checking);

    // With every required check passed, the window id carried, and the
    // F-036 run/time binding present, open.
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let mut checks = std::collections::BTreeMap::new();
    for c in SafetyReport::REQUIRED {
        checks.insert((*c).to_owned(), "passed".to_owned());
    }
    let good = serde_json::json!({
        "action": "grant",
        "report_id": check_id,
        "report": {"report_id": check_id, "run_id": record.run_id, "created_at": now, "checks": checks},
    });
    let raw = call_raw(&record, &good.to_string()).unwrap();
    assert!(raw.0.starts_with("200"), "{raw:?}");
    assert!(serde_json::to_string(&raw.1).unwrap().contains("open"));

    // F-036 regressions: binding failures refuse without opening.
    client.begin_check().unwrap();
    let check_id2 = client.status().unwrap().check_id;
    let wrong_run = serde_json::json!({
        "action": "grant",
        "report_id": check_id2,
        "report": {"report_id": check_id2, "run_id": "some-other-gate", "created_at": now, "checks": checks},
    });
    let raw = call_raw(&record, &wrong_run.to_string()).unwrap();
    assert!(
        raw.0.starts_with("409"),
        "a report for another run must not open: {raw:?}"
    );
    let stale_report = serde_json::json!({
        "action": "grant",
        "report_id": check_id2,
        "report": {"report_id": check_id2, "run_id": record.run_id, "created_at": now - 3600, "checks": checks},
    });
    let raw = call_raw(&record, &stale_report.to_string()).unwrap();
    assert!(
        raw.0.starts_with("409"),
        "a stale report must not open: {raw:?}"
    );
    // Close is honored with its reason.
    let stop = GateClient::open(&instance_dir).unwrap();
    let status = stop.close("测试关闭").unwrap();
    assert_eq!(status.state, GateState::Closed);
    assert_eq!(status.reason, "测试关闭");
    assert_eq!(status.wire.state, WireState::Off);

    // F-168: closing a closed gate is nothing. Threads on several sides
    // each believe they are first; a second close used to advance the
    // epoch again, count again, and put its own reason where the one that
    // closed the gate had been.
    let closed = client.status().unwrap();
    let again = stop.close("a second close, late").unwrap();
    assert_eq!(again.state, GateState::Closed);
    assert_eq!(
        again.reason, "测试关闭",
        "the reason stays the one that closed it"
    );
    assert_eq!(
        again.epoch, closed.epoch,
        "one close, one authorization later"
    );
    assert_eq!(
        again.counts.get("closed"),
        Some(&1),
        "one close is counted once: {:?}",
        again.counts
    );

    // FINDING-008 regressions ------------------------------------
    // A grant while Closed is refused outright (Go: Checking-only).
    let mut checks = std::collections::BTreeMap::new();
    for c in SafetyReport::REQUIRED {
        checks.insert((*c).to_owned(), "passed".to_owned());
    }
    let closed_grant = serde_json::json!({
        "action": "grant",
        "report_id": "whatever",
        "report": {"report_id": "whatever", "checks": checks.clone()},
    });
    let raw = call_raw(&record, &closed_grant.to_string()).unwrap();
    assert!(raw.0.starts_with("409"), "{raw:?}");

    // A grant with a stale window id closes the gate (mis-bound report).
    client.begin_check().unwrap();
    let stale = serde_json::json!({
        "action": "grant",
        "report_id": "stale-id",
        "report": {"report_id": "stale-id", "checks": checks},
    });
    let raw = call_raw(&record, &stale.to_string()).unwrap();
    assert!(raw.0.starts_with("409"), "{raw:?}");
    assert_eq!(client.status().unwrap().state, GateState::Closed);
    remove_profile(&profile);
}

#[test]
fn daemon_binding_refuses_a_second_name_even_with_identical_bytes_and_port() {
    let (profile, path) = prepare_profile();
    let dir = creance_vm::paths::join(&profile, "lima/test-vm");
    fs::create_dir_all(&dir).unwrap();
    let other = creance_vm::paths::join(&profile, "selected.json");
    fs::copy(&path, &other).unwrap();
    let _handle = Gate::start(&dir, &path, &profile, "test-vm", 17896).unwrap();
    let record = Path::new(&dir).join("cage-gate.json");
    let before = fs::read(&record).unwrap();
    assert!(ensure_daemon(&profile, "test-vm", &other, &dir, 17896).is_err());
    assert_eq!(fs::read(&record).unwrap(), before);
    assert!(ensure_daemon(&profile, "test-vm", &path, &dir, 17896).is_ok());
    remove_profile(&profile);
}

#[test]
fn daemon_binding_does_not_reuse_a_serving_legacy_record() {
    let (profile, path) = prepare_profile();
    let dir = creance_vm::paths::join(&profile, "lima/test-vm");
    fs::create_dir_all(&dir).unwrap();
    let _handle = Gate::start(&dir, &path, &profile, "test-vm", 17896).unwrap();
    let record = Path::new(&dir).join("cage-gate.json");
    let mut legacy: serde_json::Value =
        serde_json::from_slice(&fs::read(&record).unwrap()).unwrap();
    legacy.as_object_mut().unwrap().remove("config_id");
    let before = serde_json::to_vec(&legacy).unwrap();
    fs::write(&record, &before).unwrap();
    assert!(ensure_daemon(&profile, "test-vm", &path, &dir, 17896).is_err());
    assert_eq!(fs::read(&record).unwrap(), before);
    assert_eq!(
        GateClient::open(&dir).unwrap().close("stop").unwrap().state,
        GateState::Closed
    );
    remove_profile(&profile);
}

#[test]
fn daemon_binding_checks_the_record_published_during_pid_wait() {
    let (profile, path) = prepare_profile();
    let dir = creance_vm::paths::join(&profile, "lima/test-vm");
    fs::create_dir_all(&dir).unwrap();
    let other = creance_vm::paths::join(&profile, "other.json");
    fs::copy(&path, &other).unwrap();
    let _handle = Gate::start(&dir, &other, &profile, "test-vm", 17896).unwrap();
    let record = Path::new(&dir).join("cage-gate.json");
    let staging = record.with_extension("pending");
    fs::rename(&record, &staging).unwrap();
    let pid_file = creance_vm::pidfile::proxy_pid_file(&profile, "gate.pid");
    creance_vm::pidfile::write(&pid_file, std::process::id() as i32).unwrap();
    let publisher = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(100));
        fs::rename(staging, record).unwrap();
    });
    let result = ensure_daemon(&profile, "test-vm", &path, &dir, 17896);
    publisher.join().unwrap();
    assert!(result.is_err());
    remove_profile(&profile);
}

#[test]
fn daemon_owner_allows_an_unconfigured_first_launch_and_keeps_existing_modes() {
    use std::os::unix::fs::PermissionsExt;
    let root = std::env::temp_dir().join(creance_proxy::token());
    let profile = root.to_str().unwrap();
    let path = creance_vm::paths::join(profile, "first.json");
    let dir = creance_vm::paths::join(profile, "lima/test-vm");
    fs::create_dir_all(&dir).unwrap();
    config::write_private_config(&path, &config::default_config()).unwrap();
    let proxy = root.join("proxy");
    assert!(!proxy.exists());
    let first = Gate::start(&dir, &path, profile, "test-vm", 17896).unwrap();
    assert_eq!(
        proxy.metadata().unwrap().permissions().mode() & 0o777,
        0o700
    );
    assert!(
        active_daemon(profile, &path, &dir)
            .unwrap()
            .unwrap()
            .begin_check()
            .is_err()
    );
    assert_eq!(first.gate.status().state, GateState::Closed);
    drop(first);
    fs::set_permissions(&proxy, fs::Permissions::from_mode(0o750)).unwrap();
    let next = Gate::start(&dir, &path, profile, "test-vm", 17896).unwrap();
    assert_eq!(
        proxy.metadata().unwrap().permissions().mode() & 0o777,
        0o750
    );
    drop(next);
    remove_profile(profile);
}

#[test]
fn daemon_owner_publishes_the_running_fingerprint_before_serving() {
    let (profile, path) = prepare_profile();
    let dir = creance_vm::paths::join(&profile, "lima/test-vm");
    fs::create_dir_all(&dir).unwrap();
    let _handle = Gate::start(&dir, &path, &profile, "test-vm", 17896).unwrap();
    let record = Path::new(&dir).join("cage-running.json");
    let bytes = fs::read(&record).unwrap();
    let running: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(running["pid"], std::process::id());
    assert_eq!(
        running["fingerprint"],
        config::load(&path).unwrap().fingerprint()
    );
    assert!(ensure_daemon(&profile, "test-vm", &path, &dir, 17896).is_ok());
    assert_eq!(fs::read(&record).unwrap(), bytes);
    remove_profile(profile);
}

#[test]
fn daemon_owner_refuses_to_publish_when_running_state_is_unwritable_or_conflicts() {
    let (profile, path) = prepare_profile();
    let dir = creance_vm::paths::join(&profile, "lima/test-vm");
    fs::create_dir_all(&dir).unwrap();
    let running = Path::new(&dir).join("cage-running.json");
    let record = Path::new(&dir).join("cage-gate.json");
    fs::create_dir(&running).unwrap();
    assert!(Gate::start(&dir, &path, &profile, "test-vm", 17896).is_err());
    assert!(!record.exists());
    assert!(running.is_dir());
    fs::remove_dir(&running).unwrap();
    let mut foreign = config::load(&path).unwrap();
    foreign.timezone = "Asia/Tokyo".into();
    creance_vm::running::record_running(&dir, &foreign).unwrap();
    let before = fs::read(&running).unwrap();
    assert!(Gate::start(&dir, &path, &profile, "test-vm", 17896).is_err());
    assert!(!record.exists());
    assert_eq!(fs::read(&running).unwrap(), before);
    remove_profile(profile);
}

#[test]
fn daemon_binding_cannot_publish_over_another_daemon() {
    let (profile, path) = prepare_profile();
    let dir = creance_vm::paths::join(&profile, "lima/test-vm");
    fs::create_dir_all(&dir).unwrap();
    let _handle = Gate::start(&dir, &path, &profile, "test-vm", 17896).unwrap();
    let record = Path::new(&dir).join("cage-gate.json");
    let before = fs::read(&record).unwrap();
    assert!(Gate::start(&dir, &path, &profile, "test-vm", 17896).is_err());
    assert_eq!(fs::read(&record).unwrap(), before);
    remove_profile(&profile);
}

#[test]
fn daemon_binding_normalizes_directory_aliases_but_keeps_the_selected_name() {
    let (profile, path) = prepare_profile();
    let dir = creance_vm::paths::join(&profile, "lima/test-vm");
    fs::create_dir_all(&dir).unwrap();
    let alias = Path::new(&profile).join("alias");
    std::os::unix::fs::symlink(&profile, &alias).unwrap();
    let selected = alias.join("./config.json");
    let alias = alias.to_str().unwrap();
    let selected = selected.to_str().unwrap();
    let handle = Gate::start(&dir, selected, alias, "test-vm", 17896).unwrap();
    let daemon = ensure_daemon(&profile, "test-vm", &path, &dir, 17896).unwrap();
    assert_eq!(daemon.status().unwrap().run_id, handle.record.run_id);
    let (port, token) = daemon.control_material().unwrap();
    assert!(port == handle.record.tcp_port && token == handle.record.token);

    // A replacement at the same path keeps the identity. A different
    // filename even for the very same inode must not.
    let cfg = config::load(&path).unwrap();
    config::write_private_config(&path, &cfg).unwrap();
    assert!(ensure_daemon(alias, "test-vm", selected, &dir, 17896).is_ok());
    let other = creance_vm::paths::join(&profile, "other.json");
    fs::hard_link(&path, &other).unwrap();
    assert!(active_daemon(&profile, &other, &dir).is_err());
    let other_dir = creance_vm::paths::join(&profile, "elsewhere");
    fs::create_dir_all(&other_dir).unwrap();
    let other_path = creance_vm::paths::join(&other_dir, "config.json");
    fs::copy(&path, &other_path).unwrap();
    assert!(active_daemon(&other_dir, &other_path, &dir).is_err());
    assert!(active_daemon(&other_dir, &path, &dir).is_err());
    fs::remove_file(&path).unwrap();
    std::os::unix::fs::symlink(&other_path, &path).unwrap();
    assert!(active_daemon(&profile, &path, &dir).is_err());
    assert!(daemon.control_material().is_err());
    drop(handle);
    remove_profile(profile);
}

#[test]
fn daemon_binding_refuses_untrusted_or_relabelled_records_without_replacement() {
    let (profile, path) = prepare_profile();
    let dir = creance_vm::paths::join(&profile, "lima/test-vm");
    fs::create_dir_all(&dir).unwrap();
    let other = creance_vm::paths::join(&profile, "other.json");
    fs::copy(&path, &other).unwrap();
    let handle = Gate::start(&dir, &path, &profile, "test-vm", 17896).unwrap();
    let daemon = ensure_daemon(&profile, "test-vm", &path, &dir, 17896).unwrap();
    daemon.begin_check().unwrap();
    let record = Path::new(&dir).join("cage-gate.json");
    let original = fs::read(&record).unwrap();
    // A different port must not trigger retirement of another config.
    assert!(ensure_daemon(&profile, "test-vm", &other, &dir, 17897).is_err());
    assert_eq!(fs::read(&record).unwrap(), original);
    assert_eq!(handle.gate.status().state, GateState::Checking);
    let mut forged = handle.record.clone();
    forged.config_id = config_id(&selected_config(&profile, &other).unwrap());
    let mut changed = handle.record.clone();
    changed.run_id = "different".into();
    for (name, bytes) in [
        (&other, serde_json::to_vec(&forged).unwrap()),
        (&path, serde_json::to_vec(&changed).unwrap()),
        (&path, b"invalid".to_vec()),
        (&path, vec![b' '; 4097]),
    ] {
        fs::write(&record, &bytes).unwrap();
        assert!(ensure_daemon(&profile, "test-vm", name, &dir, 17896).is_err());
        assert!(daemon.control_material().is_err());
        assert!(daemon.sync_proxy_revision().is_err());
        assert!(
            daemon
                .grant(&Default::default(), &config::load(&path).unwrap())
                .is_err()
        );
        wait_until(
            || handle.gate.status().state == GateState::Closed,
            4,
            "unverified binding must close at the next watchdog tick",
        );
        assert_eq!(fs::read(&record).unwrap(), bytes);
    }
    fs::write(&record, &original).unwrap();
    assert!(daemon.status().is_ok());
    drop(handle);
    remove_profile(profile);
}

#[test]
fn daemon_binding_serializes_competing_publishers_and_preserves_the_winner() {
    let (profile, path) = prepare_profile();
    let dir = creance_vm::paths::join(&profile, "lima/test-vm");
    fs::create_dir_all(&dir).unwrap();
    let other = creance_vm::paths::join(&profile, "other.json");
    fs::copy(&path, &other).unwrap();
    let barrier = std::sync::Barrier::new(2);
    let start = |config: &str| {
        barrier.wait();
        Gate::start(&dir, config, &profile, "test-vm", 17896)
    };
    let (first, second) = std::thread::scope(|scope| {
        let task = scope.spawn(|| start(&path));
        let second = start(&other);
        (task.join().unwrap(), second)
    });
    let (owner, chosen, rejected) = match (first, second) {
        (Ok(h), Err(_)) => (h, &path, &other),
        (Err(_), Ok(h)) => (h, &other, &path),
        _ => panic!("exactly one daemon may publish"),
    };
    let bound = ensure_daemon(&profile, "test-vm", chosen, &dir, 17896).unwrap();
    assert!(ensure_daemon(&profile, "test-vm", rejected, &dir, 17896).is_err());
    assert_eq!(owner.record.run_id, bound.status().unwrap().run_id);
    let record = Path::new(&dir).join("cage-gate.json");
    fs::remove_file(&record).unwrap();
    let winner = Gate::start(&dir, rejected, &profile, "test-vm", 17896).unwrap();
    assert!(bound.status().is_err());
    assert!(bound.control_material().is_err());
    assert!(bound.begin_check().is_err());
    assert!(bound.sync_proxy_revision().is_err());
    drop(owner);
    let current = active_daemon(&profile, rejected, &dir).unwrap().unwrap();
    assert_eq!(current.status().unwrap().run_id, winner.record.run_id);
    drop(winner);
    remove_profile(profile);
}

#[test]
fn daemon_binding_revoke_checks_every_record_before_closing_any_gate() {
    let (profile, path) = prepare_profile();
    let root = creance_vm::vm::instances_root(&profile);
    let first = creance_vm::paths::join(&root, "a");
    let second = creance_vm::paths::join(&root, "z");
    fs::create_dir_all(&first).unwrap();
    fs::create_dir_all(&second).unwrap();
    let other = creance_vm::paths::join(&profile, "other.json");
    fs::copy(&path, &other).unwrap();
    let own = Gate::start(&first, &path, &profile, "a", 17896).unwrap();
    let foreign = Gate::start(&second, &other, &profile, "z", 17896).unwrap();
    let a = active_daemon(&profile, &path, &first).unwrap().unwrap();
    let z = active_daemon(&profile, &other, &second).unwrap().unwrap();
    a.begin_check().unwrap();
    z.begin_check().unwrap();
    let revoke = || creance_proxy::with_store_lock(&profile, || revoke_config(&profile, &path));
    assert!(revoke().is_err());
    assert_eq!(a.status().unwrap().state, GateState::Checking);
    assert_eq!(z.status().unwrap().state, GateState::Checking);
    drop(foreign);
    let lock = record_lock(&first).unwrap();
    assert!(revoke().is_err());
    assert_eq!(a.status().unwrap().state, GateState::Checking);
    drop(lock);
    // A shared live PID must not make the now empty second directory
    // look like another startup.
    let pid_file = creance_vm::pidfile::proxy_pid_file(&profile, "gate.pid");
    creance_vm::pidfile::write(&pid_file, std::process::id() as i32).unwrap();
    revoke().unwrap();
    assert_eq!(a.status().unwrap().state, GateState::Closed);
    drop(own);
    assert!(
        revoke().is_err(),
        "unknown live PID must block proxy changes"
    );
    fs::remove_file(pid_file).unwrap();
    revoke().unwrap();
    remove_profile(profile);
}

#[test]
fn gate_record_proxy_port_defaults_to_the_fixed_port_era() {
    let legacy: GateRecord = serde_json::from_value(serde_json::json!({
        "socket": "/tmp/control.sock",
        "token": "t",
        "run_id": "r",
    }))
    .unwrap();
    assert_eq!(recorded_proxy_port(&legacy), creance_proxy::DEFAULT_PORT);

    let relocated: GateRecord = serde_json::from_value(serde_json::json!({
        "socket": "/tmp/control.sock",
        "token": "t",
        "run_id": "r",
        "proxy_port": 40349,
    }))
    .unwrap();
    assert_eq!(recorded_proxy_port(&relocated), 40349);
}

#[test]
fn stale_records_retire_but_served_ones_stay() {
    // F-019 regression: a record whose socket no longer answers must be
    // removed, never treated as a working gate; a served record survives.
    let (profile, config_path) = prepare_profile();
    let instance_dir =
        creance_vm::paths::join(&creance_vm::vm::instances_root(&profile), "test-vm");
    fs::create_dir_all(&instance_dir).unwrap();

    // Stale: a valid, private record pointing at a socket nobody serves.
    let record_path = creance_vm::paths::join(&instance_dir, "cage-gate.json");
    let stale = serde_json::json!({
        "socket": creance_vm::paths::join(&profile, "no-such-sock.sock"),
        "token": creance_proxy::token(),
        "run_id": creance_proxy::token()[..32].to_owned(),
    });
    fs::write(&record_path, serde_json::to_vec(&stale).unwrap()).unwrap();
    creance_vm::private::protect_file(&record_path).unwrap();
    assert!(
        active_daemon(&profile, &config_path, &instance_dir)
            .unwrap()
            .is_none()
    );
    close_gates(&profile).unwrap();
    assert!(!Path::new(&record_path).exists(), "record removed");

    // Live: a started gate keeps its record.
    let handle = Gate::start(
        &instance_dir,
        &config_path,
        &profile,
        "gate-test-inst",
        17896,
    )
    .unwrap();
    close_gates(&profile).unwrap();
    assert!(
        active_daemon(&profile, &config_path, &instance_dir)
            .unwrap()
            .is_some()
    );
    assert!(Path::new(&record_path).exists());
    drop(handle);
    remove_profile(&profile);
}

#[test]
fn binding_rejects_a_record_renamed_over_the_owners() {
    // F-028 regression: a daemon renamed over by a successor must see
    // itself as disowned and never touch the winner's wire.
    let (profile, config_path) = prepare_profile();
    let instance_dir = creance_vm::paths::join(&profile, "lima/test-vm");
    fs::create_dir_all(&instance_dir).unwrap();
    let handle = Gate::start(
        &instance_dir,
        &config_path,
        &profile,
        "gate-test-inst",
        17896,
    )
    .unwrap();
    assert!(handle.gate.binding_matches(), "fresh gate owns its record");

    // A successor's record: same shape, different run_id.
    let successor = serde_json::json!({
        "socket": handle.record.socket,
        "token": handle.record.token,
        "run_id": creance_proxy::token()[..32].to_owned(),
    });
    let record_path = creance_vm::paths::join(&instance_dir, "cage-gate.json");
    fs::write(&record_path, serde_json::to_vec(&successor).unwrap()).unwrap();
    assert!(
        !handle.gate.binding_matches(),
        "renamed-over gate is disowned"
    );

    // And an unreadable record also means "do not touch the wire".
    fs::write(&record_path, b"not json").unwrap();
    assert!(!handle.gate.binding_matches(), "garbage record: hold back");
    drop(handle);
    remove_profile(&profile);
}

#[test]
fn socket_probe_distinguishes_slow_from_dead() {
    // F-029 regression: only connect-level death retires a record.
    let (profile, config_path) = prepare_profile();
    let instance_dir = creance_vm::paths::join(&profile, "lima/test-vm");
    fs::create_dir_all(&instance_dir).unwrap();
    let record_path = creance_vm::paths::join(&instance_dir, "cage-gate.json");
    let write_record = |socket: &str| {
        let record = serde_json::json!({
            "socket": socket,
            "token": creance_proxy::token(),
            "run_id": creance_proxy::token()[..32].to_owned(),
        });
        fs::write(&record_path, serde_json::to_vec(&record).unwrap()).unwrap();
        creance_vm::private::protect_file(&record_path).unwrap();
    };

    // A gate that serves: alive.
    let handle = Gate::start(
        &instance_dir,
        &config_path,
        &profile,
        "gate-test-inst",
        17896,
    )
    .unwrap();
    assert!(
        socket_live(&GateClient::open(&instance_dir).unwrap().record).unwrap(),
        "serving gate is alive"
    );
    drop(handle);

    // The frozen-daemon shape: a listener that never accepts or reads
    // still completes connects — it must count as ALIVE, not stale.
    let frozen_dir = std::env::temp_dir().join(format!(
        "gate-frozen-{}",
        creance_proxy::token()[..8].to_owned()
    ));
    fs::create_dir_all(&frozen_dir).unwrap();
    let frozen_sock = frozen_dir.join("control.sock");
    let listener = std::os::unix::net::UnixListener::bind(&frozen_sock).unwrap();
    write_record(frozen_sock.to_string_lossy().as_ref());
    assert!(
        socket_live(&GateClient::open(&instance_dir).unwrap().record).unwrap(),
        "frozen-but-bound daemon must not be retired"
    );

    // The dead shape: the listener is gone, its socket file remains
    // (exactly what a SIGKILLed daemon leaves behind). A connect that
    // raced into the backlog before the close can still succeed for a
    // beat — poll to refused instead of asserting the instant state
    // (the R12-known flake, finally given a deterministic shape).
    drop(listener);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    loop {
        if !socket_live(&GateClient::open(&instance_dir).unwrap().record).unwrap() {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "refused socket is dead"
        );
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    fs::remove_dir_all(&frozen_dir).unwrap();
    remove_profile(&profile);
}

#[test]
fn disowned_handle_drop_leaves_the_successors_record() {
    // F-028's last twist: a renamed-over loser dropping its handle used
    // to delete whatever record was live — the winner's — cascading
    // into a full gate collapse (verified on the live machine).
    let (profile, config_path) = prepare_profile();
    let instance_dir = creance_vm::paths::join(&profile, "lima/test-vm");
    fs::create_dir_all(&instance_dir).unwrap();
    let record_path = creance_vm::paths::join(&instance_dir, "cage-gate.json");
    let loser = Gate::start(
        &instance_dir,
        &config_path,
        &profile,
        "gate-test-inst",
        17896,
    )
    .unwrap();

    // A successor renames over the record; the loser notices and disowns.
    let successor = serde_json::json!({
        "socket": loser.record.socket,
        "token": loser.record.token,
        "run_id": creance_proxy::token()[..32].to_owned(),
    });
    fs::write(&record_path, serde_json::to_vec(&successor).unwrap()).unwrap();
    assert!(!loser.gate.binding_matches());
    loser.disown();
    drop(loser);

    assert!(
        Path::new(&record_path).exists(),
        "a disowned drop must not delete the winner's record"
    );
    remove_profile(&profile);
}

#[test]
fn ensure_daemon_waits_out_a_pid_without_a_record() {
    // F-035: an unknown live process must neither be reused nor
    // overwritten if its record never arrives.
    let (profile, config_path) = prepare_profile();
    let instance_dir = creance_vm::paths::join(&profile, "lima/test-vm");
    fs::create_dir_all(&instance_dir).unwrap();
    fs::create_dir_all(creance_vm::proxy_dir(&profile)).unwrap();
    let mut bystander = std::process::Command::new("sleep")
        .arg("30")
        .spawn()
        .unwrap();
    // Legacy bare-pid shape: alive semantics without a record.
    fs::write(
        creance_vm::pidfile::proxy_pid_file(&profile, "gate.pid"),
        format!("{}\n", bystander.id()),
    )
    .unwrap();

    assert!(active_daemon(&profile, &config_path, &instance_dir).is_err());
    let started = std::time::Instant::now();
    let result = ensure_daemon(
        &profile,
        "gate-test-inst",
        &config_path,
        &instance_dir,
        17896,
    );
    assert!(result.is_err());
    assert!(started.elapsed() >= Duration::from_millis(1100));
    assert!(!Path::new(&instance_dir).join("cage-gate.json").exists());
    let pid_file = creance_vm::pidfile::proxy_pid_file(&profile, "gate.pid");
    assert_eq!(
        creance_vm::pidfile::load(&pid_file).unwrap().pid,
        bystander.id() as i32
    );
    let _ = std::fs::remove_file(creance_vm::pidfile::proxy_pid_file(&profile, "gate.pid"));
    let _ = bystander.kill();
    let _ = bystander.wait();
    remove_profile(&profile);
}

#[test]
fn unreadable_record_never_degrades_the_bearer_check() {
    // F-037 regression: the token lives in memory — an unreadable
    // record file (chmod 000, or the removal window during close)
    // must not turn the check into `constant_time_eq("", "")`, which
    // let a credential-less process drive check→grant→open.
    let (profile, config_path) = prepare_profile();
    let instance_dir = creance_vm::paths::join(&profile, "lima/test-vm");
    fs::create_dir_all(&instance_dir).unwrap();
    let handle = Gate::start(
        &instance_dir,
        &config_path,
        &profile,
        "gate-test-inst",
        17896,
    )
    .unwrap();
    let record = handle.record.clone();

    let status = |bearer: &str| -> String {
        use std::io::{Read, Write};
        use std::os::unix::net::UnixStream;
        let mut stream = UnixStream::connect(&record.socket).unwrap();
        let auth = if bearer.is_empty() {
            String::new()
        } else {
            format!("Authorization: Bearer {bearer}\r\n")
        };
        stream
            .write_all(format!("GET /status HTTP/1.1\r\nHost: gate\r\n{auth}\r\n").as_bytes())
            .unwrap();
        let mut raw = Vec::new();
        stream.read_to_end(&mut raw).unwrap();
        String::from_utf8_lossy(&raw)
            .lines()
            .next()
            .unwrap_or_default()
            .split_whitespace()
            .nth(1)
            .unwrap_or_default()
            .to_owned()
    };

    // Baseline: right token works, empty bearer is refused.
    assert_eq!(status(&record.token), "200");
    assert_eq!(status(""), "403");

    // The record unreadable: the in-memory token keeps serving the
    // legitimate holder and still refuses the credential-less.
    let record_path = creance_vm::paths::join(&instance_dir, "cage-gate.json");
    let mut perms = fs::metadata(&record_path).unwrap().permissions();
    use std::os::unix::fs::PermissionsExt;
    perms.set_mode(0o000);
    fs::set_permissions(&record_path, perms).unwrap();
    assert_eq!(status(""), "403", "no credential stays refused");
    assert_eq!(status(&record.token), "200", "holder unaffected");
    drop(handle);
    remove_profile(&profile);
}

#[test]
fn truncate_reason_enforces_the_byte_budget() {
    // FINDING-008: multi-byte text must actually hit the 200-byte cap.
    let cjk = "好".repeat(150); // 450 bytes
    let truncated = truncate_utf8(&cjk, 200);
    assert!(truncated.len() <= 200, "{}", truncated.len());
    assert!(truncated.chars().all(|c| c == '好'));
    assert_eq!(truncate_utf8("abc", 200), "abc");
    assert_eq!(truncate_utf8(&"a".repeat(300), 200).len(), 200);
}

#[test]
fn gate_rejects_missing_auth_and_bad_hosts() {
    let (profile, config_path) = prepare_profile();
    let instance_dir = creance_vm::paths::join(&profile, "lima/test-vm");
    fs::create_dir_all(&instance_dir).unwrap();
    let handle = Gate::start(
        &instance_dir,
        &config_path,
        &profile,
        "gate-test-inst",
        17896,
    )
    .unwrap();
    let record = handle.record.clone();
    use std::io::{Read, Write};
    use std::os::unix::net::UnixStream;
    let _raw_full = |request: &str| -> String {
        let mut stream = UnixStream::connect(&record.socket).unwrap();
        stream.write_all(request.as_bytes()).unwrap();
        let mut raw = Vec::new();
        stream.read_to_end(&mut raw).unwrap();
        String::from_utf8_lossy(&raw)
            .lines()
            .next()
            .unwrap_or_default()
            .to_owned()
    };
    let raw_no_auth = |request: &str| -> String {
        let mut stream = UnixStream::connect(&record.socket).unwrap();
        stream.write_all(request.as_bytes()).unwrap();
        let mut raw = Vec::new();
        stream.read_to_end(&mut raw).unwrap();
        String::from_utf8_lossy(&raw)
            .lines()
            .next()
            .unwrap()
            .split_whitespace()
            .nth(1)
            .unwrap_or_default()
            .to_owned()
    };
    assert!(
        raw_no_auth("POST /control HTTP/1.1\r\nHost: gate\r\nContent-Length: 2\r\n\r\n{}")
            .starts_with("403")
    );
    assert!(raw_no_auth(&format!("POST /control HTTP/1.1\r\nHost: evil\r\nAuthorization: Bearer {}\r\nContent-Length: 2\r\n\r\n{{}}", record.token)).starts_with("403"));
    // F-079/FINDING-006: a duplicated Content-Length — even two
    // identical values — is an ambiguity smuggling vector (400,
    // before any auth check).
    assert!(raw_no_auth(
        "POST /control HTTP/1.1\r\nHost: gate\r\nContent-Length: 2\r\nContent-Length: 2\r\n\r\n{}"
    )
    .starts_with("400"));
    // Valid command with the right token goes through.
    let body = r#"{"action":"check"}"#;
    let got = raw_no_auth(&format!(
        "POST /control HTTP/1.1\r\nHost: gate\r\nAuthorization: Bearer {}\r\nContent-Length: {}\r\n\r\n{}",
        record.token,
        body.len(),
        body
    ));
    assert!(got.starts_with("200"));
    remove_profile(&profile);
}

#[test]
fn sync_proxy_revision_accepts_revision_change_only() {
    let (profile, config_path) = prepare_profile();
    let instance_dir = creance_vm::paths::join(&profile, "lima/test-vm");
    fs::create_dir_all(&instance_dir).unwrap();
    let handle = Gate::start(
        &instance_dir,
        &config_path,
        &profile,
        "gate-test-inst",
        17896,
    )
    .unwrap();
    let _record = handle.record.clone();
    let client = active_daemon(&profile, &config_path, &instance_dir)
        .unwrap()
        .unwrap();

    // Rotate the store revision and re-apply into config.json the way
    // `cage proxy-select` does; sync then adopts it and closes.
    let mut store = creance_proxy::load(&profile).unwrap();
    store.revision = creance_proxy::token();
    creance_proxy::save(&profile, &store).unwrap();
    let mut new_config = config::load(&config_path).unwrap();
    new_config.proxy_url = store.endpoint();
    new_config.proxy_revision = store.revision.clone();
    config::write_private_config(&config_path, &new_config).unwrap();
    match client.sync_proxy_revision() {
        Ok(status) => {
            assert_eq!(status.state, GateState::Closed);
            assert_eq!(
                config::load(&config_path).unwrap().proxy_revision,
                new_config.proxy_revision
            );
        }
        Err(e) => panic!("SYNC-DEBUG err: {e}"),
    }
    let _ = store;
    remove_profile(&profile);
}

#[test]
fn unchanged_sync_is_blind_to_nothing_anchor_drift_closes() {
    // F-041 regression: an anchor change with an unmoved revision used
    // to take the idempotent Unchanged path even when exit_policy
    // differed, and the OPEN gate survived against the old anchor's
    // evidence. Both drift shapes must now demand a restart.
    let (profile, config_path) = prepare_profile();
    let instance_dir = creance_vm::paths::join(&profile, "lima/test-vm");
    fs::create_dir_all(&instance_dir).unwrap();
    let handle = Gate::start(
        &instance_dir,
        &config_path,
        &profile,
        "gate-test-inst",
        17896,
    )
    .unwrap();
    let client = active_daemon(&profile, &config_path, &instance_dir)
        .unwrap()
        .unwrap();

    // bound→bound anchor swap, revision untouched.
    let mut changed = config::load(&config_path).unwrap();
    changed.exit_policy = crate::exit_policy::Policy {
        mode: "static".to_owned(),
        scope: "country".to_owned(),
        ip: "203.0.113.7".to_owned(),
        ..Default::default()
    };
    config::write_private_config(&config_path, &changed).unwrap();
    let err = client.sync_proxy_revision().unwrap_err();
    assert!(
        err.contains("需要重启") || err.contains("HTTP 409"),
        "anchor swap: {err}"
    );

    // mode migration (dynamic/any → static), revision untouched.
    let mut changed = config::load(&config_path).unwrap();
    changed.exit_policy = crate::exit_policy::Policy {
        mode: "static".to_owned(),
        scope: "any".to_owned(),
        ip: "198.51.100.9".to_owned(),
        ..Default::default()
    };
    config::write_private_config(&config_path, &changed).unwrap();
    let err = client.sync_proxy_revision().unwrap_err();
    assert!(
        err.contains("需要重启") || err.contains("HTTP 409"),
        "mode migration: {err}"
    );

    // And the truly unchanged config (the one the gate recorded at
    // start) still syncs clean through the idempotent path.
    let original = config::load(&config_path).unwrap();
    let mut restored = original.clone();
    restored.exit_policy = Default::default();
    config::write_private_config(&config_path, &restored).unwrap();
    client.sync_proxy_revision().unwrap();
    drop(handle);
    remove_profile(&profile);
}

#[test]
fn sync_proxy_revision_rejects_other_changes() {
    let (profile, config_path) = prepare_profile();
    let instance_dir = creance_vm::paths::join(&profile, "lima/test-vm");
    fs::create_dir_all(&instance_dir).unwrap();
    let handle = Gate::start(
        &instance_dir,
        &config_path,
        &profile,
        "gate-test-inst",
        17896,
    )
    .unwrap();
    let _record = handle.record.clone();
    let client = active_daemon(&profile, &config_path, &instance_dir)
        .unwrap()
        .unwrap();

    // A timezone change is not a revision change: refused.
    let mut changed = config::load(&config_path).unwrap();
    changed.timezone = "Asia/Tokyo".to_owned();
    config::write_private_config(&config_path, &changed).unwrap();
    let err = client.sync_proxy_revision().unwrap_err();
    assert!(
        err.contains("需要重启环境") || err.contains("HTTP 409"),
        "{err}"
    );
    remove_profile(&profile);
}

#[test]
fn watchdog_fuses_open_gate_when_core_unreachable() {
    // 0.6.x 常驻巡检/自动熔断：Open 态闸连续 3 tick（≈1.5s）探不
    // 到托管核心的 loopback 监听 → 熔断关闸；监听存活则不熔断。
    let (profile, config_path) = prepare_profile();
    let instance_dir = creance_vm::paths::join(&profile, "qemu/fuse-vm");
    fs::create_dir_all(&instance_dir).unwrap();
    // A port nothing listens on: bind :0 once, learn the port, drop.
    let dead_port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let handle = Gate::start(
        &instance_dir,
        &config_path,
        &profile,
        "fuse-inst-dead",
        dead_port,
    )
    .unwrap();
    {
        let mut inner = lock_or_recover(&handle.gate.inner);
        inner.state = GateState::Open;
        inner.opened_at = Some(Instant::now());
        inner.lease = Duration::from_secs(600);
    }
    // F-102/NC-WDthr8: the fuse must fire within ~2s — a widened
    // threshold (>=8 ticks ≈ 4s) would still pass a bare "closes
    // eventually" check. Measure the latency, don't just poll for
    // the end state.
    let t0 = Instant::now();
    // Lower bound too (F-110): at ~1.3s only two dead ticks have
    // sampled (500ms loop) — fusing that early means the threshold
    // shrank below 3.
    std::thread::sleep(Duration::from_millis(1300));
    {
        let inner = lock_or_recover(&handle.gate.inner);
        assert_eq!(
            inner.state,
            GateState::Open,
            "two dead ticks must not fuse — threshold is 3"
        );
    }
    let deadline = Instant::now() + Duration::from_secs(5);
    let status = loop {
        std::thread::sleep(Duration::from_millis(50));
        let inner = lock_or_recover(&handle.gate.inner);
        if inner.state == GateState::Closed || Instant::now() > deadline {
            break inner.status(&handle.gate.run_id);
        }
    };
    assert_eq!(status.state, GateState::Closed, "{status:?}");
    assert!(status.reason.contains("熔断"), "{status:?}");
    assert!(
        t0.elapsed() <= Duration::from_millis(3000),
        "fuse must land inside ~3 ticks: {:?}",
        t0.elapsed()
    );

    drop(handle);
    // Live listener → no fuse.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let live_port = listener.local_addr().unwrap().port();
    let handle = Gate::start(
        &instance_dir,
        &config_path,
        &profile,
        "fuse-inst-live",
        live_port,
    )
    .unwrap();
    {
        let mut inner = lock_or_recover(&handle.gate.inner);
        inner.state = GateState::Open;
        inner.opened_at = Some(Instant::now());
        inner.lease = Duration::from_secs(600);
    }
    std::thread::sleep(Duration::from_millis(2500));
    let inner = lock_or_recover(&handle.gate.inner);
    assert_eq!(inner.state, GateState::Open, "live core must not fuse");
    drop(inner);
    drop(handle);
    drop(listener);
    remove_profile(&profile);
}

/// 租期续约变异钉（阻塞项 1 修复）：Open 态闸的 90s 租期是死手开关，
/// 续约必须由「通过 verdict 的证据采样」挣来。三枚钉子钉住三个变异：
/// 删掉续约行（1 失败）、失败采样也续约（2 失败）、定罪后仍续约（3 失败）。
fn open_gate_with_report(
    profile: &str,
    config_path: &str,
    instance: &str,
    lease: Duration,
) -> GateHandle {
    let instance_dir = creance_vm::paths::join(profile, "qemu/lease-vm");
    fs::create_dir_all(&instance_dir).unwrap();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let live_port = listener.local_addr().unwrap().port();
    // The core-liveness probe connects every 500ms. A never-accepting
    // listener's backlog fills after ~90s and the probe starts failing —
    // that is exactly the 101s soak failure (closed "代理核心不可达").
    // Accept and drop so the fake core behaves like the real one.
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            drop(stream);
        }
    });
    let handle = Gate::start(&instance_dir, config_path, profile, instance, live_port).unwrap();
    {
        let mut inner = lock_or_recover(&handle.gate.inner);
        inner.state = GateState::Open;
        inner.opened_at = Some(Instant::now());
        inner.authorized_at = Some(Instant::now());
        inner.lease = lease;
        // Renewal evaluates the authorized snapshot, not the file: make the
        // helper's snapshot a valid passing policy for the test samples.
        inner.recorded = test_config();
        let checks = [
            ("exit_country".to_owned(), "US".to_owned()),
            ("exit_ip".to_owned(), "1.2.3.4".to_owned()),
        ]
        .into_iter()
        .collect();
        inner.report = Some(SafetyReport {
            report_id: "r".to_owned(),
            run_id: handle.gate.run_id.clone(),
            created_at: 1,
            checks,
        });
    }
    handle
}

type SampleOutcome = Result<
    (
        creance_vm::config::Config,
        creance_net::trace::ExitSample,
        bool,
    ),
    String,
>;

/// Lands a sample the way the real sampler does: tagged with the epoch it
/// was launched under — here the authorization that is open right now.
fn inject_sample(handle: &GateHandle, outcome: SampleOutcome) {
    let epoch = lock_or_recover(&handle.gate.inner).epoch;
    inject_sample_launched_under(handle, epoch, outcome);
}

/// Lands a sample tagged with an EARLIER authorization, i.e. a sampler that
/// was in flight when the gate closed and finishes afterwards.
fn inject_sample_launched_under(handle: &GateHandle, epoch: u64, outcome: SampleOutcome) {
    lock_or_recover(&handle.gate.evidence).result = Some(SampledExit { epoch, outcome });
}

/// Waits until a watchdog tick has taken the landed sample. The slot holds
/// one sample: injecting the next one on a fixed sleep can overwrite the
/// previous one before the tick gets to it, and the first ticks after an
/// open are slow (the wire is being raised).
fn wait_sample_taken(handle: &GateHandle) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while lock_or_recover(&handle.gate.evidence).result.is_some() {
        assert!(
            Instant::now() < deadline,
            "the watchdog never took the landed sample"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Re-authorizes the same gate the way a fresh gate-open flow leaves it: a
/// check window, then Open with a report bound to the new window. Returns the
/// new authorization's epoch.
fn reauthorize(handle: &GateHandle, lease: Duration, country: &str, ip: &str) -> u64 {
    {
        let mut inner = lock_or_recover(&handle.gate.inner);
        inner.state = GateState::Checking;
        inner.opened_at = Some(Instant::now());
        inner.lease_started_at = Some(Instant::now());
        inner.authorized_at = None;
        inner.lease = CHECK_LEASE;
        inner.check_id = "reauthorized-window".to_owned();
    }
    let mut inner = lock_or_recover(&handle.gate.inner);
    inner.state = GateState::Open;
    inner.opened_at = Some(Instant::now());
    inner.lease_started_at = Some(Instant::now());
    inner.authorized_at = Some(Instant::now());
    inner.lease = lease;
    inner.recorded = test_config();
    let checks = [
        ("exit_country".to_owned(), country.to_owned()),
        ("exit_ip".to_owned(), ip.to_owned()),
    ]
    .into_iter()
    .collect();
    inner.report = Some(SafetyReport {
        report_id: "r2".to_owned(),
        run_id: handle.gate.run_id.clone(),
        created_at: 1,
        checks,
    });
    inner.epoch
}

fn test_config() -> creance_vm::config::Config {
    // A valid, policy-off config: the tests here exercise renewal/state,
    // not exit policy (that has its own tests). An empty/invalid policy is
    // Unknown and correctly closes the gate.
    let mut cfg = creance_vm::config::Config::default();
    cfg.exit_policy.mode = "dynamic".to_owned();
    cfg.exit_policy.scope = "any".to_owned();
    cfg
}

fn us_sample() -> Result<
    (
        creance_vm::config::Config,
        creance_net::trace::ExitSample,
        bool,
    ),
    String,
> {
    Ok((
        test_config(),
        creance_net::trace::ExitSample {
            ip: "1.2.3.4".to_owned(),
            country: "US".to_owned(),
        },
        true,
    ))
}

#[test]
fn passing_sample_renews_open_lease() {
    let (profile, config_path) = prepare_profile();
    // One passing sample is not enough: renewal needs two consecutive
    // passing samples (a lucky relay hop must not buy a lease). With a 4s
    // lease, two samples injected at ~0.6s/~1.0s renew the clock; without
    // them the gate would die at 4s.
    let handle = open_gate_with_report(
        &profile,
        &config_path,
        "lease-renew",
        Duration::from_secs(4),
    );
    std::thread::sleep(Duration::from_millis(600));
    inject_sample(&handle, us_sample());
    // Leave one full watchdog tick between injections; writing the second
    // sample into the slot at the same tick that consumes the first is a
    // race, not evidence.
    std::thread::sleep(Duration::from_millis(600));
    inject_sample(&handle, us_sample());
    std::thread::sleep(Duration::from_millis(1000));
    {
        let inner = lock_or_recover(&handle.gate.inner);
        assert_eq!(
            inner.state,
            GateState::Open,
            "passing sample must renew the lease"
        );
        assert!(
            inner.lease_started_at.unwrap().elapsed() < Duration::from_millis(2500),
            "lease_started_at must be reset by the second passing sample"
        );
    }
    // Renewal is continuous, not one-shot: a second sample keeps it alive
    // past where even the renewed lease would have died.
    inject_sample(&handle, us_sample());
    std::thread::sleep(Duration::from_millis(1200));
    let inner = lock_or_recover(&handle.gate.inner);
    assert_eq!(
        inner.state,
        GateState::Open,
        "second sample must renew again"
    );
    drop(inner);
    drop(handle);
    remove_profile(&profile);
}

#[test]
fn open_lease_survives_101_seconds() {
    // The original product bug: the agent lost the wire ~90s in because the
    // lease was 90s and nothing renewed it. At the real 60s lease, samples
    // every 9s (inside the 15s cadence) must keep it open past 101s.
    let (profile, config_path) = prepare_profile();
    let handle = open_gate_with_report(&profile, &config_path, "lease-soak-101", OPEN_LEASE);
    // No exit_country baseline: the real sampler stands down, so the
    // injected samples below are the only evidence (no race on the slot).
    lock_or_recover(&handle.gate.inner)
        .report
        .as_mut()
        .unwrap()
        .checks
        .remove("exit_country");
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(101) {
        std::thread::sleep(Duration::from_millis(9000));
        inject_sample(&handle, us_sample());
        let (state, reason, inner_epoch, opened) = {
            let inner = lock_or_recover(&handle.gate.inner);
            (
                inner.state.clone(),
                inner.reason.clone(),
                inner.epoch,
                inner.lease_started_at.map(|t| t.elapsed()),
            )
        };
        let (streak, ticks, in_flight) = {
            let ev = lock_or_recover(&handle.gate.evidence);
            (ev.streak, ev.ticks, ev.in_flight)
        };
        println!(
            "t={:?} state={:?} reason={:?} streak={} ticks={} in_flight={:?} inner_epoch={} lease_started={:?}",
            start.elapsed(),
            state,
            reason,
            streak,
            ticks,
            in_flight,
            inner_epoch,
            opened
        );
        assert_eq!(
            state,
            GateState::Open,
            "gate closed at {:?}",
            start.elapsed()
        );
    }
    drop(handle);
    remove_profile(&profile);
}

#[test]
#[ignore = "5-minute real-time soak; run explicitly"]
fn open_lease_soak_five_minutes() {
    let (profile, config_path) = prepare_profile();
    let handle = open_gate_with_report(&profile, &config_path, "lease-soak-300", OPEN_LEASE);
    // No exit_country baseline: the real sampler stands down, so the
    // injected samples below are the only evidence (no race on the slot).
    lock_or_recover(&handle.gate.inner)
        .report
        .as_mut()
        .unwrap()
        .checks
        .remove("exit_country");
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(300) {
        std::thread::sleep(Duration::from_millis(9000));
        inject_sample(&handle, us_sample());
        let inner = lock_or_recover(&handle.gate.inner);
        assert_eq!(
            inner.state,
            GateState::Open,
            "gate closed at {:?}",
            start.elapsed()
        );
    }
    drop(handle);
    remove_profile(&profile);
}

#[test]
fn failed_sample_does_not_renew_lease() {
    let (profile, config_path) = prepare_profile();
    let handle =
        open_gate_with_report(&profile, &config_path, "lease-fail", Duration::from_secs(3));
    let started = lock_or_recover(&handle.gate.inner).lease_started_at;
    std::thread::sleep(Duration::from_millis(600));
    inject_sample(&handle, Err("upstream jitter".to_owned()));
    // The sample is judged on a tick within ~0.5s. A failure must leave the
    // lease clock exactly where it was: asserted on the clock itself, since
    // a one-off renewal used to hide inside the window this test waited out
    // before the gate expired anyway (F-143 mu1).
    std::thread::sleep(Duration::from_millis(900));
    {
        let inner = lock_or_recover(&handle.gate.inner);
        assert_eq!(inner.state, GateState::Open);
        assert_eq!(
            inner.lease_started_at, started,
            "a failed sample must not move the lease clock"
        );
    }
    assert_eq!(
        lock_or_recover(&handle.gate.evidence).streak,
        0,
        "a failed sample must reset the passing streak"
    );
    // Failure neither convicts nor renews: the dead-man switch fires on time.
    let deadline = Instant::now() + Duration::from_secs(3);
    let state = loop {
        std::thread::sleep(Duration::from_millis(50));
        let inner = lock_or_recover(&handle.gate.inner);
        if inner.state == GateState::Closed || Instant::now() > deadline {
            break inner.state == GateState::Closed;
        }
    };
    assert!(state, "unrenewed lease must expire closed");
    let inner = lock_or_recover(&handle.gate.inner);
    assert!(inner.reason.contains("租期"), "{:?}", inner.reason);
    drop(inner);
    drop(handle);
    remove_profile(&profile);
}

#[test]
fn convicting_sample_closes_instead_of_renewing() {
    let (profile, config_path) = prepare_profile();
    let handle = open_gate_with_report(
        &profile,
        &config_path,
        "lease-drift",
        Duration::from_millis(1500),
    );
    std::thread::sleep(Duration::from_millis(600));
    inject_sample(
        &handle,
        Ok((
            creance_vm::config::Config::default(),
            creance_net::trace::ExitSample {
                ip: "9.9.9.9".to_owned(),
                country: "DE".to_owned(),
            },
            true,
        )),
    );
    let deadline = Instant::now() + Duration::from_secs(2);
    let inner_state = loop {
        std::thread::sleep(Duration::from_millis(50));
        let inner = lock_or_recover(&handle.gate.inner);
        if inner.state == GateState::Closed || Instant::now() > deadline {
            break (inner.state == GateState::Closed, inner.reason.clone());
        }
    };
    assert!(inner_state.0);
    assert!(inner_state.1.contains("US → DE"), "{}", inner_state.1);
    drop(handle);
    remove_profile(&profile);
}

#[test]
fn no_baseline_means_no_samples_no_renewal() {
    // 无基线的旧报告：采样循环不开火（has_baseline 门），续约无从挣得，
    // 90s 死手开关照原样收闸——fail-closed 语义对旧报告不松懈。
    let (profile, config_path) = prepare_profile();
    let handle = open_gate_with_report(
        &profile,
        &config_path,
        "lease-nobase",
        Duration::from_millis(1500),
    );
    {
        let mut inner = lock_or_recover(&handle.gate.inner);
        inner.report = Some(SafetyReport {
            report_id: "r".to_owned(),
            run_id: handle.gate.run_id.clone(),
            created_at: 1,
            checks: Default::default(),
        });
    }
    let deadline = Instant::now() + Duration::from_secs(3);
    let state = loop {
        std::thread::sleep(Duration::from_millis(50));
        let inner = lock_or_recover(&handle.gate.inner);
        if inner.state == GateState::Closed || Instant::now() > deadline {
            break inner.state == GateState::Closed;
        }
    };
    assert!(state, "baseline-less reports must not renew");
    drop(handle);
    remove_profile(&profile);
}

#[test]
fn no_baseline_never_launches_a_sampler() {
    // F-143 mu3：没有国别基线就不该发射采样。直接把节拍计数拨到发射
    // 线上——发射过就会归零，没发射就一直往上数。
    let (profile, config_path) = prepare_profile();
    let handle = open_gate_with_report(&profile, &config_path, "lease-nobase-launch", OPEN_LEASE);
    lock_or_recover(&handle.gate.inner).report = Some(SafetyReport {
        report_id: "r".to_owned(),
        run_id: handle.gate.run_id.clone(),
        created_at: 1,
        checks: Default::default(),
    });
    lock_or_recover(&handle.gate.evidence).ticks = EVIDENCE_EVERY_TICKS;
    std::thread::sleep(Duration::from_millis(1300));
    {
        let ev = lock_or_recover(&handle.gate.evidence);
        assert!(
            ev.ticks >= EVIDENCE_EVERY_TICKS,
            "the tick counter was reset: something launched without a baseline (ticks={})",
            ev.ticks
        );
        assert_eq!(ev.in_flight, None);
    }
    let inner = lock_or_recover(&handle.gate.inner);
    assert_eq!(inner.state, GateState::Open);
    assert!(
        !inner.counts.contains_key("exit_sample_failed"),
        "a sample was taken and failed: {:?}",
        inner.counts
    );
    drop(inner);
    drop(handle);
    remove_profile(&profile);
}

#[test]
fn sampler_left_in_flight_by_a_closed_authorization_does_not_block_the_next_one() {
    // 关闸不再复位证据槽，所以上一代的在途标记会留在槽里。它不能挡住
    // 新一代的采样：在途判定按代际比对。
    let (profile, config_path) = prepare_profile();
    let handle = open_gate_with_report(&profile, &config_path, "lease-stale-inflight", OPEN_LEASE);
    let current = lock_or_recover(&handle.gate.inner).epoch;
    {
        let mut ev = lock_or_recover(&handle.gate.evidence);
        ev.ticks = EVIDENCE_EVERY_TICKS;
        ev.in_flight = Some(current.wrapping_sub(1));
    }
    std::thread::sleep(Duration::from_millis(1300));
    let ev = lock_or_recover(&handle.gate.evidence);
    assert!(
        ev.ticks < EVIDENCE_EVERY_TICKS,
        "no sampler launched for the new authorization (ticks={:?}, in_flight={:?})",
        ev.ticks,
        ev.in_flight
    );
    drop(ev);
    drop(handle);
    remove_profile(&profile);
}

#[test]
fn stale_sample_launched_before_close_cannot_convict_the_reopened_gate() {
    // F-142：关闸那一刻在途的旧采样，在重新授权之后才落地。它属于上一
    // 代授权（基线 US，实测到漂移出口 DE）；新一代（基线 JP）不能被它
    // 判死。
    let (profile, config_path) = prepare_profile();
    let handle = open_gate_with_report(
        &profile,
        &config_path,
        "lease-stale-convict",
        Duration::from_secs(600),
    );
    let instance_dir = creance_vm::paths::join(&profile, "qemu/lease-vm");
    let launch_epoch = {
        let mut ev = lock_or_recover(&handle.gate.evidence);
        let epoch = lock_or_recover(&handle.gate.inner).epoch;
        ev.in_flight = Some(epoch);
        epoch
    };
    let drifted = Ok((
        creance_vm::config::Config::default(),
        creance_net::trace::ExitSample {
            ip: "9.9.9.9".to_owned(),
            country: "DE".to_owned(),
        },
        true,
    ));
    // 关闸走真实的控制通路；随后像一次新的开闸流程那样重新授权。
    GateClient::open(&instance_dir)
        .unwrap()
        .close("F-142 关闸")
        .unwrap();
    let reopened = reauthorize(&handle, Duration::from_secs(600), "JP", "8.8.8.8");
    assert!(
        reopened > launch_epoch,
        "close must advance the epoch: launch={launch_epoch} reopened={reopened}"
    );
    // 迟到的落地发生在重新授权之后。
    inject_sample_launched_under(&handle, launch_epoch, drifted);
    wait_sample_taken(&handle);
    let inner = lock_or_recover(&handle.gate.inner);
    assert_eq!(
        inner.state,
        GateState::Open,
        "a sample of the closed authorization must not convict the new one: {:?}",
        inner.reason
    );
    assert_eq!(
        inner.counts.get("exit_sample_stale"),
        Some(&1),
        "the late sample is counted as stale, not judged: {:?}",
        inner.counts
    );
    drop(inner);
    drop(handle);
    remove_profile(&profile);
}

#[test]
fn stale_passing_sample_cannot_renew_or_shorten_the_new_requirement() {
    // F-142 的另一半：迟到的旧样本恰好通过时，不能给新一代续约，也不
    // 能替它攒连续计数。上一代先攒下一格；新一代之后拿到「一枚旧样本 +
    // 一枚本代样本」，租期时钟必须一动不动。
    let (profile, config_path) = prepare_profile();
    let handle = open_gate_with_report(
        &profile,
        &config_path,
        "lease-stale-renew",
        Duration::from_secs(600),
    );
    let instance_dir = creance_vm::paths::join(&profile, "qemu/lease-vm");
    let launch_epoch = lock_or_recover(&handle.gate.inner).epoch;
    inject_sample(&handle, us_sample());
    std::thread::sleep(Duration::from_millis(900));
    assert_eq!(lock_or_recover(&handle.gate.evidence).streak, 1);
    GateClient::open(&instance_dir)
        .unwrap()
        .close("F-142 关闸")
        .unwrap();
    reauthorize(&handle, Duration::from_secs(600), "US", "1.2.3.4");
    let reopened_at = lock_or_recover(&handle.gate.inner).lease_started_at;
    inject_sample_launched_under(&handle, launch_epoch, us_sample());
    wait_sample_taken(&handle);
    inject_sample(&handle, us_sample());
    wait_sample_taken(&handle);
    {
        let inner = lock_or_recover(&handle.gate.inner);
        assert_eq!(inner.state, GateState::Open, "{:?}", inner.reason);
        assert_eq!(
            inner.lease_started_at, reopened_at,
            "one stale and one fresh passing sample must not renew"
        );
    }
    let ev = lock_or_recover(&handle.gate.evidence);
    assert_eq!(ev.streak, 1, "only the fresh sample counts");
    assert_eq!(ev.streak_epoch, lock_or_recover(&handle.gate.inner).epoch);
    drop(ev);
    drop(handle);
    remove_profile(&profile);
}

#[test]
fn hard_cap_closes_the_gate_however_many_samples_renew() {
    // F-143 mu5：单次授权硬上限。30 分钟等不起，把上限缩到 2 秒；租期
    // 靠不断注入的通过样本一直续着，所以收闸的只能是硬上限。
    let (profile, config_path) = prepare_profile();
    let handle = open_gate_with_report(&profile, &config_path, "lease-hard-cap", OPEN_LEASE);
    lock_or_recover(&handle.gate.inner).open_max = Duration::from_secs(2);
    assert_eq!(handle.gate.status().max_open_s, 2);
    let first_clock = lock_or_recover(&handle.gate.inner).lease_started_at;
    let started = Instant::now();
    let mut renewed = false;
    let (state, reason) = loop {
        std::thread::sleep(Duration::from_millis(500));
        inject_sample(&handle, us_sample());
        let inner = lock_or_recover(&handle.gate.inner);
        renewed |= inner
            .lease_started_at
            .is_some_and(|t| Some(t) != first_clock);
        if inner.state == GateState::Closed || started.elapsed() > Duration::from_secs(6) {
            break (inner.state.clone(), inner.reason.clone());
        }
    };
    assert!(
        renewed,
        "the lease must have been renewed, or the cap is not what this test measures"
    );
    assert_eq!(
        state,
        GateState::Closed,
        "the one-shot cap must close the gate"
    );
    assert!(reason.contains("硬上限"), "{reason}");
    drop(handle);
    remove_profile(&profile);
}

#[test]
fn stale_failed_sample_is_not_a_failure_of_the_new_authorization() {
    // F-142：上一代迟到的失败样本同样不入判——既不计成本代的采样失败，
    // 也不打断本代的连续计数。
    let (profile, config_path) = prepare_profile();
    let handle = open_gate_with_report(
        &profile,
        &config_path,
        "lease-stale-fail",
        Duration::from_secs(600),
    );
    let instance_dir = creance_vm::paths::join(&profile, "qemu/lease-vm");
    let launch_epoch = lock_or_recover(&handle.gate.inner).epoch;
    GateClient::open(&instance_dir)
        .unwrap()
        .close("F-142 关闸")
        .unwrap();
    reauthorize(&handle, Duration::from_secs(600), "US", "1.2.3.4");
    inject_sample_launched_under(
        &handle,
        launch_epoch,
        Err("closed authorization: upstream jitter".to_owned()),
    );
    wait_sample_taken(&handle);
    inject_sample(&handle, us_sample());
    wait_sample_taken(&handle);
    {
        let inner = lock_or_recover(&handle.gate.inner);
        assert_eq!(inner.state, GateState::Open, "{:?}", inner.reason);
        assert!(
            !inner.counts.contains_key("exit_sample_failed"),
            "a stale failure was booked against the new authorization: {:?}",
            inner.counts
        );
        assert_eq!(
            inner.counts.get("exit_sample_stale"),
            Some(&1),
            "{:?}",
            inner.counts
        );
    }
    assert_eq!(lock_or_recover(&handle.gate.evidence).streak, 1);
    drop(handle);
    remove_profile(&profile);
}

#[test]
fn renewal_source_pins() {
    // 源码钉：续约行必须在 verdict 判定之后、close 之外的 else 分支里——
    // 移到判定之前会让定罪样本也续约（3 号变异的行为测试已覆盖，此钉
    // 防结构漂移）。
    let prod = include_str!("core.rs");
    let snapshot = prod
        .find("let authorized = &inner.recorded;")
        .expect("the authorized snapshot is required");
    let route = prod
        .find("cfg.proxy_revision != authorized.proxy_revision")
        .expect("renewal requires the same applied revision");
    let verdict = prod
        .find("evidence_verdict(authorized,")
        .expect("verdict call (authorized snapshot)");
    assert!(snapshot < route && route < verdict);
    let renew = prod.find("if ev.streak >= 2 {").expect("renewal gate");
    assert!(renew > verdict, "renewal must follow the verdict");
    let close_idx = prod[verdict..renew]
        .find("inner.close(&reason)")
        .expect("close in verdict branch");
    assert!(verdict + close_idx < renew, "close must precede renewal");
}

#[test]
fn evidence_epoch_source_pins() {
    // F-142：证据的代际在发射时随结果一起记下，入判时与当前代际比对；
    // 关闸路径不再碰证据槽——曾经的重打标就是把旧样本洗成新证据的地方。
    let prod = include_str!("core.rs");
    assert_eq!(prod.matches("SampledExit {").count(), 1, "{prod}");
    assert!(
        prod.contains("ev.result = Some(SampledExit { epoch, outcome });"),
        "the landed sample carries its launch epoch"
    );
    assert!(
        prod.contains(".is_none_or(|landed| landed.epoch <= epoch)"),
        "a late sampler of an older authorization must not displace a newer landed sample"
    );
    assert_eq!(
        prod.matches("if sampled.epoch == inner.epoch =>").count(),
        2,
        "the passing arm and the failing arm are both gated on the launch epoch"
    );
    assert!(
        !prod.contains("ev.epoch"),
        "no shared evidence epoch: the slot must not be able to vouch for itself"
    );
    // 发射代际与基线取自同一份授权快照，并且早于在途标记。
    let snapshot = prod
        .find("let (epoch, has_baseline) = {")
        .expect("launch snapshot");
    let launch = prod
        .find("ev.in_flight = Some(epoch);")
        .expect("launch mark");
    assert!(snapshot < launch, "snapshot then launch");
    // 关闸只推进代际。
    let close_with = prod.find("fn close_with(").expect("close_with");
    let close_locked = prod[close_with..].find("fn close_locked").unwrap() + close_with;
    assert!(
        prod[close_with..close_locked].contains("inner.close(reason);")
            && !prod[close_with..close_locked].contains("evidence"),
        "closing must not touch the evidence slot"
    );
    // F-143 mu5：硬上限的比较行钉死，收闸紧随其后，且排在租期检查之前。
    assert_eq!(
        prod.lines()
            .filter(|l| l.trim() == "&& authorized.elapsed() > inner.open_max")
            .count(),
        1
    );
    let cap = prod.find("authorized.elapsed() > inner.open_max").unwrap();
    let cap_close = cap
        + prod[cap..]
            .find("单次授权硬上限")
            .expect("the cap closes the gate");
    let lease_check = prod
        .find("inner.lease_started_at.unwrap_or(opened).elapsed() > lease")
        .unwrap();
    assert!(
        cap < cap_close && cap_close < lease_check,
        "the cap closes the gate before the lease check runs"
    );
}

#[test]
fn watchdog_does_not_fuse_during_checking() {
    // F-102/NC-WDany: a dead core during the Checking window must
    // NOT fuse — Checking has its own lease and fusing it would
    // kill a gate mid-startup. Only Open ticks the counter.
    let (profile, config_path) = prepare_profile();
    let instance_dir = creance_vm::paths::join(&profile, "qemu/check-vm");
    fs::create_dir_all(&instance_dir).unwrap();
    let dead_port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let handle = Gate::start(
        &instance_dir,
        &config_path,
        &profile,
        "fuse-inst-checking",
        dead_port,
    )
    .unwrap();
    {
        let mut inner = lock_or_recover(&handle.gate.inner);
        inner.state = GateState::Checking;
        inner.opened_at = Some(Instant::now());
        inner.lease = Duration::from_secs(600);
    }
    std::thread::sleep(Duration::from_millis(2500));
    let inner = lock_or_recover(&handle.gate.inner);
    assert_eq!(
        inner.state,
        GateState::Checking,
        "dead core during Checking must not fuse"
    );
    drop(inner);
    drop(handle);
    remove_profile(&profile);
}

#[test]
fn untrusted_record_expiry_reaps_the_owned_tunnel_even_after_chmod() {
    use std::os::unix::fs::PermissionsExt;
    let (profile, path) = prepare_profile();
    let dir = lease_vm_dir(&profile);
    fs::create_dir_all(&dir).unwrap();
    let handle = Gate::start(&dir, &path, &profile, "cut-chmod", 17896).unwrap();
    let gate = active_daemon(&profile, &path, &dir).unwrap().unwrap();
    let guest = StallingGuest::new();
    install_guest(&handle, guest.clone());
    gate.begin_check().unwrap();
    let (wire, _) = host_wire_ready(&handle, &dir);
    let record = Path::new(&dir).join("cage-gate.json");
    fs::set_permissions(&record, fs::Permissions::from_mode(0o644)).unwrap();
    lock_or_recover(&handle.gate.inner).lease = Duration::ZERO;
    assert!(gate.status().is_err());
    assert!(active_daemon(&profile, &path, &dir).is_err());
    wait_until(
        || handle.gate.status().state == GateState::Closed,
        3,
        "lease not closed",
    );
    wait_until(
        || !creance_vm::pidfile::process_alive(wire.0.id() as i32),
        3,
        "closed in memory but tunnel still alive",
    );
    assert_eq!(guest.pushes(), 0);
    assert_eq!(
        call_raw(&handle.record, r#"{"action":"check"}"#).unwrap().0,
        "409"
    );
    drop(handle);
    remove_profile(profile);
}

#[test]
fn untrusted_record_does_not_raise_a_bridge_or_preserve_an_own_wire() {
    let (profile, path) = prepare_profile();
    let dir = lease_vm_dir(&profile);
    fs::create_dir_all(&dir).unwrap();
    let handle = Gate::start(&dir, &path, &profile, "cut-binding", 17896).unwrap();
    let guest = StallingGuest::new();
    install_guest(&handle, guest.clone());
    active_daemon(&profile, &path, &dir)
        .unwrap()
        .unwrap()
        .begin_check()
        .unwrap();
    let (wire, _) = host_wire_ready(&handle, &dir);
    let mut damaged = handle.record.clone();
    damaged.config_id.clear();
    fs::write(
        &handle.gate.record_path,
        serde_json::to_vec(&damaged).unwrap(),
    )
    .unwrap();
    wait_until(
        || !creance_vm::pidfile::process_alive(wire.0.id() as i32),
        3,
        "damaged binding kept the wire",
    );
    assert_eq!(handle.gate.status().state, GateState::Closed);
    assert_eq!(guest.pushes(), 0);
    drop(handle);
    remove_profile(profile);
}

#[test]
fn untrusted_record_never_cuts_a_successors_tunnel() {
    use std::os::unix::fs::PermissionsExt;
    let (profile, path) = prepare_profile();
    let dir = lease_vm_dir(&profile);
    fs::create_dir_all(&dir).unwrap();
    let handle = Gate::start(&dir, &path, &profile, "cut-successor", 17896).unwrap();
    let lock = record_lock(&dir).unwrap();
    let (wire, _) = host_wire_ready(&handle, &dir);
    let record = Path::new(&dir).join("cage-gate.json");
    fs::set_permissions(&record, fs::Permissions::from_mode(0o644)).unwrap();
    let mut next = handle.record.clone();
    next.run_id = creance_proxy::token();
    fs::write(&record, serde_json::to_vec(&next).unwrap()).unwrap();
    drop(lock);
    std::thread::sleep(Duration::from_millis(1100));
    assert!(creance_vm::pidfile::process_alive(wire.0.id() as i32));
    drop(handle);
    remove_profile(profile);
}

#[test]
fn watchdog_fused_gate_cuts_the_wire() {
    // F-102/NC-WDnocut: after the fuse closes the gate, the very
    // next tick's closed branch must kill the wire — observable as
    // the tunnel pidfile's process dying, not just state=Closed.
    // A `sleep` child stands in for the tunnel: only `tunnel::stop`
    // (pidfile-owned pid) kills it — `reap_orphans` skips the pid
    // the file owns.
    let (profile, config_path) = prepare_profile();
    let instance_dir = creance_vm::paths::join(&profile, "qemu/cut-vm");
    fs::create_dir_all(&instance_dir).unwrap();
    let dead_port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let mut wire = std::process::Command::new("sleep")
        .arg("300")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let wire_pid = wire.id() as i32;
    creance_vm::pidfile::write(
        &creance_vm::pidfile::proxy_pid_file(&profile, "tunnel.pid"),
        wire_pid,
    )
    .unwrap();
    let handle = Gate::start(
        &instance_dir,
        &config_path,
        &profile,
        "fuse-inst-wire",
        dead_port,
    )
    .unwrap();
    {
        let mut inner = lock_or_recover(&handle.gate.inner);
        inner.state = GateState::Open;
        inner.opened_at = Some(Instant::now());
        inner.lease = Duration::from_secs(600);
    }
    // Whether the wire is dead is read off its pid, not off the handle: the
    // stop reaps the ssh it signalled (F-169), and that reaper may get
    // there first, leaving `try_wait` nothing to wait for.
    let deadline = Instant::now() + Duration::from_secs(6);
    let mut dead = false;
    while Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(100));
        if !creance_vm::pidfile::process_alive(wire_pid) {
            dead = true;
            break;
        }
    }
    assert!(dead, "fused gate must kill the wire process");
    drop(handle);
    // Only a stand-in still alive is killed: a pid that was reaped is
    // nobody's to signal.
    if wire.try_wait().ok().flatten().is_none() && creance_vm::pidfile::process_alive(wire_pid) {
        let _ = wire.kill();
        let _ = wire.wait();
    }
    remove_profile(&profile);
}

/// A guest that takes material and then holds the answer until told to let
/// go: the shape of a guest process that stopped the push's `sh -s`, or of
/// a `systemctl --user` that hangs (F-146).
struct StallingGuest {
    pushes: std::sync::atomic::AtomicU32,
    hold: (std::sync::Mutex<bool>, std::sync::Condvar),
}

impl StallingGuest {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            pushes: Default::default(),
            hold: (std::sync::Mutex::new(true), std::sync::Condvar::new()),
        })
    }

    fn pushes(&self) -> u32 {
        self.pushes.load(Ordering::SeqCst)
    }

    /// Waits until `n` pushes are inside the guest.
    fn wait_inside(&self, n: u32) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while self.pushes() < n {
            assert!(
                Instant::now() < deadline,
                "the watchdog never sent material: {}",
                self.pushes()
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn release(&self) {
        *self.hold.0.lock().unwrap() = false;
        self.hold.1.notify_all();
    }

    fn hold_again(&self) {
        *self.hold.0.lock().unwrap() = true;
    }
}

impl GuestExec for StallingGuest {
    fn probe(&self, _: bool, _: Duration) -> Result<String, String> {
        Ok(ROUTE_LINE.to_owned())
    }

    fn restart_egress_core(&self, _: Duration) -> Result<String, String> {
        Ok(String::new())
    }

    fn push_material(&self, _: &str, budget: Duration) -> Result<String, String> {
        self.pushes.fetch_add(1, Ordering::SeqCst);
        // Bounded by the caller's budget, so a test that dies on an
        // assertion cannot leave this thread behind forever.
        let deadline = Instant::now() + budget;
        let mut held = self.hold.0.lock().unwrap();
        while *held {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err("budget ran out".to_owned());
            }
            let (guard, _) = self.hold.1.wait_timeout(held, left).unwrap();
            held = guard;
        }
        Ok(String::new())
    }
}

#[test]
fn a_held_push_does_not_stop_the_watchdog_from_fusing_and_cutting() {
    // F-146: the watchdog used to send material from its own thread with no
    // deadline — before the fuse and before the cut. A guest that held one
    // push suspended the lease, the hard cap, the fuse and the cut for as
    // long as it liked. The push now waits in a thread of its own: with a
    // push held from the first tick on, the fuse still lands inside its
    // three ticks and the wire is still cut.
    let (profile, config_path) = prepare_profile();
    let instance_dir = creance_vm::paths::join(&profile, "qemu/held-vm");
    fs::create_dir_all(&instance_dir).unwrap();
    let dead_port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    // Owned, so a failed assertion reaps it.
    let wire = OwnedProcess(
        std::process::Command::new("sleep")
            .arg("300")
            .spawn()
            .unwrap(),
    );
    creance_vm::pidfile::write(
        &creance_vm::pidfile::proxy_pid_file(&profile, "tunnel.pid"),
        wire.0.id() as i32,
    )
    .unwrap();
    let handle = Gate::start(
        &instance_dir,
        &config_path,
        &profile,
        "held-inst",
        dead_port,
    )
    .unwrap();
    let guest = StallingGuest::new();
    install_guest(&handle, guest.clone());
    {
        let mut inner = lock_or_recover(&handle.gate.inner);
        inner.state = GateState::Open;
        inner.opened_at = Some(Instant::now());
        inner.lease = Duration::from_secs(600);
    }
    // The first tick sends the control material; the guest takes it and
    // keeps it.
    guest.wait_inside(1);
    let since = Instant::now();
    let deadline = Instant::now() + Duration::from_secs(6);
    let status = loop {
        std::thread::sleep(Duration::from_millis(50));
        let inner = lock_or_recover(&handle.gate.inner);
        if inner.state == GateState::Closed || Instant::now() > deadline {
            break inner.status(&handle.gate.run_id);
        }
    };
    assert_eq!(
        status.state,
        GateState::Closed,
        "the fuse must land while a push is held: {status:?}"
    );
    assert!(status.reason.contains("熔断"), "{status:?}");
    assert!(
        since.elapsed() <= Duration::from_secs(3),
        "the fuse landed late while a push was held: {:?}",
        since.elapsed()
    );
    // Read off the pid, not off the handle: stopping the tunnel reaps what
    // it signalled on a thread of its own, and the handle's `try_wait` then
    // finds no child (ECHILD).
    let wire_pid = wire.0.id() as i32;
    wait_until(
        || !creance_vm::pidfile::process_alive(wire_pid),
        3,
        "the wire must be cut while a push is held",
    );
    guest.release();
    drop(handle);
    drop(wire);
    remove_profile(&profile);
}

#[test]
fn a_push_waits_its_turn_and_the_marker_follows_the_answer() {
    use super::core::PushKind;
    let (profile, config_path) = prepare_profile();
    let instance_dir = creance_vm::paths::join(&profile, "qemu/turn-vm");
    fs::create_dir_all(&instance_dir).unwrap();
    let handle = Gate::start(&instance_dir, &config_path, &profile, "turn-inst", 9).unwrap();
    let guest = StallingGuest::new();
    install_guest(&handle, guest.clone());
    let dir = Path::new(&handle.gate.record_path)
        .parent()
        .unwrap()
        .to_path_buf();
    let control = dir.join(".gate-synced");
    let wire = dir.join(".wire-synced");
    let send = |kind: PushKind, marker: &Path, expected: &str| {
        handle
            .gate
            .push_material(kind, "true".to_owned(), marker, expected.to_owned());
    };
    let settled = |slot: usize| {
        let deadline = Instant::now() + Duration::from_secs(3);
        while handle.gate.push_inflight[slot].load(Ordering::SeqCst) {
            assert!(Instant::now() < deadline, "push {slot} never came back");
            std::thread::sleep(Duration::from_millis(10));
        }
    };

    // The watchdog's own first-tick push is inside the guest and held. A
    // second control push asked for now waits its turn; wire is another
    // kind and goes at once.
    guest.wait_inside(1);
    send(PushKind::Control, &control, "too soon");
    send(PushKind::Wire, &wire, "w1");
    guest.wait_inside(2);
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(
        guest.pushes(),
        2,
        "a second push of a kind must not start while the first is in flight"
    );
    // Nothing has answered: no marker claims the guest holds anything.
    assert!(
        !control.exists() && !wire.exists(),
        "a marker was written before the guest answered"
    );

    guest.release();
    settled(0);
    settled(1);
    let expected = format!("{}:{}", handle.gate.tcp_port, handle.gate.token);
    assert_eq!(fs::read_to_string(&control).unwrap(), expected);
    assert_eq!(fs::read_to_string(&wire).unwrap(), "w1");

    // The turn is free again — and taken by exactly one of two.
    guest.hold_again();
    send(PushKind::Control, &control, "third");
    guest.wait_inside(3);
    send(PushKind::Control, &control, "too soon again");
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(
        guest.pushes(),
        3,
        "the turn was handed to two pushes at once"
    );
    guest.release();
    settled(0);
    assert_eq!(fs::read_to_string(&control).unwrap(), "third");

    // A push the guest refuses leaves the marker alone.
    install_guest(&handle, FakeGuest::always(ROUTE_LINE));
    send(PushKind::Control, &control, "fifth");
    settled(0);
    assert_eq!(
        fs::read_to_string(&control).unwrap(),
        "third",
        "a refused push must not be recorded as taken"
    );
    drop(handle);
    remove_profile(&profile);
}

#[test]
fn a_push_of_a_superseded_daemon_leaves_the_marker_alone() {
    // The marker says "the guest holds THIS daemon's material". A daemon
    // renamed over while its push was in flight must not write that.
    use super::core::PushKind;
    let (profile, config_path) = prepare_profile();
    let instance_dir = creance_vm::paths::join(&profile, "qemu/old-vm");
    fs::create_dir_all(&instance_dir).unwrap();
    let handle = Gate::start(&instance_dir, &config_path, &profile, "old-inst", 9).unwrap();
    let guest = StallingGuest::new();
    install_guest(&handle, guest.clone());
    let control = Path::new(&handle.gate.record_path)
        .parent()
        .unwrap()
        .join(".gate-synced");
    handle.gate.push_material(
        PushKind::Control,
        "true".to_owned(),
        &control,
        "old daemon".to_owned(),
    );
    guest.wait_inside(1);
    // A successor publishes its own record while the push is in flight.
    let record_path = handle.gate.record_path.clone();
    let mut record: GateRecord = serde_json::from_slice(&fs::read(&record_path).unwrap()).unwrap();
    record.run_id = "successor".to_owned();
    fs::write(&record_path, serde_json::to_vec(&record).unwrap()).unwrap();
    guest.release();
    let deadline = Instant::now() + Duration::from_secs(3);
    while handle.gate.push_inflight[0].load(Ordering::SeqCst) {
        assert!(Instant::now() < deadline, "the push never came back");
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(
        !control.exists(),
        "a superseded daemon recorded its material as taken"
    );
    drop(handle);
    remove_profile(&profile);
}

#[test]
fn material_lands_private_and_only_its_own_write_decides() {
    // F-150 / F-156: the shape every push lands in, spelled once. The
    // watchdog and `up` both build their script from here, so what
    // changes it changes both — and this string first.
    let write = control_material(43121, "tok");
    assert_eq!(write, "printf '%s\\n%s\\n' '43121' 'tok'");
    assert_eq!(
        landing_script("", "$HOME/.creance-gate", &write, ":"),
        concat!(
            "umask 077; rm -f \"$HOME/.creance-gate\"",
            " && printf '%s\\n%s\\n' '43121' 'tok' > \"$HOME/.creance-gate\"",
            " && chmod 600 \"$HOME/.creance-gate\"",
            " && [ \"$(cat \"$HOME/.creance-gate\")\" = \"$(printf '%s\\n%s\\n' '43121' 'tok')\" ]",
            " && { :; }"
        )
    );
}

#[test]
fn what_stood_in_the_way_goes_and_the_file_is_private_either_way() {
    // F-164, executed with the real `sh`. `umask 077` is for files that
    // do not exist yet: a file left with a looser mode kept it through
    // every later push. And a FIFO with no reader where the file should
    // go held the write until the push ran out of time (`up` waited 223
    // seconds on a real machine, 2026-12-14). Whatever stands at the path
    // goes first; the file that lands is made 0600 outright.
    use std::os::unix::fs::PermissionsExt as _;
    let home =
        std::env::temp_dir().join(format!("creance-landing-in-the-way-{}", std::process::id()));
    let _ = fs::remove_dir_all(&home);
    fs::create_dir_all(&home).unwrap();
    let guest = LandingGuest { home: home.clone() };
    let file = home.join(".creance-gate");
    let landing = Gate::landing("", "$HOME/.creance-gate", "printf '%s\\n' '43121'", ":");
    let mode = || fs::metadata(&file).unwrap().permissions().mode() & 0o777;

    // A file from an earlier time, readable by its group.
    fs::write(&file, "stale\n").unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();
    guest
        .push_material(&landing, Duration::from_secs(10))
        .unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), "43121\n");
    assert_eq!(mode(), 0o600, "a file that was already there kept its mode");

    // A symlink to another of the user's files: not written through.
    let other = home.join("other");
    fs::write(&other, "keep\n").unwrap();
    fs::remove_file(&file).unwrap();
    std::os::unix::fs::symlink(&other, &file).unwrap();
    guest
        .push_material(&landing, Duration::from_secs(10))
        .unwrap();
    assert_eq!(fs::read_to_string(&other).unwrap(), "keep\n", "followed");
    assert!(file.is_file(), "still a symlink");

    // A FIFO with no reader: gone before the write, not written into. The
    // budget is what a landing that waited on it would have spent.
    fs::remove_file(&file).unwrap();
    assert!(
        std::process::Command::new("/usr/bin/mkfifo")
            .arg(&file)
            .status()
            .unwrap()
            .success()
    );
    let started = Instant::now();
    guest
        .push_material(&landing, Duration::from_secs(5))
        .unwrap();
    assert!(
        started.elapsed() < Duration::from_secs(3),
        "the landing waited on the FIFO: {:?}",
        started.elapsed()
    );
    assert!(file.is_file(), "not a regular file");
    assert_eq!(fs::read_to_string(&file).unwrap(), "43121\n");
    assert_eq!(mode(), 0o600);

    // The reading back is what decides, not the write: material that does
    // not read the same twice does not land (F-150). This write says one
    // thing into an empty file and another into one that has content, so
    // its reading back differs from what it wrote.
    let two_readings = Gate::landing(
        "",
        "$HOME/.creance-gate",
        "if [ -s \"$HOME/.creance-gate\" ]; then echo second; else echo first; fi",
        ":",
    );
    let answer = guest.push_material(&two_readings, Duration::from_secs(10));
    assert!(
        matches!(&answer, Err(e) if e.contains("ended with")),
        "a landing that does not read back the same was taken: {answer:?}"
    );
    let _ = fs::remove_dir_all(&home);
}

/// A guest that really runs what is pushed to it — in a directory of the
/// test's choosing, under the host's `sh`. It stands in for the gap a
/// scripted double hides: whether a script ended well is for the guest to
/// say, and the marker follows that word alone (F-150).
struct LandingGuest {
    home: std::path::PathBuf,
}

impl GuestExec for LandingGuest {
    fn probe(&self, _: bool, _budget: Duration) -> Result<String, String> {
        Err("this guest only takes material".to_owned())
    }

    fn restart_egress_core(&self, _budget: Duration) -> Result<String, String> {
        Err("this guest only takes material".to_owned())
    }

    fn push_material(&self, script: &str, budget: Duration) -> Result<String, String> {
        use std::process::Stdio;
        // Under the session's umask, as in the guest (0002, measured on a
        // real one): whether the file stays the user's alone is then the
        // landing's doing, not the machine's (F-156).
        let mut child = std::process::Command::new("/bin/sh")
            .args(["-c", "umask 002; exec /bin/sh -c \"$1\"", "landing", script])
            .env("HOME", &self.home)
            // No `systemctl` on the host: the forwarder steps are guarded
            // in the script and amount to nothing here.
            .env("PATH", "/usr/bin:/bin")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| e.to_string())?;
        let deadline = Instant::now() + budget;
        loop {
            match child.try_wait() {
                Ok(Some(status)) => {
                    let mut out = String::new();
                    if let Some(mut stdout) = child.stdout.take() {
                        use std::io::Read as _;
                        let _ = stdout.read_to_string(&mut out);
                    }
                    return if status.success() {
                        Ok(out)
                    } else {
                        Err(format!("the script ended with {status}"))
                    };
                }
                Ok(None) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(10));
                }
                Ok(None) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err("out of time".to_owned());
                }
                Err(e) => return Err(e.to_string()),
            }
        }
    }
}

#[test]
fn the_marker_follows_a_push_the_guest_really_took() {
    // F-150. The transport used to report a script as soon as it came
    // back in time, whatever its exit code — and the script exited zero
    // even when its write had failed, because a forwarder restart that
    // tolerates failure came after it. With a guest that runs the script:
    // the marker is written when the material reads back as written and
    // is not when it does not — and the forwarder step, which is what
    // used to decide the exit, stays behind the material: it never fires
    // for a landing that failed.
    use super::core::PushKind;
    let (profile, config_path) = prepare_profile();
    let instance_dir = creance_vm::paths::join(&profile, "qemu/landing-vm");
    fs::create_dir_all(&instance_dir).unwrap();
    let handle = Gate::start(&instance_dir, &config_path, &profile, "landing-inst", 9).unwrap();
    let root = std::env::temp_dir().join(format!("creance-landing-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let home = root.join("home");
    fs::create_dir_all(&home).unwrap();
    install_guest(&handle, Arc::new(LandingGuest { home: home.clone() }));
    // A marker of the test's own — the watchdog writes the real one.
    let marker = root.join("taken");
    let fired = home.join(".creance-vsock");
    let settled = |slot: usize| {
        let deadline = Instant::now() + Duration::from_secs(3);
        while handle.gate.push_inflight[slot].load(Ordering::SeqCst) {
            assert!(Instant::now() < deadline, "push {slot} never came back");
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    // The watchdog's own first-tick push is in flight; let it land.
    settled(0);
    // The forwarder step as the watchdog writes it. It tolerates failure
    // of its own, which is exactly why it may never decide how a push
    // ended; whether it ran is read off the file it touches.
    let restart = "touch \"$HOME/.creance-vsock\"; systemctl --user restart creance-gatewire 2>/dev/null || true";
    let landing = Gate::landing(
        "",
        "$HOME/.creance-gate",
        "printf '%s\\n%s\\n' '43121' 'tok'",
        restart,
    );
    let push = |recorded: &str| {
        let _ = fs::remove_file(&fired);
        handle.gate.push_material(
            PushKind::Control,
            landing.clone(),
            &marker,
            recorded.to_owned(),
        );
        settled(0);
    };

    // Landed: the marker, the material, and the forwarder step behind it.
    push("taken");
    assert_eq!(fs::read_to_string(&marker).unwrap(), "taken");
    assert_eq!(
        fs::read_to_string(home.join(".creance-gate")).unwrap(),
        "43121\ntok\n"
    );
    // And private: the session's umask is 002, which would make the file
    // group-writable; the landing takes care of that (F-156).
    {
        use std::os::unix::fs::PermissionsExt as _;
        assert_eq!(
            fs::metadata(home.join(".creance-gate"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o600,
            "the material is not the session user's alone"
        );
    }
    assert!(
        fired.exists(),
        "the forwarder step did not run behind a landing that worked"
    );

    // The material cannot be written: a directory sits where the file
    // goes. The script prints nothing and comes back at once — it only
    // fails.
    fs::remove_file(home.join(".creance-gate")).unwrap();
    fs::create_dir(home.join(".creance-gate")).unwrap();
    fs::remove_file(&marker).unwrap();
    push("taken again");
    assert!(
        !marker.exists(),
        "a push that could not land was recorded as taken"
    );
    assert!(
        !fired.exists(),
        "the forwarder was fired for material that never landed"
    );

    // A symlink to /dev/null where the file goes: the shape in which a
    // write used to succeed and leave nothing behind. It goes first now
    // (F-164), so the material lands for real — and the marker and the
    // forwarder step rightly say so. That the reading back decides is
    // `what_stood_in_the_way_goes_and_the_file_is_private_either_way`'s
    // last word.
    fs::remove_dir(home.join(".creance-gate")).unwrap();
    std::os::unix::fs::symlink("/dev/null", home.join(".creance-gate")).unwrap();
    push("taken again");
    assert_eq!(
        fs::read_to_string(home.join(".creance-gate")).unwrap(),
        "43121\ntok\n"
    );
    assert_eq!(fs::read_to_string(&marker).unwrap(), "taken again");
    assert!(
        fired.exists(),
        "the forwarder step did not run behind a landing that worked"
    );
    drop(handle);
    let _ = fs::remove_dir_all(&profile);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn the_watchdog_thread_makes_no_guest_call_itself() {
    // F-146. The region from the watchdog's first tick to the next function
    // is the watchdog thread; nothing in it may reach the guest directly.
    let core = include_str!("core.rs");
    let thread_start = core
        .find("std::thread::sleep(Duration::from_millis(500));")
        .unwrap();
    let thread_end = core[thread_start..]
        .find("    pub(super) fn binding_matches(&self)")
        .unwrap()
        + thread_start;
    let thread = &core[thread_start..thread_end];
    assert!(
        !thread.contains("vm::guest_script("),
        "an unbounded guest call is back on the watchdog thread"
    );
    assert_eq!(
        thread.matches(".push_material(").count(),
        3,
        "control material once, wire material on each of its two transports"
    );
    assert!(thread.contains("if !watchdog.binding_matches() {"));
    assert!(thread.contains("watchdog.cut_unverified_wire();"));
    assert_eq!(thread.matches("PushKind::Control").count(), 1);
    assert_eq!(thread.matches("PushKind::Wire").count(), 2);
    // The push itself: off this thread, bounded, one of a kind at a time,
    // and the marker only for the owner's taken material.
    let push = &core[..thread_start];
    assert!(push.contains("self.push_inflight[slot].swap(true, Ordering::AcqRel)"));
    assert!(
        push.contains(
            "guest.push_material(&script, PUSH_BUDGET).is_ok() && gate.binding_matches()"
        )
    );
    assert!(push.contains("gate.push_inflight[slot].store(false, Ordering::Release);"));
    let push_start = push.find("pub(super) fn push_material(").unwrap();
    let push_end = push[push_start..].find("\n    }\n").unwrap() + push_start;
    let push = &push[push_start..push_end];
    assert!(
        push.contains("std::thread::spawn(move ||"),
        "the push must run in a thread of its own"
    );
    assert_eq!(
        push.matches("std::fs::write(&marker").count(),
        1,
        "the marker is written in exactly one place"
    );
}

#[test]
fn watchdog_fuse_source_pins() {
    // F-102: textual pins on the watchdog loop's own region —
    // behavioural tests cover the endpoints, these pin the
    // semantics in between that a mutation preserves: the 250ms
    // sample timeout (a 30s timeout starves every tick), the >=3
    // threshold, BOTH counter resets (on success and after fusing),
    // Open-only counting, and the closed branch cutting the wire.
    // gate.rs was split into gate/{mod,core,daemon,client}.rs —
    // the prod region is the concatenation of all four (no test
    // module lives in any of them).
    let prod = concat!(
        include_str!("mod.rs"),
        include_str!("plugin.rs"),
        include_str!("core.rs"),
        include_str!("daemon.rs"),
        include_str!("client.rs"),
        include_str!("vsock.rs")
    );
    // Global prod-region counts: pinning the loop's region by brace
    // matching is brittle, and a duplicated counter elsewhere is a
    // finding anyway — the whole prod file is the honest region.
    // F-110: needles are shape-exact — `from_millis(250),` carries
    // the trailing comma so a `.max(...)` chain breaks it; the
    // threshold line is asserted verbatim so `&& is_multiple_of(4)`
    // fails; shadow declarations (`let _core_down_ticks`) and
    // rebinds are banned so a reset can't become a dead write.
    assert_eq!(prod.matches("from_millis(250),").count(), 1);
    assert_eq!(
        prod.lines()
            .filter(|l| l.trim() == "if core_down_ticks >= 3 {")
            .count(),
        1
    );
    assert_eq!(prod.matches("core_down_ticks += 1").count(), 1);
    assert!(!prod.contains("let _core_down_ticks"), "shadowed reset");
    assert_eq!(
        prod.matches("let mut core_down_ticks").count(),
        1,
        "the counter is declared exactly once"
    );
    // F-116: bare-name count — decl(1) + increment(1) + threshold(1)
    // + two resets(2) = 5. A `grace` counter or a second increment
    // site bumps it; a renamed counter breaks the decl/inc/threshold
    // pins anyway.
    assert_eq!(prod.matches("core_down_ticks").count(), 5, "{prod}");
    assert!(!prod.contains("grace"), "a grace counter softens the fuse");
    // The 500ms sampling period: exactly two `from_millis(500)` in
    // prod — the watchdog tick and the record-replace loop. A third
    // (a widened tick) bumps the count. F-122: the sleep lines are
    // verbatim — `from_millis(500) + from_millis(300)` keeps the
    // literal but widens the period, so the WHOLE trimmed line is
    // pinned; same for the increment (`+= 1 - u32::from(take(&w))`
    // keeps the `+= 1` substring while softening the fuse).
    assert_eq!(prod.matches("from_millis(500)").count(), 2, "{prod}");
    assert_eq!(
        prod.lines()
            .filter(|l| l.trim() == "std::thread::sleep(Duration::from_millis(500));")
            .count(),
        2,
        "tick + record-replace sleep lines are verbatim"
    );
    assert_eq!(
        prod.lines()
            .filter(|l| l.trim() == "core_down_ticks += 1;")
            .count(),
        1,
        "the increment line is verbatim — arithmetic suffixes are refused"
    );
    // F-122: the fuse region (counter decl → the `>= 3` block's
    // second reset) may hold no new mutable state and no `bool` —
    // but a `let mut warm = true;` declared just BEFORE the counter
    // lands outside the region, so the writable-state helpers are
    // pinned prod-wide instead: counts of `let mut`, `= true;` and
    // `= false;` are exact, and `mem::take`/`u32::from` do not exist in
    // prod at all. Any warmup flag — wherever it's declared —
    // bumps one of those counts.
    let fuse_start = prod.find("let mut core_down_ticks").unwrap();
    let fuse_end = prod.rfind("core_down_ticks = 0;").unwrap();
    let fuse = &prod[fuse_start..fuse_end];
    // 6 = the three tick counters + the fuse-region temporaries; `let mut cb`
    // is the control-bridge lock guard, not fuse state. The old 4th tick
    // counter (evidence_ticks) moved into EvidenceState.ticks.
    assert_eq!(fuse.matches("let mut").count(), 6, "{fuse}");
    assert!(
        !fuse.contains("bool"),
        "fuse softener in watchdog region: bool"
    );
    // 30: unchanged from before the lease work — the old evidence_ticks
    // counter was removed from the watchdog region, but `close_locked`
    // added one `let mut inner`. 31 since F-142: the sampler thread holds
    // the slot (`let mut ev`) so a landed result is stored under its launch
    // epoch, and only when it does not displace a newer one. 34 since
    // F-144: the guest probe's tick takes the probe lock (`let mut probe`),
    // counts a judged verdict (`let mut inner`), and its thread lands the
    // answer under the same lock (`let mut probe`); all sit after the fuse
    // and hold no fuse state.
    // The bound startup adds one child polled until publication and one
    // size-limited record buffer. Neither belongs to the watchdog.
    assert_eq!(
        include_str!("daemon.rs")
            .matches("let mut child = loop {")
            .count(),
        1
    );
    assert_eq!(
        include_str!("client.rs")
            .matches("let mut bytes = Vec::new();")
            .count(),
        1
    );
    assert_eq!(prod.matches("let mut").count(), 36, "{prod}");
    // splice 的 dead 旗占两枚 `= true;`（F-R33-1/3 修复）——原 3 + 2。
    // 在途标记自 F-142 起是 `Some(epoch)`，不再占一枚：原 5 → 4。
    assert_eq!(prod.matches("= true;").count(), 4, "{prod}");
    // `let mut dead = false;` 占一枚（F-R33-1/3）；close_with 不再复位
    // 证据槽（F-142：证据按代际失效，不靠清空），巡检节拍里的在途标记
    // 也成了 `Option<u64>`——原 5 枚里属于 core.rs 的两枚随之消失。
    assert_eq!(prod.matches("= false;").count(), 3, "{prod}");
    for needle in ["mem::take", "u32::from"] {
        assert!(!prod.contains(needle), "fuse softener in prod: {needle}");
    }
    assert_eq!(
        prod.matches("core_down_ticks = 0;").count(),
        2,
        "success reset + post-fuse reset both required (the `= 0u32;` declaration doesn't match)"
    );
    // F-R33-1/3: splice EOF/write-death must reach the OUTER loop —
    // a break that only exits the fds loop leaves one permanently
    // spinning thread per finished connection (EOF fds are forever
    // poll-ready). The dead-flag shape is the pin's whole point.
    assert_eq!(
        prod.matches("dead = true;").count(),
        2,
        "EOF arm + write-death arm must both raise the dead flag"
    );
    assert_eq!(
        prod.matches("if dead {").count(),
        2,
        "dead flag must break both the fds loop and the outer loop"
    );
    // F-R33-2: the accept loop never closes the listener; stop() owns
    // the close exactly once behind the -1 sentinel — a second stop
    // must never shutdown() a reused fd number.
    assert!(
        prod.contains("self.listener_fd = -1;"),
        "listener close must be sentinel-guarded"
    );
    assert!(
        prod.matches("if self.listener_fd >= 0 {").count() >= 2,
        "shutdown and close both behind the sentinel"
    );
    assert!(prod.contains("let open = inner.state == GateState::Open"));
    // `let core_up = !open || probe` — the `||` sits on the next
    // line after fmt, so the needle stops at `!open`. Both shapes
    // matter: `!open` exempts non-Open states from sampling, the
    // connect probe is the only other input.
    assert!(prod.contains("let core_up = !open"));
    assert_eq!(
        prod.matches("tunnel::stop(&watchdog.profile_dir)").count(),
        2,
        "closed-branch cut + fallback retirement when the bridge takes over"
    );
    // The wire's own repair (F-159) is the one outright stop, and the only
    // way a repair touches a host process.
    assert_eq!(
        prod.matches("tunnel::stop_now(&watchdog.profile_dir)")
            .count(),
        1,
        "the tunnel is raised again by stopping it outright, once"
    );
    // The vsock dataplane keeps ssh -R as its recorded fallback plus
    // the legacy-instance path — two ensure legs, one owner.
    assert_eq!(
        prod.matches("tunnel::ensure(").count(),
        2,
        "vsock fallback + legacy ensure legs"
    );
    assert!(prod.contains("代理核心不可达，自动熔断"));
    // Exit-evidence sampling (0.6.6 second half): the sampler must stay
    // out of the fuse path — a detached thread writes the result slot,
    // the tick only reads it, and conviction rides `evidence_verdict`
    // (country drift) alone.
    assert!(
        prod.contains("ev.ticks = ev.ticks.saturating_add(1)"),
        "evidence tick counter (in EvidenceState)"
    );
    assert!(
        prod.contains("ev.ticks >= EVIDENCE_EVERY_TICKS"),
        "15s sampling interval"
    );
    // F-142 / F-143：发射条件整行钉死——到点、本代没有在途采样、有基线，
    // 三者缺一不可（`has_baseline` 曾只靠"文本在场"钉，被局部变量骗过）。
    assert_eq!(
        prod.lines()
            .filter(|l| l.trim() == "&& ev.in_flight != Some(epoch)")
            .count(),
        1,
        "a sampler in flight from ANOTHER epoch must not block this one"
    );
    assert!(
        prod.contains("\n                        && has_baseline\n                    {\n"),
        "baseline gate is the last conjunct of the launch condition: {prod}"
    );
    assert_eq!(
        prod.lines()
            .filter(|l| l.trim() == "ev.in_flight = Some(epoch);")
            .count(),
        1,
        "the in-flight mark records the launch epoch"
    );
    assert!(
        prod.contains("creance_net::trace::sample_pair("),
        "samples through the shared trace path"
    );
    assert!(prod.contains("exit_ip_drift"), "IP-only drift is counted");
    assert!(
        prod.contains("exit_corrob_lost"),
        "lost corroboration against a yes-baseline is counted, never convicted"
    );
    assert_eq!(
        prod.lines()
            .filter(|l| l.trim() == r#"if base_corrob == "yes" && !corroborated {"#)
            .count(),
        1,
        "the corroboration guard is verbatim — `if false` softening fails (M14)"
    );
    assert!(
        prod.contains("exit_sample_failed"),
        "failed samples are counted, not convicted"
    );
    assert!(
        prod.contains("has_baseline"),
        "baseline gate before sampling"
    );
    // The verdict lives in mod.rs: country comparison against the
    // grant-time `exit_country` check — an IP-only rule would fuse on
    // legitimate relay rotation, a missing baseline must not guess.
    assert!(prod.contains("fn evidence_verdict("));
    assert!(prod.contains("checks.get(\"exit_country\")"));
    // A–F own-wire orchestration — every mutation below survived the
    // suite before these pins (M1/M3/M8/M9, mutation-verified).
    assert!(
        prod.contains("} else if watchdog.hw_cid != 0 {"),
        "vsock routing leg verbatim — inverting it silently demotes vsock instances"
    );
    assert_eq!(
        prod.matches("VsockBridge::start(").count(),
        2,
        "data wire + control plane, one start site each"
    );
    assert_eq!(
        prod.matches("lock_or_recover(&watchdog.vbridge).take();")
            .count(),
        2,
        "the closed branch drops the bridge — the wire must die with the gate — and so does the path's own repair in the vsock form (F-171)"
    );
    assert!(prod.contains(".wire-synced"), "wire push marker exists");
    assert!(prod.contains(".gate-synced"), "F resync marker exists");
    assert_eq!(
        prod.lines()
            .filter(|l| l.trim() == "if !synced && wire_sync_ticks >= 20 {")
            .count(),
        2,
        "wire push throttle verbatim — vsock 桥路与 ssh -R fallback 路各一份\
         （0.9.4：出口核心的 PORT+AUTH 材料两种传输都需要，区别在于\
         fallback 不 restart forwarder 避免 F-A1 端口争用）"
    );
    assert_eq!(
        prod.lines()
            .filter(|l| l.trim() == "if !synced && gate_sync_ticks >= 20 {")
            .count(),
        1,
        "gate resync throttle verbatim"
    );
    assert_eq!(
        prod.matches("let mut gate_sync_ticks = 19u32").count(),
        1,
        "gate material first push is due on tick one, retries stay throttled"
    );
    assert_eq!(
        prod.matches("let mut wire_sync_ticks = 19u32").count(),
        1,
        "wire material first push is due on tick one, retries stay throttled"
    );
    assert!(
        prod.contains("systemctl --user restart creance-wire"),
        "wire env push reactivates the guest forwarder"
    );
    assert!(
        prod.contains("if bridge_active {"),
        "wire push only when the bridge serves — the ssh -R fallback owns the port (F-A1)"
    );
    // Control-plane over vsock (host-channel hygiene): the leg must
    // exist and the pushed material must reactivate the guest-side
    // forwarder, or the plugin channel silently falls back to a
    // permanent ssh -R in the host's ps.
    assert_eq!(
        prod.lines()
            .filter(|l| l.trim() == "let cbridged = if watchdog.hw_cid != 0 {")
            .count(),
        1,
        "control-plane vsock leg verbatim"
    );
    assert_eq!(
        prod.lines()
            .filter(|l| l.trim() == "let restart = if cbridged {")
            .count(),
        1,
        "forwarder restart is conditional on the bridge serving (F-A1 control-wire shape)"
    );
    assert!(
        prod.contains("restart creance-gatewire"),
        "gate-sync push reactivates the control forwarder"
    );
    // M-A4: the daemon also pushes the ~/.creance-vsock marker the
    // gatewire unit's second ConditionPathExists arms on — vsock path
    // only — and sweeps it on the fallback write (a stale marker would
    // let systemd fire the socat port-fight the restart guard cannot
    // reach). The needles carry the source's own escaped-quote spelling —
    // one `touch` arm (cbridged) and one `rm -f` arm (fallback).
    assert!(
        prod.contains("touch \\\"$HOME/.creance-vsock"),
        "vsock path must plant the gatewire arming marker"
    );
    assert!(
        prod.contains("rm -f \\\"$HOME/.creance-vsock"),
        "fallback must sweep a stale arming marker"
    );
    assert!(
        prod.contains("stop creance-gatewire"),
        "fallback must stop a stale-marker-fired forwarder"
    );
    assert!(
        prod.contains("lock_or_recover(&watchdog.cbridge)"),
        "control bridge state is tracked"
    );
    assert_eq!(
        prod.matches("tunnel::ensure_named(").count(),
        2,
        "control fallback + legacy ensure legs — dropping the fallback leaves no-vsock hosts dead (M16)"
    );
    // F-A2: a finished guest connection must never stop the bridge —
    // `stop.store` exists exactly once in prod (VsockBridge::stop),
    // never inside splice. Mutation-verified: reintroducing a store
    // in the read/write error arms turns this red.
    assert_eq!(
        prod.matches("stop.store").count(),
        1,
        "only VsockBridge::stop may set the shared stop flag"
    );
}

fn call_raw(record: &GateRecord, body: &str) -> Result<(String, serde_json::Value), String> {
    use std::io::{Read, Write};
    use std::os::unix::net::UnixStream;
    let mut stream = UnixStream::connect(&record.socket).map_err(|e| e.to_string())?;
    let request = format!(
        "POST /control HTTP/1.1\r\nHost: gate\r\nAuthorization: Bearer {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        record.token,
        body.len(),
        body
    );
    stream
        .write_all(request.as_bytes())
        .map_err(|e| e.to_string())?;
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).map_err(|e| e.to_string())?;
    let split = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or("bad response")?;
    let status = String::from_utf8_lossy(&raw[..split])
        .lines()
        .next()
        .unwrap()
        .split_whitespace()
        .nth(1)
        .unwrap_or_default()
        .to_owned();
    let value: serde_json::Value =
        serde_json::from_slice(&raw[split + 4..]).map_err(|e| e.to_string())?;
    Ok((status, value))
}

// ---- plugin protocol (micro gate-open) ----

fn plugin_profile(tag: &str) -> String {
    let dir = std::env::temp_dir().join(format!(
        "creance-plugin-test-{}-{}",
        creance_vm::token(),
        tag
    ));
    creance_vm::private::ensure_private_dir(dir.to_str().unwrap()).unwrap();
    dir.to_string_lossy().into_owned()
}

#[test]
fn plugin_call_allowlist_and_args() {
    let profile = plugin_profile("allow");
    std::fs::write(
        creance_vm::paths::join(&profile, "plugins.json"),
        r#"[{"name":"say-hi","argv":["/bin/echo","hello"],"approval":false,"allow_args":true},
            {"name":"no-args","argv":["/bin/echo","fixed"],"approval":false,"allow_args":false},
            {"name":"needs-ok","argv":["/bin/echo","ok"],"approval":true}]"#,
    )
    .unwrap();
    // Registered + allowed args → runs.
    let v = super::plugin::call(&profile, false, "say-hi", &["world".to_owned()]).unwrap();
    assert_eq!(v["exit"], 0);
    assert_eq!(v["stdout"], "hello world\n");
    // Unlisted name refused.
    assert!(super::plugin::call(&profile, false, "rm-rf", &[]).is_err());
    // Args on a non-arg plugin refused.
    assert!(super::plugin::call(&profile, false, "no-args", &["x".to_owned()]).is_err());
    // Approval-flagged plugin refuses when the channel is off.
    assert!(super::plugin::call(&profile, false, "needs-ok", &[]).is_err());
    // With channel on but no grant → refused; with a valid grant → runs.
    assert!(super::plugin::call(&profile, true, "needs-ok", &[]).is_err());
    let key = hex::encode(sha2::Sha256::digest(b"plugin-needs-ok"));
    let grants = format!("{profile}/.approvals");
    creance_vm::private::ensure_private_dir(&grants).unwrap();
    let expiry = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs()
        + 600;
    let grant = std::path::Path::new(&grants).join(&key[..16]);
    creance_vm::private::write_new_file(&grant, expiry.to_string().as_bytes()).unwrap();
    let v = super::plugin::call(&profile, true, "needs-ok", &[]).unwrap();
    assert_eq!(v["exit"], 0);
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&grant, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert!(super::plugin::call(&profile, true, "needs-ok", &[]).is_err());
    std::fs::set_permissions(&grant, std::fs::Permissions::from_mode(0o600)).unwrap();
    std::fs::write(&grant, u64::MAX.to_string()).unwrap();
    assert!(super::plugin::call(&profile, true, "needs-ok", &[]).is_err());
    std::fs::write(&grant, expiry.to_string()).unwrap();
    let sibling = grant.with_extension("original");
    std::fs::rename(&grant, &sibling).unwrap();
    std::os::unix::fs::symlink(&sibling, &grant).unwrap();
    assert!(super::plugin::call(&profile, true, "needs-ok", &[]).is_err());
    std::fs::remove_dir_all(profile).unwrap();
}

#[test]
fn plugin_call_rejects_bad_registry() {
    let profile = plugin_profile("bad");
    // Missing registry file.
    assert!(super::plugin::call(&profile, false, "x", &[]).is_err());
    // Relative argv[0] refused.
    std::fs::write(
        creance_vm::paths::join(&profile, "plugins.json"),
        r#"[{"name":"bad","argv":["echo","hi"]}]"#,
    )
    .unwrap();
    assert!(super::plugin::call(&profile, false, "bad", &[]).is_err());
    std::fs::remove_dir_all(profile).unwrap();
}

#[test]
fn evidence_verdict_convicts_country_drift_only() {
    let report = |country: &str, ip: &str| SafetyReport {
        report_id: "r".to_owned(),
        run_id: "g".to_owned(),
        created_at: 1,
        checks: [
            ("exit_country".to_owned(), country.to_owned()),
            ("exit_ip".to_owned(), ip.to_owned()),
        ]
        .into_iter()
        .collect(),
    };
    let sample = |country: &str, ip: &str| creance_net::trace::ExitSample {
        ip: ip.to_owned(),
        country: country.to_owned(),
    };
    // Country change convicts.
    let v = super::evidence_verdict(
        &test_config(),
        Some(&report("US", "1.2.3.4")),
        &sample("DE", "5.6.7.8"),
    );
    assert!(v.unwrap().contains("US → DE"));
    // Same country, same IP: clean.
    assert!(
        super::evidence_verdict(
            &test_config(),
            Some(&report("US", "1.2.3.4")),
            &sample("US", "1.2.3.4")
        )
        .is_none()
    );
    // Same country, different IP: no conviction (relay pools rotate).
    assert!(
        super::evidence_verdict(
            &test_config(),
            Some(&report("US", "1.2.3.4")),
            &sample("US", "9.9.9.9")
        )
        .is_none()
    );
    // No baseline → no verdict (old reports skip sampling).
    let bare = SafetyReport {
        report_id: "r".to_owned(),
        run_id: "g".to_owned(),
        created_at: 1,
        checks: Default::default(),
    };
    assert!(
        super::evidence_verdict(&test_config(), Some(&bare), &sample("CN", "1.1.1.1")).is_none()
    );
    assert!(super::evidence_verdict(&test_config(), None, &sample("CN", "1.1.1.1")).is_none());
}

// ---- F-R33 regression tests: splice EOF/death behavior ----
// Linux-only: `vsock::splice` does not exist in the non-Linux stub
// (same class as the 0.7.22 gateprobe break — a shared test target
// dies on macOS if it names a cfg'd-out path).

#[cfg(target_os = "linux")]
use super::vsock::splice;
#[cfg(target_os = "linux")]
use std::sync::Arc as StdArc;
#[cfg(target_os = "linux")]
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering as AtomicOrdering};

#[cfg(target_os = "linux")]
#[allow(unsafe_code)]
fn splice_test_pair() -> (i32, i32) {
    let mut fds = [0i32; 2];
    let rc = unsafe { libc::socketpair(libc::AF_UNIX, libc::SOCK_STREAM, 0, fds.as_mut_ptr()) };
    assert_eq!(rc, 0);
    (fds[0], fds[1])
}

/// F-R33-1 regression: a splice whose peer closes must EXIT — not
/// spin on the forever-poll-ready EOF fd.
#[cfg(target_os = "linux")]
#[test]
#[allow(unsafe_code)]
fn splice_exits_when_peer_eof() {
    let (a, b) = splice_test_pair();
    let stop = StdArc::new(AtomicBool::new(false));
    let flag = stop.clone();
    let done = StdArc::new(AtomicUsize::new(0));
    let done2 = done.clone();
    let h = std::thread::spawn(move || {
        splice(a, b, flag);
        done2.fetch_add(1, AtomicOrdering::SeqCst);
    });
    // EOF on both ends: shutdown the splice's own fds
    unsafe {
        libc::shutdown(a, libc::SHUT_RDWR);
        libc::shutdown(b, libc::SHUT_RDWR);
    }
    let start = std::time::Instant::now();
    while done.load(AtomicOrdering::SeqCst) == 0
        && start.elapsed() < std::time::Duration::from_secs(3)
    {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert_eq!(
        done.load(AtomicOrdering::SeqCst),
        1,
        "splice must exit on EOF — a spinning remnant is the F-R33-1 bug"
    );
    stop.store(true, AtomicOrdering::SeqCst);
    let _ = h.join();
}

/// Data integrity: bytes written into one end arrive at the other.
#[cfg(target_os = "linux")]
#[test]
#[allow(unsafe_code)]
fn splice_copies_bidirectionally() {
    let (a, z) = splice_test_pair();
    let (b, y) = splice_test_pair();
    let stop = StdArc::new(AtomicBool::new(false));
    let flag = stop.clone();
    let h = std::thread::spawn(move || splice(a, b, flag));
    let msg = b"hello-splice";
    let w = unsafe { libc::write(z, msg.as_ptr() as *const libc::c_void, msg.len()) };
    assert_eq!(w, msg.len() as isize);
    let mut buf = [0u8; 64];
    let mut got = 0isize;
    for _ in 0..50 {
        got = unsafe { libc::read(y, buf.as_mut_ptr() as *mut libc::c_void, buf.len()) };
        if got > 0 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(got > 0, "splice must forward bytes");
    assert_eq!(&buf[..got as usize], msg);
    stop.store(true, AtomicOrdering::SeqCst);
    let _ = h.join();
    unsafe {
        libc::close(z);
        libc::close(y);
    }
}

#[test]
fn status_exposes_wall_open_time_and_lease_remaining() {
    let mut inner = GateInner {
        state: GateState::Open,
        reason: String::new(),
        epoch: 0,
        opened_at: Some(Instant::now() - Duration::from_secs(5)),
        lease_started_at: Some(Instant::now() - Duration::from_secs(5)),
        lease: Duration::from_secs(60),
        authorized_at: Some(Instant::now()),
        open_max: OPEN_MAX,
        report: None,
        check_id: String::new(),
        counts: std::collections::BTreeMap::new(),
        recorded: test_config(),
    };
    let status = inner.status("run");
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    assert!(status.opened_at > 0 && status.opened_at <= now);
    assert!(
        (50..=60).contains(&status.lease_remaining_s),
        "lease remaining must count down: {status:?}"
    );
    inner.lease = Duration::from_secs(3600);
    inner.lease_started_at = Some(Instant::now());
    inner.authorized_at = Some(Instant::now() - (OPEN_MAX - Duration::from_secs(10)));
    let capped = inner.status("run").lease_remaining_s;
    assert!(capped <= 10, "hard authorization cap must win: {capped}");
    inner.close("test");
    let closed = inner.status("run");
    assert_eq!(closed.opened_at, 0);
    assert_eq!(closed.lease_remaining_s, 0);
}

#[test]
fn a_closed_gate_is_not_closed_again_and_a_snapshot_never_answers_for_another_authorization() {
    // F-168. Threads on several sides close the gate — the watchdog on its
    // lease, its fuse and its repairs, a serve thread on the owner's word —
    // and each believes it is first. A second close used to advance the
    // epoch again, count again, and overwrite the reason with one that did
    // not close the gate. And a snapshot the watchdog took while one
    // authorization was open must be worth nothing once another is.
    let mut inner = GateInner {
        state: GateState::Open,
        reason: String::new(),
        epoch: 7,
        opened_at: Some(Instant::now()),
        lease_started_at: Some(Instant::now()),
        lease: Duration::from_secs(60),
        authorized_at: Some(Instant::now()),
        open_max: OPEN_MAX,
        report: None,
        check_id: String::new(),
        counts: std::collections::BTreeMap::new(),
        recorded: test_config(),
    };
    assert!(inner.open_under(7), "the authorization that is open");
    assert!(
        !inner.open_under(8),
        "a snapshot of the authorization after the open one"
    );
    inner.close("the lease ran out");
    assert_eq!(inner.epoch, 8);
    assert_eq!(inner.counts.get("closed"), Some(&1));
    assert!(!inner.open_under(7) && !inner.open_under(8));

    // The watchdog's give-up, arriving after the owner's close: nothing.
    inner.close(WIRE_GIVE_UP);
    assert_eq!(inner.epoch, 8, "one close, one authorization later");
    assert_eq!(inner.reason, "the lease ran out");
    assert_eq!(inner.counts.get("closed"), Some(&1));

    // A check window is not an open authorization either.
    inner.state = GateState::Checking;
    inner.epoch = 8;
    assert!(!inner.open_under(8));
}

// ---------------------------------------------------------------------------
// 客体侧通路确认（F-144）。宿主的三件事实（材料标记、隧道 pidfile、核心
// 监听）在环境重启后可以全部为真，而客体的出口路由已经不在。所以「就绪」
// 必须由客体自己说；客体报告路由缺失时，从客体会话用户自己的身份重起
// 出口核心。wire 只影响呈现与自愈，不参与授权——每条测试都盯住这一点。
// ---------------------------------------------------------------------------

/// 测试用的替身：按脚本应答探测，并记下被要求做了什么。应答是纯函数，
/// 探测之间互不排队：一次探测"睡着"时别的探测照常落地，这才是真实客体
/// 的样子。替身若串行应答，迟到的旧探测会和下一次探测前后脚落地、被它
/// 顶掉，永远轮不到被评判——这样的测试抓不住"旧代际被当成当前代际"的
/// 变异（F-144 变异验证里的 w3/w4 就是这么漏过去的）。
/// `healing()` 模拟「核心重起之后路由回来了」。
type Answer = Arc<dyn Fn(u32) -> Result<&'static str, &'static str> + Send + Sync>;

struct FakeGuest {
    answer: Answer,
    heal_after_restart: bool,
    /// Says it took whatever material is pushed, the way a guest that is
    /// there does — so the watchdog's marker comes back and probes go on.
    takes_material: bool,
    /// A squeezed path (F-170): an ordinary probe cannot get through it
    /// and says the path is down; the long one can, and says it is slow.
    /// A property of the path, so it is the double's — not the answer's.
    squeezed: std::sync::atomic::AtomicBool,
    probes: std::sync::atomic::AtomicU32,
    /// Of those, the ones sent in the confirming form (F-170).
    confirms: std::sync::atomic::AtomicU32,
    restarts: std::sync::atomic::AtomicU32,
}

impl FakeGuest {
    fn new(
        answer: impl Fn(u32) -> Result<&'static str, &'static str> + Send + Sync + 'static,
    ) -> Arc<Self> {
        Arc::new(FakeGuest {
            answer: Arc::new(answer),
            heal_after_restart: false,
            takes_material: false,
            squeezed: Default::default(),
            probes: Default::default(),
            confirms: Default::default(),
            restarts: Default::default(),
        })
    }

    fn always(line: &'static str) -> Arc<Self> {
        Self::new(move |_| Ok(line))
    }

    fn healing(mut self: Arc<Self>) -> Arc<Self> {
        Arc::get_mut(&mut self)
            .expect("not shared yet")
            .heal_after_restart = true;
        self
    }

    fn taking_material(mut self: Arc<Self>) -> Arc<Self> {
        Arc::get_mut(&mut self)
            .expect("not shared yet")
            .takes_material = true;
        self
    }

    fn squeezed(mut self: Arc<Self>) -> Arc<Self> {
        Arc::get_mut(&mut self)
            .expect("not shared yet")
            .squeezed
            .store(true, Ordering::SeqCst);
        self
    }

    /// The path is squeezed no longer.
    fn unsqueeze(&self) {
        self.squeezed.store(false, Ordering::SeqCst);
    }

    fn probes(&self) -> u32 {
        self.probes.load(Ordering::SeqCst)
    }

    fn confirms(&self) -> u32 {
        self.confirms.load(Ordering::SeqCst)
    }

    fn restarts(&self) -> u32 {
        self.restarts.load(Ordering::SeqCst)
    }
}

impl GuestExec for FakeGuest {
    fn probe(&self, confirming: bool, _: Duration) -> Result<String, String> {
        let n = self.probes.fetch_add(1, Ordering::SeqCst) + 1;
        if confirming {
            self.confirms.fetch_add(1, Ordering::SeqCst);
        }
        if self.squeezed.load(Ordering::SeqCst) {
            return Ok(if confirming { SLOW_LINE } else { COREDOWN_LINE }.to_owned());
        }
        if self.heal_after_restart && self.restarts() > 0 {
            return Ok("creance-wire-probe v1 route".to_owned());
        }
        (self.answer)(n).map(str::to_owned).map_err(str::to_owned)
    }

    fn restart_egress_core(&self, _: Duration) -> Result<String, String> {
        self.restarts.fetch_add(1, Ordering::SeqCst);
        Ok(String::new())
    }

    // No guest here, so material pushes fail as they did before they could
    // be scripted: the synced markers stay whatever the test wrote — unless
    // the test asked for one that takes material.
    fn push_material(&self, _: &str, _: Duration) -> Result<String, String> {
        if !self.takes_material {
            return Err("no guest".to_owned());
        }
        std::thread::sleep(Duration::from_millis(50));
        Ok(String::new())
    }
}

const ROUTE_LINE: &str = "creance-wire-probe v1 route";
const NOROUTE_LINE: &str = "creance-wire-probe v1 noroute";
const COREDOWN_LINE: &str = "creance-wire-probe v1 coredown";
const NOTUNNEL_LINE: &str = "creance-wire-probe v1 notunnel";
const NOMATERIAL_LINE: &str = "creance-wire-probe v1 nomaterial";
const SLOW_LINE: &str = "creance-wire-probe v1 slow";

/// A process that is killed and reaped when the guard drops, so a failed
/// assertion does not leak it.
struct OwnedProcess(std::process::Child);

impl Drop for OwnedProcess {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn lease_vm_dir(profile: &str) -> String {
    creance_vm::paths::join(profile, "qemu/lease-vm")
}

/// Makes the host's own facts true: the synced-material marker and an
/// alive tunnel pid.
fn host_wire_ready(handle: &GateHandle, instance_dir: &str) -> (OwnedProcess, String) {
    let port = handle.gate.proxy_port;
    fs::write(
        creance_vm::paths::join(instance_dir, ".wire-synced"),
        format!("PORT={port}\nMIGRATE-v1"),
    )
    .unwrap();
    let child = std::process::Command::new("tail")
        .args(["-f", "/dev/null"])
        .spawn()
        .unwrap();
    let pid_file = creance_vm::pidfile::proxy_pid_file(&handle.gate.profile_dir, "tunnel.pid");
    creance_vm::pidfile::write(&pid_file, child.id() as i32).unwrap();
    (OwnedProcess(child), pid_file)
}

fn install_guest(handle: &GateHandle, guest: Arc<dyn GuestExec>) {
    *lock_or_recover(&handle.gate.guest) = guest;
}

/// The cadences CI can wait out: a probe every 3s, the one after a repair
/// after 1s, at most two repairs a second apart, a fault repaired on the
/// second probe that says so.
fn fast_probe_policy() -> ProbePolicy {
    ProbePolicy {
        every: 6,
        after_heal: 2,
        after_restart: 4,
        confirm_wait: Duration::from_secs(20),
        fresh: Duration::from_secs(45),
        stuck: Duration::from_secs(30),
        max_heals: 2,
        heal_spacing: Duration::from_secs(1),
        confirm: 2,
        slow_rounds: 3,
    }
}

fn wire_of(handle: &GateHandle) -> WireHealth {
    handle.gate.status().wire
}

fn wait_until(mut done: impl FnMut() -> bool, secs: u64, what: &str) {
    let deadline = Instant::now() + Duration::from_secs(secs);
    while !done() {
        assert!(Instant::now() < deadline, "{what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Waits for the wire to reach `want`; panics at the deadline.
fn wait_wire(handle: &GateHandle, want: WireState, secs: u64) -> WireHealth {
    wait_until(
        || wire_of(handle).state == want,
        secs,
        &format!("the wire never reached {want:?}: {:?}", wire_of(handle)),
    );
    wire_of(handle)
}

/// Asserts the wire keeps clear of `unwanted` for `for_`.
fn wire_stays_out_of(handle: &GateHandle, unwanted: WireState, for_: Duration) {
    let deadline = Instant::now() + for_;
    while Instant::now() < deadline {
        let wire = wire_of(handle);
        assert_ne!(
            wire.state, unwanted,
            "the wire must stay clear of {unwanted:?}: {wire:?}"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Takes a profile away at the end of a test. Dropping the handle asks the
/// watchdog and sampling threads to stop; it does not wait for them, and one
/// may still be writing its last sample here. Under load that met
/// `remove_dir_all` between its listing and its unlinking, and a green test
/// went red on `DirectoryNotEmpty` (F-182). So the writers are waited for;
/// a directory that stays busy is left behind and said so, not failed on.
fn remove_profile(profile: impl AsRef<std::path::Path>) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    loop {
        match fs::remove_dir_all(profile.as_ref()) {
            Ok(()) => return,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
            Err(_) if std::time::Instant::now() < deadline => {
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            Err(e) => {
                eprintln!("{} was left behind: {e}", profile.as_ref().display());
                return;
            }
        }
    }
}

fn teardown(handle: GateHandle, profile: &str, pid_file: &str) {
    let _ = fs::remove_file(pid_file);
    drop(handle);
    remove_profile(profile);
}

/// Whether the tunnel's pid file names no live process any more.
fn pidfile_stopped(pid_file: &str) -> bool {
    !creance_vm::pidfile::alive(pid_file)
}

fn count_of(handle: &GateHandle, key: &str) -> u64 {
    lock_or_recover(&handle.gate.inner)
        .counts
        .get(key)
        .copied()
        .unwrap_or(0)
}

#[test]
fn ready_needs_the_guest_to_say_so() {
    // The F-144 shape: every host-side fact is true. That used to be
    // "ready" — over a guest with no route out.
    let (profile, config_path) = prepare_profile();
    let instance_dir = lease_vm_dir(&profile);
    let handle = open_gate_with_report(&profile, &config_path, "wire-confirm", OPEN_LEASE);
    let guest = FakeGuest::new(|_| {
        std::thread::sleep(Duration::from_millis(2500));
        Ok(ROUTE_LINE)
    });
    install_guest(&handle, guest.clone());
    let (_tunnel, pid_file) = host_wire_ready(&handle, &instance_dir);
    // A probe is out and the host has nothing left to wait for: not ready,
    // for as long as the guest has not answered.
    wait_until(
        || guest.probes() >= 1,
        5,
        "the watchdog never probed the guest",
    );
    wire_stays_out_of(&handle, WireState::Ready, Duration::from_millis(1200));
    let ready = wait_wire(&handle, WireState::Ready, 6);
    assert!(ready.detail.contains("客体已确认"), "{ready:?}");
    teardown(handle, &profile, &pid_file);
}

#[test]
fn missing_guest_route_is_repaired_from_the_guest_users_own_account() {
    let (profile, config_path) = prepare_profile();
    let instance_dir = lease_vm_dir(&profile);
    let handle = open_gate_with_report(&profile, &config_path, "wire-heal", OPEN_LEASE);
    let guest = FakeGuest::always(NOROUTE_LINE).healing();
    install_guest(&handle, guest.clone());
    lock_or_recover(&handle.gate.probe).policy = fast_probe_policy();
    let (_tunnel, pid_file) = host_wire_ready(&handle, &instance_dir);

    let degraded = wait_wire(&handle, WireState::Degraded, 6);
    assert!(degraded.detail.contains("出口路由缺失"), "{degraded:?}");
    // One probe said so: nothing is touched yet, and nothing is said to be.
    assert!(degraded.detail.contains("正在确认"), "{degraded:?}");
    assert_eq!(guest.restarts(), 0, "one probe does not restart the core");
    wait_until(
        || guest.restarts() == 1,
        8,
        "the guest core was not restarted",
    );
    assert!(
        count_of(&handle, "wire_probe_noroute") >= 2,
        "the restart followed one probe's word"
    );
    // The repair is the wire's business alone: the gate stays as it was.
    assert_eq!(lock_or_recover(&handle.gate.inner).state, GateState::Open);
    let ready = wait_wire(&handle, WireState::Ready, 10);
    assert!(ready.detail.contains("客体已确认"), "{ready:?}");
    std::thread::sleep(Duration::from_millis(1500));
    assert_eq!(
        guest.restarts(),
        1,
        "a route that came back must not be restarted again"
    );
    assert!(count_of(&handle, "wire_probe_noroute") >= 2);
    assert!(count_of(&handle, "wire_probe_route") >= 1);
    assert_eq!(
        count_of(&handle, "wire_heal_restart"),
        1,
        "the repair is counted"
    );
    assert_eq!(count_of(&handle, "wire_give_up"), 0);
    assert_eq!(
        lock_or_recover(&handle.gate.inner).state,
        GateState::Open,
        "the wire never authorizes: a repaired gate is untouched"
    );
    teardown(handle, &profile, &pid_file);
}

#[test]
fn repairs_spent_and_the_guest_still_broken_the_gate_closes_itself() {
    // F-159: a gate used to stay open over a guest that could not get out,
    // with nothing left to try, until the hard cap. Every repair is tried
    // first; only then does the gate close, saying why.
    let (profile, config_path) = prepare_profile();
    let instance_dir = lease_vm_dir(&profile);
    let handle = open_gate_with_report(&profile, &config_path, "wire-budget", OPEN_LEASE);
    let guest = FakeGuest::always(NOROUTE_LINE);
    install_guest(&handle, guest.clone());
    lock_or_recover(&handle.gate.probe).policy = fast_probe_policy();
    let (_tunnel, pid_file) = host_wire_ready(&handle, &instance_dir);
    let epoch = lock_or_recover(&handle.gate.inner).epoch;

    wait_until(
        || lock_or_recover(&handle.gate.inner).state == GateState::Closed,
        20,
        "the gate stayed open over a guest it could not repair",
    );
    let inner = lock_or_recover(&handle.gate.inner);
    assert_eq!(
        inner.reason, WIRE_GIVE_UP_CORE,
        "the close says what happened: the core's restarts were spent"
    );
    assert!(inner.reason.len() <= 200, "fits the reason whole");
    assert_eq!(inner.epoch, epoch + 1, "one close, one authorization later");
    drop(inner);
    assert_eq!(
        guest.restarts(),
        2,
        "every repair the policy allows was tried before the gate gave up"
    );
    assert_eq!(count_of(&handle, "wire_heal_restart"), 2);
    assert_eq!(count_of(&handle, "wire_give_up"), 1);
    std::thread::sleep(Duration::from_millis(1500));
    assert_eq!(
        lock_or_recover(&handle.gate.inner).epoch,
        epoch + 1,
        "a closed gate is not closed twice"
    );
    // F-168: nor is it closed again by a close that arrives after — a
    // serve thread's, the owner's — with another reason and another epoch.
    let closed = GateClient::open(&instance_dir)
        .unwrap()
        .close("the owner, a moment too late")
        .unwrap();
    assert_eq!(closed.reason, WIRE_GIVE_UP_CORE, "{closed:?}");
    assert_eq!(closed.epoch, epoch + 1);
    assert_eq!(closed.counts.get("closed"), Some(&1), "{closed:?}");
    assert_eq!(closed.counts.get("wire_give_up"), Some(&1), "{closed:?}");

    // The next authorization starts with a fresh budget and is repaired, not
    // given up on.
    let next = reauthorize(&handle, OPEN_LEASE, "US", "1.2.3.4");
    assert_eq!(next, epoch + 1);
    let (_tunnel2, _pid2) = host_wire_ready(&handle, &instance_dir);
    wait_until(
        || guest.restarts() == 3,
        8,
        "the next authorization got no budget",
    );
    teardown(handle, &profile, &pid_file);
}

#[test]
fn one_squeezed_probe_does_not_restart_a_healthy_core() {
    // F-160: a download in flight can push one probe past its five seconds.
    // That is a route that is squeezed, not missing; the core is left alone.
    let (profile, config_path) = prepare_profile();
    let instance_dir = lease_vm_dir(&profile);
    let handle = open_gate_with_report(&profile, &config_path, "wire-squeeze", OPEN_LEASE);
    let guest = FakeGuest::new(|n| {
        if n == 1 {
            Ok(NOROUTE_LINE)
        } else {
            Ok(ROUTE_LINE)
        }
    });
    install_guest(&handle, guest.clone());
    lock_or_recover(&handle.gate.probe).policy = fast_probe_policy();
    let (_tunnel, pid_file) = host_wire_ready(&handle, &instance_dir);
    let degraded = wait_wire(&handle, WireState::Degraded, 6);
    assert!(degraded.detail.contains("正在确认"), "{degraded:?}");
    let ready = wait_wire(&handle, WireState::Ready, 8);
    assert!(ready.detail.contains("客体已确认"), "{ready:?}");
    // The probes keep coming; nothing is ever restarted.
    wait_until(|| guest.probes() >= 4, 15, "the watchdog stopped probing");
    assert_eq!(guest.restarts(), 0, "a lone verdict restarted the core");
    assert_eq!(count_of(&handle, "wire_heal_restart"), 0);
    assert_eq!(count_of(&handle, "wire_give_up"), 0);
    assert_eq!(wire_of(&handle).state, WireState::Ready);
    teardown(handle, &profile, &pid_file);
}

#[test]
fn a_verdict_of_a_closed_authorization_confirms_nothing_for_the_next() {
    let (profile, config_path) = prepare_profile();
    let instance_dir = lease_vm_dir(&profile);
    let handle = open_gate_with_report(&profile, &config_path, "wire-epoch", OPEN_LEASE);
    // Probes 1 and 2 confirm the first authorization. Probe 3 is launched
    // under it, takes a while, and reports a missing route — by which time
    // the gate has closed and reopened.
    let guest = FakeGuest::new(|n| {
        if n == 3 {
            std::thread::sleep(Duration::from_millis(1500));
            return Ok(NOROUTE_LINE);
        }
        Ok(ROUTE_LINE)
    });
    install_guest(&handle, guest.clone());
    lock_or_recover(&handle.gate.probe).policy = fast_probe_policy();
    let (_tunnel, pid_file) = host_wire_ready(&handle, &instance_dir);
    wait_wire(&handle, WireState::Ready, 6);
    wait_until(|| guest.probes() >= 3, 12, "the third probe never launched");
    let first_epoch = lock_or_recover(&handle.gate.inner).epoch;
    GateClient::open(&instance_dir)
        .unwrap()
        .close("the authorization ends")
        .unwrap();
    let epoch = reauthorize(&handle, OPEN_LEASE, "US", "1.2.3.4");
    assert_eq!(epoch, first_epoch + 1);
    let (_tunnel2, _pid2) = host_wire_ready(&handle, &instance_dir);
    // Nothing of the closed authorization may stand in for this one: its
    // confirmation died with it, and the next tick has not judged yet.
    assert_eq!(
        wire_of(&handle).state,
        WireState::Syncing,
        "the previous authorization's confirmation is not this one's"
    );
    let ready = wait_wire(&handle, WireState::Ready, 8);
    assert!(ready.detail.contains("客体已确认"), "{ready:?}");
    // Give the late probe of the closed authorization time to land.
    std::thread::sleep(Duration::from_millis(2000));
    assert_eq!(lock_or_recover(&handle.gate.inner).epoch, epoch);
    assert_eq!(
        count_of(&handle, "wire_probe_noroute"),
        0,
        "a probe of a closed authorization must not be judged"
    );
    assert_eq!(
        guest.restarts(),
        0,
        "a probe of a closed authorization must not trigger a repair"
    );
    assert_eq!(
        wire_of(&handle).state,
        WireState::Ready,
        "the late probe must not have displaced the current confirmation"
    );
    teardown(handle, &profile, &pid_file);
}

#[test]
fn a_dead_tunnel_path_is_raised_again_and_the_guest_core_is_left_alone() {
    // F-159: a tunnel that did not answer used to be counted and nothing
    // else. Whether the guest says nothing takes its end of the tunnel or
    // the path beyond it is down, the repair is the host's to make.
    for (n, (line, layer)) in [(COREDOWN_LINE, "托管核心"), (NOTUNNEL_LINE, "反向隧道")]
        .into_iter()
        .enumerate()
    {
        let (profile, config_path) = prepare_profile();
        let instance_dir = lease_vm_dir(&profile);
        let handle = open_gate_with_report(
            &profile,
            &config_path,
            &format!("wire-path-{n}"),
            OPEN_LEASE,
        );
        let guest = FakeGuest::always(line);
        install_guest(&handle, guest.clone());
        lock_or_recover(&handle.gate.probe).policy = fast_probe_policy();
        let (_tunnel, pid_file) = host_wire_ready(&handle, &instance_dir);
        let degraded = wait_wire(&handle, WireState::Degraded, 6);
        assert!(degraded.detail.contains(layer), "{line}: {degraded:?}");
        assert!(degraded.detail.contains("正在确认"), "{degraded:?}");
        // One probe: the guest's core is not the suspect and nothing moves.
        wait_until(|| guest.probes() >= 1, 8, "the watchdog never probed");
        assert_eq!(guest.restarts(), 0);
        assert!(
            !pidfile_stopped(&pid_file),
            "one probe does not touch the tunnel"
        );
        // The second probe says the same: the host's end of the tunnel is
        // stopped, for the next tick to raise it again.
        wait_until(
            || pidfile_stopped(&pid_file),
            10,
            "the tunnel was not raised again",
        );
        assert_eq!(count_of(&handle, "wire_heal_retunnel"), 1);
        assert_eq!(
            guest.restarts(),
            0,
            "a dead tunnel is not repaired by restarting the guest core"
        );
        // Nothing here can raise it again (there is no guest to ssh to), so
        // the host's own fact says why and no repair is left to count.
        wait_until(
            || wire_of(&handle).detail.contains("反向隧道不在运行"),
            8,
            "the host did not say its tunnel was down",
        );
        assert_eq!(count_of(&handle, "wire_heal_retunnel"), 1);
        assert_eq!(
            lock_or_recover(&handle.gate.inner).state,
            GateState::Open,
            "a gate with no guest verdict left to judge does not close"
        );
        teardown(handle, &profile, &pid_file);
    }
}

#[test]
fn a_silent_guest_is_unknown_and_never_ready() {
    let (profile, config_path) = prepare_profile();
    let instance_dir = lease_vm_dir(&profile);
    let handle = open_gate_with_report(&profile, &config_path, "wire-silent", OPEN_LEASE);
    install_guest(
        &handle,
        FakeGuest::new(|_| Err("guest exec: no such instance")),
    );
    lock_or_recover(&handle.gate.probe).policy = fast_probe_policy();
    let (_tunnel, pid_file) = host_wire_ready(&handle, &instance_dir);
    let unknown = wait_wire(&handle, WireState::Unknown, 6);
    assert!(unknown.detail.contains("没有回应"), "{unknown:?}");
    wire_stays_out_of(&handle, WireState::Ready, Duration::from_millis(1500));
    assert_eq!(lock_or_recover(&handle.gate.inner).state, GateState::Open);
    teardown(handle, &profile, &pid_file);
}

#[test]
fn a_confirmation_too_old_to_trust_stops_supporting_ready() {
    let (profile, config_path) = prepare_profile();
    let instance_dir = lease_vm_dir(&profile);
    let handle = open_gate_with_report(&profile, &config_path, "wire-stale", OPEN_LEASE);
    // The guest confirms once and then takes its time.
    install_guest(
        &handle,
        FakeGuest::new(|n| {
            if n > 1 {
                std::thread::sleep(Duration::from_millis(2500));
            }
            Ok(ROUTE_LINE)
        }),
    );
    lock_or_recover(&handle.gate.probe).policy = ProbePolicy {
        every: 4,
        fresh: Duration::from_secs(1),
        ..fast_probe_policy()
    };
    let (_tunnel, pid_file) = host_wire_ready(&handle, &instance_dir);
    wait_wire(&handle, WireState::Ready, 6);
    // Ready rests on that one answer; a second later it is too old.
    let unknown = wait_wire(&handle, WireState::Unknown, 5);
    assert!(unknown.detail.contains("超过"), "{unknown:?}");
    // And comes back on the next answer.
    wait_wire(&handle, WireState::Ready, 8);
    teardown(handle, &profile, &pid_file);
}

#[test]
fn missing_material_in_the_guest_is_sent_again() {
    let (profile, config_path) = prepare_profile();
    let instance_dir = lease_vm_dir(&profile);
    let handle = open_gate_with_report(&profile, &config_path, "wire-nomaterial", OPEN_LEASE);
    let guest = FakeGuest::always(NOMATERIAL_LINE);
    install_guest(&handle, guest.clone());
    lock_or_recover(&handle.gate.probe).policy = fast_probe_policy();
    let (_tunnel, pid_file) = host_wire_ready(&handle, &instance_dir);
    let marker = creance_vm::paths::join(&instance_dir, ".wire-synced");
    // The marker says "synced" but the guest disagrees: withdraw it so the
    // material push runs again.
    wait_until(
        || !Path::new(&marker).exists(),
        6,
        "the marker was not withdrawn",
    );
    let wire = wire_of(&handle);
    assert_eq!(wire.state, WireState::Syncing, "{wire:?}");
    assert!(wire.detail.contains("通路材料"), "{wire:?}");
    assert_eq!(
        guest.restarts(),
        0,
        "missing material is not a reason to restart"
    );
    teardown(handle, &profile, &pid_file);
}

#[test]
fn the_guest_is_probed_only_while_open_and_only_once_the_host_facts_hold() {
    let (profile, config_path) = prepare_profile();
    let instance_dir = lease_vm_dir(&profile);
    let handle = open_gate_with_report(&profile, &config_path, "wire-gated", OPEN_LEASE);
    let guest = FakeGuest::always(ROUTE_LINE);
    install_guest(&handle, guest.clone());
    lock_or_recover(&handle.gate.probe).policy = fast_probe_policy();
    lock_or_recover(&handle.gate.inner).state = GateState::Checking;
    let (tunnel, pid_file) = host_wire_ready(&handle, &instance_dir);
    std::thread::sleep(Duration::from_millis(1500));
    assert_eq!(
        guest.probes(),
        0,
        "a Checking window does not probe the guest"
    );
    // Open, but the transport is dead: the host side already says why, and
    // asking the guest would only misattribute it.
    drop(tunnel);
    lock_or_recover(&handle.gate.inner).state = GateState::Open;
    std::thread::sleep(Duration::from_millis(1500));
    assert_eq!(
        guest.probes(),
        0,
        "the guest is not probed while the host's own facts do not hold"
    );
    assert_eq!(wire_of(&handle).state, WireState::Degraded);
    teardown(handle, &profile, &pid_file);
}

#[test]
fn wire_verdict_source_pins() {
    let probe_src = include_str!("probe.rs");
    let core = include_str!("core.rs");
    let prod = probe_src.split("#[cfg(test)]").next().unwrap();

    // Exactly one place makes the wire Ready: the arm that judged a Route
    // verdict of a fresh enough age. Host facts alone never get there.
    assert_eq!(
        prod.matches("WireState::Ready").count(),
        1,
        "one way to Ready"
    );
    let at = prod.find("WireState::Ready").unwrap();
    assert!(prod[..at].contains("GuestVerdict::Route => health("));
    for arm in [
        "GuestVerdict::NoRoute => match f.repair {",
        "GuestVerdict::CoreDown => match f.repair {",
        "GuestVerdict::NoTunnel => match f.repair {",
        "GuestVerdict::Slow => health(",
        "GuestVerdict::NoMaterial => health(WireState::Syncing",
        "GuestVerdict::Unreachable => health(WireState::Unknown",
    ] {
        assert!(prod.contains(arm), "{arm}");
    }
    assert!(prod.contains("let Some((verdict, age)) = f.guest else"));
    assert!(prod.contains("if age > policy.fresh"));
    // No answer of the closed authorization stands in for the next one.
    assert!(prod.contains("if self.confirmed_epoch != Some(epoch)"));
    assert!(prod.contains("observed.epoch == epoch"));
    assert!(prod.contains("landed.epoch <= observed.epoch"));
    // The guest is asked only once the host's own facts hold.
    assert!(prod.contains("if self.ticks >= self.due && free && host_ready {"));
    // Route and tunnel repairs are budgeted; material is not. A route that
    // is missing restarts the guest's core and only that; a tunnel that is
    // down is raised again on the host; material is sent again as often as
    // it is missing. The first two need two probes in a row, and giving up
    // needs the budget to be spent, not merely due. A squeezed path is
    // none of the three.
    assert!(prod.contains("self.heals < self.policy.max_heals"));
    assert!(prod.contains("GuestVerdict::NoRoute => Some((Fault::Route, true)),"));
    assert!(
        prod.contains(
            "GuestVerdict::CoreDown | GuestVerdict::NoTunnel => Some((Fault::Path, true)),"
        )
    );
    assert!(prod.contains("GuestVerdict::NoMaterial => Some((Fault::Material, false)),"));
    assert!(
        prod.contains(
            "GuestVerdict::Route | GuestVerdict::Slow | GuestVerdict::Unreachable => None,"
        )
    );
    assert!(prod.contains("&& (said >= self.policy.confirm || !needs_a_second)"));
    assert!(prod.contains("Fault::Material => {"));
    assert!(prod.contains("if self.may_repush(epoch, now) {"));
    assert!(prod.contains("Fault::Route | Fault::Path => {"));
    assert!(prod.contains("} else if self.exhausted(epoch) {"));
    assert!(prod.contains("let restart = fault == Fault::Route;"));
    assert!(prod.contains("tick.restart = restart;"));
    assert!(prod.contains("tick.retunnel = !restart;"));
    // The wait after a repair counts from the repair.
    assert_eq!(
        prod.matches("self.ticks = 0;\n                            self.due = if restart {")
            .count(),
        1
    );
    assert!(prod.contains("policy.after_restart\n                            } else {\n                                policy.after_heal"));
    assert!(prod.contains("tick.repush = true;"));
    assert!(prod.contains("let said = self.said_in_a_row(epoch, observed.verdict);"));
    // Only a route or tunnel repair reaches the give-up: the re-send's arm
    // has no way there.
    let material = prod.find("Fault::Material => {").unwrap();
    let route = prod.find("Fault::Route | Fault::Path => {").unwrap();
    assert!(material < route);
    assert!(
        !prod[material..route].contains("give_up"),
        "missing material can give up: {}",
        &prod[material..route]
    );
    // The probe after a fault verdict is the confirming one, and it is
    // written off later than an ordinary one.
    assert!(prod.contains("tick.confirming = self.confirming(epoch);"));
    assert!(prod.contains("self.policy.stuck + 4 * self.policy.confirm_wait"));
    // The tunnel step of the probe script tells a port that refuses at
    // once from a path that only waited, by curl's own status.
    assert!(prod.contains(
        "case $rc in\n  0) say noroute ;;\n  7) say notunnel ;;\n  *) say coredown ;;\nesac\n"
    ));
    // Every way into the guest from here goes through a bounded call, and
    // only through one: nothing reaches the guest on the unbounded one.
    // The probe and the repair read what was printed; the material push
    // also needs the script to have ended well (F-150).
    assert_eq!(
        prod.matches("guest_script_within(").count(),
        2,
        "probe and repair"
    );
    assert_eq!(
        prod.matches("guest_script_ok_within(").count(),
        1,
        "the material push is the one call that needs the script to have ended well"
    );
    assert!(!prod.contains("vm::guest_script("));

    // The watchdog wiring.
    assert!(core.contains("probe.confirmed_for(status.epoch)"));
    assert!(core.contains("probe.repair_for(status.epoch)"));
    assert!(core.contains("probe.tick(epoch, material_ready && transport_ready, Instant::now())"));
    assert!(core.contains("let _ = guest.restart_egress_core(RESTART_BUDGET);"));
    assert_eq!(
        core.matches("guest_script_within(").count() + core.matches(".probe(").count(),
        1,
        "one place reaches the guest with the probe"
    );
    // The watchdog raises the tunnel again by stopping the host's end of
    // it, counts what it did, and closes the gate when told to give up.
    assert!(core.contains("creance_vm::tunnel::stop_now(&watchdog.profile_dir);"));
    assert!(core.contains("(tick.retunnel, \"wire_heal_retunnel\"),"));
    // The reason follows the repair that was spent (F-177).
    assert!(core.contains("if tick.fault == Some(Fault::Route) {"));
    assert!(core.contains("watchdog.close_with(&mut inner, reason);"));
    // The watchdog raises the tunnel again by stopping the host's end of
    // it, counts what it did, and closes the gate when told to give up.
    assert!(core.contains("creance_vm::tunnel::stop_now(&watchdog.profile_dir);"));
    assert!(core.contains("(tick.retunnel, \"wire_heal_retunnel\"),"));
    // The reason follows the repair that was spent (F-177).
    assert!(core.contains("if tick.fault == Some(Fault::Route) {"));
    assert!(core.contains("watchdog.close_with(&mut inner, reason);"));
    // The give-up is the one close in this block, and nothing reaches the
    // guest on the tick that closed the gate.
    let block = &core[core.find("客体侧通路确认（F-144）").unwrap()
        ..core.find("出口证据采样（0.6.6 后半）").unwrap()];
    assert_eq!(
        block.matches("close_with(").count(),
        1,
        "one way the wire closes the gate"
    );
    assert!(block.contains(
        "if tick.give_up {\n                        // 闸已经收了：这一次 tick 不再对客体做任何事。\n                        continue;"
    ));
    // F-168: the snapshot's authorization is checked under the same lock
    // the repairs and the close follow, before either.
    let snapshot = block
        .find("if !inner.open_under(epoch) {")
        .expect("the snapshot check");
    let first_repair = block.find("if tick.give_up {").expect("the first repair");
    assert!(
        snapshot < first_repair,
        "nothing acts before the snapshot is checked"
    );
    assert_eq!(
        block.matches("open_under(").count(),
        1,
        "one check, in the one place that acts on a snapshot"
    );
    // F-171: the transport decides what "raise the path again" touches.
    assert!(core.contains("if on_vsock {"));
    assert!(core.contains("lock_or_recover(&watchdog.vbridge).take();"));
    assert!(core.contains("let repush = tick.repush || (tick.retunnel && on_vsock);"));
    // F-170: the long probe is sent as the long one and given its budget.
    assert!(core.contains(".probe(\n                                        tick.confirming,"));
    assert!(core.contains("CONFIRM_BUDGET\n                                        } else {\n                                            PROBE_BUDGET"));
    // The answer is tagged with the epoch the probe was LAUNCHED under, and
    // the probe lock is released before the gate's last reference can go.
    let landed = core
        .find("let mut probe = lock_or_recover(&g.probe);")
        .expect("the landing takes the probe lock");
    let tail = &core[landed..];
    assert!(tail.starts_with(concat!(
        "let mut probe = lock_or_recover(&g.probe);\n",
        "                                probe.land(Observed { epoch, verdict });\n",
        "                                drop(probe);\n",
        "                            });"
    )));
    assert!(
        !core.contains("compute_wire_health"),
        "host facts alone must not decide the wire state"
    );
    // The probe block sits inside the Open-only guard, after the fuse.
    let fuse = core.find("代理核心不可达，自动熔断").unwrap();
    let probe_block = core.find("客体侧通路确认（F-144）").unwrap();
    let evidence = core.find("出口证据采样（0.6.6 后半）").unwrap();
    assert!(fuse < probe_block && probe_block < evidence);
    let guard = core[probe_block..].find("if open {").unwrap() + probe_block;
    let first_line = core[guard..].find('\n').unwrap() + guard;
    assert!(
        core[first_line..].starts_with(
            "\n                    let epoch = lock_or_recover(&watchdog.inner).epoch;"
        )
    );
}

#[test]
fn the_secret_comparison_reads_every_byte() {
    // F-135: the workbench's token gate uses this comparison too, so what
    // it must never become is pinned here — a `==`, or a loop that stops at
    // the first byte that differs, answers how much of the secret was guessed.
    assert!(constant_time_eq(b"session-token", b"session-token"));
    assert!(!constant_time_eq(b"session-tokeN", b"session-token"));
    assert!(!constant_time_eq(b"session-toke", b"session-token"));
    assert!(!constant_time_eq(b"", b"session-token"));
    let body = include_str!("mod.rs")
        .split("pub fn constant_time_eq")
        .nth(1)
        .and_then(|rest| rest.split("\n}\n").next())
        .expect("the comparison's body");
    assert_eq!(
        body,
        "(a: &[u8], b: &[u8]) -> bool {\n    if a.len() != b.len() {\n        return false;\n    }\n    let mut diff = 0u8;\n    for (x, y) in a.iter().zip(b) {\n        diff |= x ^ y;\n    }\n    diff == 0",
        "{body}"
    );
}

// ---------------------------------------------------------------------------
// 第九轮夜审（2026-12-15）：通路被挤、材料被删、vsock 形态下的修复。
// ---------------------------------------------------------------------------

#[test]
fn a_squeezed_path_is_neither_raised_again_nor_given_up_on() {
    // F-170. A download in flight pushes both probe steps past five
    // seconds for as long as it runs, and every ordinary probe then says
    // the path is down. Two in a row used to raise the tunnel again —
    // cutting the download — and three such repairs closed the gate. Now
    // the probe after a fault verdict is the long one; a path it gets
    // through is `slow`, which repairs nothing and ends the streak.
    let (profile, config_path) = prepare_profile();
    let instance_dir = lease_vm_dir(&profile);
    let handle = open_gate_with_report(&profile, &config_path, "wire-squeezed", OPEN_LEASE);
    let guest = FakeGuest::always(ROUTE_LINE).squeezed();
    install_guest(&handle, guest.clone());
    // A probe every three seconds: each round of "fault, then slow" takes
    // six, so the status can be read between them.
    lock_or_recover(&handle.gate.probe).policy = ProbePolicy {
        every: 6,
        ..fast_probe_policy()
    };
    let (_tunnel, pid_file) = host_wire_ready(&handle, &instance_dir);

    // The download runs.
    let degraded = wait_wire(&handle, WireState::Degraded, 10);
    assert!(degraded.detail.contains("正在确认"), "{degraded:?}");
    // The first time the long one gets through the path is merely slow
    // (F-173): said as what was measured, with no cause asserted.
    wait_until(
        || {
            count_of(&handle, "wire_probe_slow") >= 1
                && wire_of(&handle).detail.contains("时断时续")
        },
        15,
        &format!(
            "the status never said the path was merely slow: {:?}",
            wire_of(&handle).detail
        ),
    );
    assert!(
        !wire_of(&handle).detail.contains("多半是下载"),
        "{:?}",
        wire_of(&handle)
    );
    wait_until(
        || {
            guest.probes() >= 6
                && count_of(&handle, "wire_probe_coredown") == 3
                && count_of(&handle, "wire_probe_slow") == 3
        },
        50,
        "the watchdog did not keep probing a squeezed path",
    );
    // Each probe after a fault verdict was the long one, and each long one
    // got through: the path is slow, not broken. The third time in a row
    // the status names the shape — a fault that keeps coming back as slow
    // can be brought about on purpose (F-173).
    assert_eq!(guest.confirms(), 3);
    wait_until(
        || wire_of(&handle).detail.contains("反复很慢"),
        10,
        &format!(
            "the status never said the path was slow again and again: {:?}",
            wire_of(&handle).detail
        ),
    );
    assert!(
        wire_of(&handle).detail.contains("不介入"),
        "{:?}",
        wire_of(&handle)
    );
    // Nothing raised again, nothing restarted, nothing given up on.
    assert_eq!(count_of(&handle, "wire_heal_retunnel"), 0);
    assert_eq!(count_of(&handle, "wire_heal_restart"), 0);
    assert_eq!(count_of(&handle, "wire_give_up"), 0);
    assert!(
        !pidfile_stopped(&pid_file),
        "the tunnel was raised again over a squeezed path"
    );
    assert_eq!(lock_or_recover(&handle.gate.inner).state, GateState::Open);

    // The download ends: the path is itself again.
    guest.unsqueeze();
    let ready = wait_wire(&handle, WireState::Ready, 10);
    assert!(ready.detail.contains("客体已确认"), "{ready:?}");
    assert_eq!(count_of(&handle, "wire_heal_retunnel"), 0);
    assert_eq!(count_of(&handle, "wire_give_up"), 0);
    teardown(handle, &profile, &pid_file);
}

#[test]
fn a_guest_that_keeps_losing_its_material_does_not_close_the_gate() {
    // F-166. The re-send drew on the repairs' budget, and the session user
    // can take the file away again as easily as the first time: the fourth
    // `nomaterial` in a row closed the owner's gate. It is sent again as
    // often as it is missing now, and that is all.
    let (profile, config_path) = prepare_profile();
    let instance_dir = lease_vm_dir(&profile);
    let handle = open_gate_with_report(&profile, &config_path, "wire-nomaterial-again", OPEN_LEASE);
    let guest = FakeGuest::always(NOMATERIAL_LINE).taking_material();
    install_guest(&handle, guest.clone());
    lock_or_recover(&handle.gate.probe).policy = fast_probe_policy();
    let (_tunnel, pid_file) = host_wire_ready(&handle, &instance_dir);
    wait_until(
        || {
            count_of(&handle, "wire_heal_repush") >= 5
                || lock_or_recover(&handle.gate.inner).state == GateState::Closed
        },
        20,
        "the material was not sent again, and again",
    );
    let sent_again = count_of(&handle, "wire_heal_repush");
    assert!(
        sent_again >= 5,
        "sent again {sent_again} times, then: {:?}",
        lock_or_recover(&handle.gate.inner).reason
    );
    assert_eq!(
        lock_or_recover(&handle.gate.inner).state,
        GateState::Open,
        "the owner's gate was closed by the session user's deletions"
    );
    assert_eq!(count_of(&handle, "wire_give_up"), 0);
    assert_eq!(count_of(&handle, "wire_heal_restart"), 0);
    assert_eq!(count_of(&handle, "wire_heal_retunnel"), 0);
    teardown(handle, &profile, &pid_file);
}

// The stand-in is the non-Linux stub (an empty struct). On Linux the
// bridge is real and needs a device no test host has, so the dispatch's
// vsock form is not exercised there — it is one of the Linux items that
// wait for a machine.
#[cfg(not(target_os = "linux"))]
#[test]
fn on_vsock_the_paths_repair_drops_the_bridge_and_sends_the_material_again() {
    // F-171. In the vsock form the host's end of the path is the bridge
    // the daemon holds; there is no ssh tunnel, and stopping one was a
    // repair that did nothing three times and then closed the gate. The
    // bridge is dropped for the next tick to raise, and the material —
    // which restarts the guest's forwarder — is sent again. Only the
    // dispatch is executed here: the bridge itself is a stand-in (there
    // is no vsock on this platform), and whether the path is ready at all
    // is read off the bridge: no tunnel pid, the vsock form of the marker.
    let (profile, config_path) = prepare_profile();
    let instance_dir = lease_vm_dir(&profile);
    let handle = open_gate_with_report(&profile, &config_path, "wire-vsock", OPEN_LEASE);
    let guest = FakeGuest::always(NOTUNNEL_LINE);
    install_guest(&handle, guest.clone());
    lock_or_recover(&handle.gate.probe).policy = fast_probe_policy();
    *lock_or_recover(&handle.gate.vbridge) = Some(super::vsock::VsockBridge);
    let marker = creance_vm::paths::join(&instance_dir, ".wire-synced");
    fs::write(&marker, format!("PORT={}", handle.gate.proxy_port)).unwrap();
    let pid_file = creance_vm::paths::join(
        &creance_vm::proxy_dir(&handle.gate.profile_dir),
        "tunnel.pid",
    );

    // The bridge is the transport: the guest is asked with no tunnel pid
    // anywhere.
    wait_until(
        || count_of(&handle, "wire_heal_retunnel") == 1,
        12,
        "the path's repair never ran",
    );
    // The count is taken just before the bridge is dropped, and this thread
    // may look in between: wait for the drop, not for the count alone. The
    // bridge cannot be raised again here (the platform has no vsock), so
    // once it is gone it stays gone.
    wait_until(
        || lock_or_recover(&handle.gate.vbridge).is_none(),
        3,
        "the bridge stayed: the repair did nothing",
    );
    assert!(
        !Path::new(&marker).exists(),
        "the material was not sent again"
    );
    assert!(
        !Path::new(&pid_file).exists(),
        "the repair went looking for an ssh tunnel in the vsock form"
    );
    assert_eq!(guest.restarts(), 0);
    assert!(count_of(&handle, "wire_probe_notunnel") >= 2);
    assert_eq!(
        lock_or_recover(&handle.gate.inner).state,
        GateState::Open,
        "one confirmed fault is repaired, not given up on"
    );
    teardown(handle, &profile, &pid_file);
}

// Exercise the private control protocol, including old clients that can
// present a report from a window opened before a paired config/store change.
fn revision_scenario(applied: bool, run: impl FnOnce(&str, &str, &str, &GateHandle)) {
    let (profile, path) = prepare_profile();
    let root = creance_vm::vm::instances_root(&profile);
    let dir = creance_vm::paths::join(&root, "revision-test");
    fs::create_dir_all(&dir).unwrap();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let mut store = creance_proxy::load(&profile).unwrap();
    store.port = listener.local_addr().unwrap().port();
    let mut second = store.sources[0].nodes[0].clone();
    second.id = "node-2".into();
    second.name = "other".into();
    second
        .config
        .insert("server".into(), serde_json::json!("192.0.2.2"));
    store.sources[0].nodes.push(second);
    let mut cfg = config::default_config();
    if applied {
        cfg.proxy_url = store.endpoint();
        cfg.proxy_revision = store.revision.clone();
    } else {
        store.revision.clear();
        store.selected.clear();
        cfg.proxy_url = format!("socks5://127.0.0.1:{}", store.port);
    }
    creance_proxy::save(&profile, &store).unwrap();
    config::write_private_config(&path, &cfg).unwrap();
    creance_vm::running::record_running(&dir, &cfg).unwrap();
    let handle = Gate::start(&dir, &path, &profile, "revision-test", store.port).unwrap();
    run(&profile, &path, &dir, &handle);
    drop(handle);
    remove_profile(profile);
}

fn revision_report(record: &GateRecord) -> String {
    let (code, window) = call_raw(record, r#"{"action":"check"}"#).unwrap();
    assert_eq!(code, "200");
    let checks: std::collections::BTreeMap<_, _> = SafetyReport::REQUIRED
        .iter()
        .map(|&k| (k, "passed"))
        .collect();
    serde_json::json!({
        "action": "grant", "report_id": window["check_id"],
        "report": {
            "report_id": window["check_id"], "run_id": record.run_id,
            "created_at": std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH).unwrap().as_secs(),
            "checks": checks,
        }
    })
    .to_string()
}

// Simulate a paired change that reached disk without notifying this gate.
// These fault cases exercise the daemon's own guard independently of CLI revocation.
fn rotate_without_gate_notification(profile: &str, path: &str) {
    creance_proxy::select_with_revocation(profile, path, "node-2", || Ok(())).unwrap();
}

const SYNC_REVISION: &str = r#"{"action":"proxy-revision"}"#;

#[test]
fn revision_drift_invalidates_the_check_window_before_grant() {
    revision_scenario(true, |profile, path, _, handle| {
        let record = &handle.record;
        let report = revision_report(record);
        rotate_without_gate_notification(profile, path);
        assert_eq!(call_raw(record, &report).unwrap().0, "409");
        assert_eq!(handle.gate.status().state, GateState::Closed);
        assert_eq!(call_raw(record, r#"{"action":"check"}"#).unwrap().0, "409");
        assert_eq!(call_raw(record, SYNC_REVISION).unwrap().0, "200");
        assert_eq!(call_raw(record, &report).unwrap().0, "409");
    });
}

#[test]
fn revision_adoption_requires_publishing_the_running_record_and_retires_the_grant() {
    revision_scenario(true, |profile, path, dir, handle| {
        let root = creance_vm::vm::instances_root(profile);
        let before = config::load(path).unwrap();
        let record = &handle.record;
        let report = revision_report(record);
        assert_eq!(call_raw(record, &report).unwrap().0, "200");
        let opened = handle.gate.status();
        assert_eq!(opened.state, GateState::Open);
        assert_eq!(call_raw(record, SYNC_REVISION).unwrap().1["state"], "open");
        rotate_without_gate_notification(profile, path);
        let next = config::load(path).unwrap();
        assert_ne!(next.proxy_revision, before.proxy_revision);
        assert_eq!(next.guest_fingerprint(), before.guest_fingerprint());
        assert!(creance_vm::running::check_running(&root, &next).is_err());

        let live = Path::new(dir).join("cage-running.json");
        let saved = Path::new(dir).join("original");
        fs::rename(&live, &saved).unwrap();
        fs::create_dir(&live).unwrap();
        assert_eq!(call_raw(record, SYNC_REVISION).unwrap().0, "409");
        let closed = handle.gate.status();
        assert_eq!(closed.state, GateState::Closed);
        assert_eq!(closed.epoch, opened.epoch + 1);
        assert!(closed.check_id.is_empty());
        assert!(lock_or_recover(&handle.gate.inner).recorded == before);
        fs::remove_dir(&live).unwrap();
        fs::rename(&saved, &live).unwrap();
        creance_vm::running::check_running(&root, &before).unwrap();
        assert_eq!(call_raw(record, SYNC_REVISION).unwrap().0, "200");
        creance_vm::running::check_running(&root, &next).unwrap();
        assert!(creance_vm::running::check_running(&root, &before).is_err());
        assert_eq!(call_raw(record, &report).unwrap().0, "409");
        let fresh = revision_report(record);
        assert_eq!(call_raw(record, &fresh).unwrap().0, "200");
    });
}

#[test]
fn revision_sync_refuses_to_retarget_a_bound_endpoint() {
    revision_scenario(true, |profile, path, _, handle| {
        let root = creance_vm::vm::instances_root(profile);
        let before = config::load(path).unwrap();
        let mut store = creance_proxy::load(profile).unwrap();
        store.auth = creance_proxy::token();
        creance_proxy::save(profile, &store).unwrap();
        rotate_without_gate_notification(profile, path);
        assert_eq!(call_raw(&handle.record, SYNC_REVISION).unwrap().0, "409");
        creance_vm::running::check_running(&root, &before).unwrap();
        assert_eq!(handle.gate.status().state, GateState::Closed);
    });
}

#[test]
fn revision_first_selection_can_bind_only_the_daemons_own_port() {
    revision_scenario(false, |profile, path, _, handle| {
        let mut store = creance_proxy::load(profile).unwrap();
        let other = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        store.port = other.local_addr().unwrap().port();
        creance_proxy::save(profile, &store).unwrap();
        rotate_without_gate_notification(profile, path);
        assert_eq!(call_raw(&handle.record, SYNC_REVISION).unwrap().0, "409");
        store.port = handle.record.proxy_port;
        creance_proxy::save(profile, &store).unwrap();
        rotate_without_gate_notification(profile, path);
        assert_eq!(call_raw(&handle.record, SYNC_REVISION).unwrap().0, "200");
        let root = creance_vm::vm::instances_root(profile);
        creance_vm::running::check_running(&root, &config::load(path).unwrap()).unwrap();
        assert_eq!(handle.gate.status().state, GateState::Closed);
    });
}

#[test]
fn revision_close_always_works_even_when_config_is_unreadable() {
    revision_scenario(true, |_, path, _, handle| {
        let record = &handle.record;
        let report = revision_report(record);
        assert_eq!(call_raw(record, &report).unwrap().0, "200");
        fs::remove_file(path).unwrap();
        assert_eq!(call_raw(record, r#"{"action":"close"}"#).unwrap().0, "200");
        assert_eq!(handle.gate.status().state, GateState::Closed);
        assert_eq!(call_raw(record, SYNC_REVISION).unwrap().0, "409");
    });
}

#[test]
fn revision_adoption_revokes_open_access_and_requires_fresh_evidence() {
    revision_scenario(true, |profile, path, dir, _| {
        let gate = active_daemon(profile, path, dir).unwrap().unwrap();
        let checks = SafetyReport::REQUIRED
            .iter()
            .map(|&k| (k.into(), "passed".into()))
            .collect();
        let before = config::load(path).unwrap();
        let granted = gate.grant(&checks, &before).unwrap();
        assert_eq!(granted.state, GateState::Open);
        creance_proxy::select_with_revocation(profile, path, "node-2", || close_gates(profile))
            .unwrap();
        assert_eq!(gate.status().unwrap().state, GateState::Closed);
        let current = config::load(path).unwrap();
        let closed = gate.sync_proxy_revision().unwrap();
        assert_eq!(closed.state, GateState::Closed);
        assert_eq!(closed.epoch, granted.epoch + 1);
        let root = creance_vm::vm::instances_root(profile);
        creance_vm::running::check_running(&root, &current).unwrap();
        assert!(gate.grant(&checks, &before).is_err());
        assert_eq!(gate.status().unwrap().state, GateState::Closed);
        assert_eq!(
            gate.grant(&checks, &current).unwrap().state,
            GateState::Open
        );
    });
}

#[test]
fn revision_busy_store_refuses_admission_but_never_blocks_close() {
    revision_scenario(true, |profile, path, dir, _| {
        let gate = active_daemon(profile, path, dir).unwrap().unwrap();
        let client = GateClient::open(dir).unwrap();
        gate.begin_check().unwrap();
        creance_proxy::with_store_lock(profile, || {
            assert_eq!(client.close("test")?.state, GateState::Closed);
            assert!(gate.begin_check().unwrap_err().contains("HTTP 409"));
            Ok(())
        })
        .unwrap();
        assert_eq!(gate.status().unwrap().state, GateState::Closed);
    });
}

#[test]
fn revision_change_cannot_renew_an_earlier_lease() {
    revision_scenario(true, |profile, path, _, handle| {
        install_guest(handle, FakeGuest::always(ROUTE_LINE));
        let report = revision_report(&handle.record);
        assert_eq!(call_raw(&handle.record, &report).unwrap().0, "200");
        // Keep the evidence itself identical. Only the applied revision
        // changed under this epoch, before a new authorization was earned.
        rotate_without_gate_notification(profile, path);
        let (_, sample, corroborated) = us_sample().unwrap();
        inject_sample(
            handle,
            Ok((config::load(path).unwrap(), sample, corroborated)),
        );
        wait_sample_taken(handle);
        assert_eq!(handle.gate.status().state, GateState::Closed);
    });
}
