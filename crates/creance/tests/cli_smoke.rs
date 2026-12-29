//! The packaged CLI's first-run contract, with no VM, external service or credentials.

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_secs(10);

struct Profile(PathBuf);

impl Profile {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("creance-cli-smoke-{}", creance_vm::token()));
        fs::create_dir(&dir).expect("create isolated profile");
        Self(dir)
    }

    fn command(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_creance"));
        command
            .current_dir(&self.0)
            .env("PATH", self.0.join("fixture-tools"))
            .env("CREANCE_CONFIG", self.0.join("config.json"));
        command
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Profile {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct Server(Child);

impl Server {
    fn start(profile: &Profile) -> (Self, SocketAddr) {
        let mut server = Self(
            profile
                .command()
                .args(["serve", "--port", "0"])
                .stderr(Stdio::piped())
                .stdout(Stdio::null())
                .spawn()
                .expect("start creance serve"),
        );
        let stderr = server.0.stderr.take().expect("serve stderr");
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                if let Some(addr) = line
                    .strip_prefix("creance workbench on http://")
                    .and_then(|line| line.split_whitespace().next())
                    .and_then(|addr| addr.parse::<SocketAddr>().ok())
                {
                    let _ = tx.send(addr);
                }
            }
        });
        let addr = rx
            .recv_timeout(TIMEOUT)
            .expect("serve reports bound address");
        assert!(addr.ip().is_loopback());
        (server, addr)
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn get(addr: SocketAddr, path: &str) -> (String, Vec<u8>) {
    let (code, head, body) = get_response(addr, path, None);
    assert_eq!(code, 200, "GET {path}");
    (head, body)
}

fn get_response(addr: SocketAddr, path: &str, token: Option<&str>) -> (u16, String, Vec<u8>) {
    let mut stream = TcpStream::connect_timeout(&addr, TIMEOUT).expect("connect to CLI");
    stream.set_read_timeout(Some(TIMEOUT)).unwrap();
    stream.set_write_timeout(Some(TIMEOUT)).unwrap();
    let auth = token
        .map(|t| format!("x-creance-token: {}\r\n", t.trim()))
        .unwrap_or_default();
    write!(
        stream,
        "GET {path} HTTP/1.1\r\nHost: {addr}\r\n{auth}Connection: close\r\n\r\n"
    )
    .unwrap();
    let mut response = Vec::new();
    stream.read_to_end(&mut response).unwrap();
    let end = response
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .expect("HTTP headers");
    let head = String::from_utf8(response[..end].to_vec()).unwrap();
    let code = head.split_whitespace().nth(1).unwrap().parse().unwrap();
    (code, head, response.split_off(end + 4))
}

fn status(addr: SocketAddr) -> serde_json::Value {
    serde_json::from_slice(&get(addr, "/api/status").1).expect("decode status JSON")
}

#[test]
fn init_never_claims_the_callers_directory_for_a_bare_file_name() {
    use std::os::unix::fs::PermissionsExt;
    let profile = Profile::new();
    fs::set_permissions(profile.path(), fs::Permissions::from_mode(0o750)).unwrap();
    let result = profile
        .command()
        .env("CREANCE_CONFIG", "custom.json")
        .arg("init")
        .output()
        .unwrap();
    assert_eq!(
        fs::metadata(profile.path()).unwrap().permissions().mode() & 0o777,
        0o750
    );
    assert!(snapshot(profile.path()).is_empty());
    assert!(!result.status.success());
}

#[test]
fn other_configuration_writers_must_wait_for_an_identity_transaction() {
    let profile = Profile::new();
    let (_server, addr) = Server::start(&profile);
    let _ = status(addr);
    let _guard = creance::lifecycle::acquire(profile.path().to_str().unwrap(), "switch").unwrap();
    let before = snapshot(profile.path());
    // Missing config keeps even an unguarded legacy exit bind offline.
    let routes = [
        post(&profile, addr, "exit-bind", "{}"),
        post(
            &profile,
            addr,
            "network-verify",
            r#"{"node":"nonexistent"}"#,
        ),
        post(&profile, addr, "init", "{}"),
    ];
    for (code, body) in routes {
        assert_eq!(code, 409);
        assert_eq!(body["failure"]["category"], "busy");
    }
    assert!(snapshot(profile.path()) == before);
    let file = profile.path().join("config.json");
    creance_vm::config::write_private_config(
        file.to_str().unwrap(),
        &creance_vm::config::default_config(),
    )
    .unwrap();
    let migration = profile.command().arg("keychain-migrate").output().unwrap();
    assert_eq!(migration.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&migration.stderr).contains("另一个 creance"));
    fs::write(&file, "corrupt").unwrap();
    let (code, body) = post(&profile, addr, "config-reset", "{}");
    assert_eq!(code, 409);
    assert_eq!(body["failure"]["category"], "busy");
    assert_eq!(fs::read(file).unwrap(), b"corrupt");
}

#[test]
fn cli_first_run_serves_its_bundled_ui_and_tracks_initialization() {
    let profile = Profile::new();
    let (_server, addr) = Server::start(&profile);

    let empty = status(addr);
    assert_eq!(empty["configured"], false);
    assert_eq!(empty["onboarding_complete"], false);
    assert_eq!(empty["first_run"]["resume_step"], "welcome");
    assert_eq!(empty["first_run"]["after_proxy_step"], "setup");
    assert!(!profile.path().join("config.json").exists());

    let (head, bytes) = get(addr, "/");
    assert!(
        head.to_ascii_lowercase()
            .contains("content-type: text/html")
    );
    let html = String::from_utf8(bytes).unwrap();
    let asset = html
        .split('<')
        .filter(|tag| tag.starts_with("script ") && tag.contains("type=\"module\""))
        .find_map(|tag| tag.split_once("src=\"")?.1.split('"').next())
        .expect("first-run bundle entry");
    let path = format!(
        "/{}",
        asset.trim_start_matches("./").trim_start_matches('/')
    );
    assert!(path.starts_with("/assets/next-"));
    let (head, js) = get(addr, &path);
    assert!(
        head.to_ascii_lowercase()
            .contains("content-type: text/javascript")
    );
    assert!(!js.is_empty());

    let init = profile
        .command()
        .arg("init")
        .output()
        .expect("run creance init");
    assert!(
        init.status.success(),
        "creance init failed: {}",
        String::from_utf8_lossy(&init.stderr)
    );
    let configured = status(addr);
    assert_eq!(configured["configured"], true);
    assert_eq!(configured["setup_completed"], false);
    assert_eq!(configured["onboarding_complete"], false);
}

// All setup scenarios use disposable files and no VM tools, even on a host
// that has a working backend installed.
fn setup_profile() -> Profile {
    let profile = Profile::new();
    let root = profile.path();
    let workspace = root.join("workspace");
    fs::create_dir(&workspace).unwrap();
    fs::write(workspace.join("user-file"), b"host data").unwrap();
    fs::write(
        root.join("environment.json"),
        serde_json::json!({"directory": workspace}).to_string(),
    )
    .unwrap();
    creance_vm::config::write_private_config(
        root.join("config.json").to_str().unwrap(),
        &creance_vm::config::default_config(),
    )
    .unwrap();
    fs::create_dir(root.join("state")).unwrap();
    fs::write(root.join("state/setup-progress"), "previous").unwrap();
    fs::write(root.join("state/security-check.json"), "{}").unwrap();
    profile
}

fn instance_marker(profile: &Profile) -> PathBuf {
    let root = profile.path().to_str().unwrap();
    creance_vm::vm::instance_marker(root, &creance::cmds::instance_of(root)).into()
}

fn existing_disk(profile: &Profile) -> PathBuf {
    let marker = instance_marker(profile);
    let dir = marker.parent().unwrap();
    fs::create_dir_all(dir).unwrap();
    fs::write(dir.join("disk.qcow2"), b"guest data").unwrap();
    fs::write(&marker, b"{}").unwrap();
    marker
}

fn snapshot(root: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut files = vec![];
    for entry in fs::read_dir(root).unwrap() {
        let path = entry.unwrap().path();
        if path.is_symlink() {
            let link = fs::read_link(&path).unwrap();
            files.push((path, link.as_os_str().as_encoded_bytes().to_vec()));
        } else if path.is_dir() {
            files.push((path.clone(), vec![]));
            files.extend(snapshot(&path));
        } else if path.file_name().unwrap() != "lifecycle.lock" {
            let contents = fs::read(&path).unwrap();
            files.push((path, contents));
        }
    }
    files.sort();
    files
}

fn post_setup(profile: &Profile, addr: SocketAddr) -> (u16, serde_json::Value) {
    post(profile, addr, "setup", r#"{"memory":8,"cpus":4}"#)
}

fn post(profile: &Profile, addr: SocketAddr, action: &str, body: &str) -> (u16, serde_json::Value) {
    let token =
        fs::read_to_string(profile.path().join(format!("serve-token-{}", addr.port()))).unwrap();
    let mut stream = TcpStream::connect_timeout(&addr, TIMEOUT).unwrap();
    stream.set_read_timeout(Some(TIMEOUT)).unwrap();
    stream.set_write_timeout(Some(TIMEOUT)).unwrap();
    write!(stream, "POST /api/{action} HTTP/1.1\r\nHost: {addr}\r\nx-creance-token: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", token.trim(), body.len()).unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    let (headers, body) = response.split_once("\r\n\r\n").unwrap();
    (
        headers.split_whitespace().nth(1).unwrap().parse().unwrap(),
        serde_json::from_str(body).unwrap(),
    )
}

#[cfg(target_os = "linux")]
#[test]
fn core_only_actions_observe_the_switch_lock_and_do_not_stop_the_vm() {
    let profile = setup_profile();
    let (_server, addr) = Server::start(&profile);
    let _ = status(addr);
    let root = profile.path().to_str().unwrap();
    let guard = creance::lifecycle::acquire(root, "identity-reset").unwrap();
    let before = snapshot(profile.path());
    for action in ["start", "stop"] {
        let (code, body) = post(&profile, addr, &format!("proxy/{action}"), "{}");
        assert_eq!(code, 409);
        assert_eq!(body["failure"]["category"], "busy");
        assert!(!body.to_string().contains(root));
        let cli = profile
            .command()
            .arg(format!("proxy-{action}"))
            .output()
            .unwrap();
        assert_eq!(cli.status.code(), Some(1));
        assert!(String::from_utf8_lossy(&cli.stderr).contains("另一个 creance"));
        assert!(snapshot(profile.path()) == before);
    }
    drop(guard);
    let dir = instance_marker(&profile);
    let dir = dir.parent().unwrap();
    fs::create_dir_all(dir).unwrap();
    fs::write(dir.join("boot-contract.json"), b"preserve").unwrap();
    let (code, _) = post(&profile, addr, "proxy/stop", "{}");
    assert_eq!(code, 200);
    assert_eq!(
        fs::read(dir.join("boot-contract.json")).unwrap(),
        b"preserve"
    );
}

#[cfg(target_os = "linux")]
#[test]
fn stop_preserves_uncertain_boot_and_retires_the_same_gate_on_cli_and_http() {
    // Both subprocesses have a private profile and an empty tools PATH.
    let profile = setup_profile();
    let marker = existing_disk(&profile);
    let dir = marker.parent().unwrap();
    let gate = dir.join("cage-gate.json");
    fs::write(dir.join("qemu.pid"), b"unknown pid").unwrap();
    fs::write(dir.join("boot-contract.json"), b"original contract").unwrap();
    let (_server, addr) = Server::start(&profile);
    let _ = status(addr);
    let before = snapshot(profile.path());
    fs::write(&gate, b"invalid fixture").unwrap();
    let cli = profile.command().arg("stop").output().unwrap();
    assert_eq!(cli.status.code(), Some(1));
    assert!(!gate.exists());
    assert!(snapshot(profile.path()) == before);
    fs::write(&gate, b"invalid fixture").unwrap();
    let (code, body) = post(&profile, addr, "stop", "{}");
    assert_eq!(code, 409);
    assert_eq!(body["failure"]["stage"], "stop");
    assert!(!gate.exists());
    // This HTTP stop was admitted and ran. Only its operation record may change.
    let history = profile.path().join("state/operations.json");
    assert!(history.is_file());
    let mut after = snapshot(profile.path());
    after.retain(|(path, _)| path != &history);
    assert!(after == before);
    let events: serde_json::Value = serde_json::from_slice(&get(addr, "/api/events").1).unwrap();
    let mut stops = events["events"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["action"] == "stop");
    let stop = stops.next().unwrap();
    assert_eq!(stop["failure"], body["failure"]);
    assert_eq!(stop["ok"], false);
    let id = stop["run_id"].as_u64().unwrap();
    assert!(id > 0);
    assert!(stops.next().is_none());
    let summary = operation_history::query(&profile, addr, &format!("/api/operations/stop/{id}"));
    assert_eq!(summary["state"], "failed");
    assert_eq!(summary["failure"], body["failure"]);
}

#[cfg(target_os = "linux")]
#[test]
fn a14_normal_worker_failure_explains_the_stage_without_local_diagnostics() {
    for (stage, category) in [("workspace", "storage"), ("create_disk", "backend")] {
        // Exercise both a real workspace error and a missing backend on the fixture PATH.
        let profile = setup_profile();
        if stage == "workspace" {
            fs::write(
                profile.path().join("environment.json"),
                serde_json::json!({"directory":profile.path().join("workspace/user-file")})
                    .to_string(),
            )
            .unwrap();
        }
        let (_server, addr) = Server::start(&profile);
        let _ = status(addr);
        let (code, accepted) = post_setup(&profile, addr);
        assert_eq!(code, 202);
        let deadline = std::time::Instant::now() + TIMEOUT;
        loop {
            let response: serde_json::Value =
                serde_json::from_slice(&get(addr, "/api/events").1).unwrap();
            let matches: Vec<_> = response["events"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|event| event["action"] == "setup" && event["run_id"] == accepted["run_id"])
                .collect();
            if let Some(event) = matches.first() {
                assert_eq!(matches.len(), 1);
                assert_eq!(event["ok"], false);
                assert_eq!(event["failure"]["stage"], stage);
                assert_eq!(event["failure"]["category"], category);
                assert!(event["failure"]["retryable"].is_boolean());
                for field in [
                    &event["error"],
                    &event["failure"]["message"],
                    &event["failure"]["next_step"],
                ] {
                    assert!(!field.as_str().unwrap().is_empty());
                }
                assert!(!event.to_string().contains(profile.path().to_str().unwrap()));
                assert!(
                    creance::lifecycle::acquire(profile.path().to_str().unwrap(), "after").is_ok()
                );
                break;
            }
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert_eq!(
            fs::read(profile.path().join("workspace/user-file")).unwrap(),
            b"host data"
        );
    }
}

#[cfg(target_os = "linux")]
mod operation_history {
    use super::*;
    use serde_json::Value;
    use std::time::Instant;

    fn wait_for<T>(mut poll: impl FnMut() -> Option<T>) -> T {
        let deadline = Instant::now() + TIMEOUT;
        loop {
            if let Some(value) = poll() {
                return value;
            }
            assert!(
                Instant::now() < deadline,
                "operation did not reach the expected step"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn events(addr: SocketAddr) -> Vec<Value> {
        let response: Value = serde_json::from_slice(&get(addr, "/api/events").1).unwrap();
        response["events"].as_array().unwrap().clone()
    }

    fn token(profile: &Profile, addr: SocketAddr) -> String {
        fs::read_to_string(profile.path().join(format!("serve-token-{}", addr.port()))).unwrap()
    }

    pub(super) fn query(profile: &Profile, addr: SocketAddr, path: &str) -> Value {
        let (code, _, bytes) = get_response(addr, path, Some(&token(profile, addr)));
        assert_eq!(code, 200, "GET {path}");
        let value = serde_json::from_slice::<Value>(&bytes).unwrap();
        assert!(!value.to_string().contains(profile.path().to_str().unwrap()));
        value
    }

    fn other_port(profile: &Profile, previous: SocketAddr) -> (Server, SocketAddr) {
        // The OS may reuse a recently released ephemeral port.
        for _ in 0..4 {
            let (server, addr) = Server::start(profile);
            if addr != previous {
                let _ = status(addr); // Also waits for the new token to be published.
                return (server, addr);
            }
        }
        panic!("serve did not get a different port");
    }

    fn failed_setup(profile: &Profile, addr: SocketAddr, stage: &str) -> (u64, Value) {
        let (code, accepted) = post_setup(profile, addr);
        assert_eq!(code, 202);
        let id = accepted["run_id"].as_u64().unwrap();
        let event = wait_for(|| {
            events(addr)
                .into_iter()
                .find(|e| e["action"] == "setup" && e["run_id"] == id)
        });
        assert_eq!(event["ok"], false);
        assert_eq!(event["failure"]["stage"], stage);
        (id, event["failure"].clone())
    }

    #[test]
    fn failed_setup_outlives_event_eviction_and_a_change_of_server_port() {
        let profile = setup_profile();
        let (server, addr) = Server::start(&profile);
        let _ = status(addr);
        let (first, failure) = failed_setup(&profile, addr, "create_disk");
        fs::write(
            profile.path().join("environment.json"),
            serde_json::json!({"directory":profile.path().join("workspace/user-file")}).to_string(),
        )
        .unwrap();
        let (second, later_failure) = failed_setup(&profile, addr, "workspace");
        assert_ne!(first, second);
        for _ in 0..70 {
            assert_eq!(post(&profile, addr, "init", "{}").0, 200);
        }
        let remaining = events(addr);
        assert_eq!(remaining.len(), 64);
        assert!(remaining.iter().all(|e| e["action"] == "init"));
        let old_token = token(&profile, addr);
        let path = format!("/api/operations/setup/{first}");
        let after_eviction = get_response(addr, &path, Some(&old_token));
        drop(server);

        let (_server, next) = other_port(&profile, addr);
        let original = query(&profile, next, &path);
        assert_eq!(after_eviction.0, 200);
        assert_eq!(
            serde_json::from_slice::<Value>(&after_eviction.2).unwrap(),
            original
        );
        assert_eq!(original["action"], "setup");
        assert_eq!(original["run_id"], first);
        assert_eq!(original["state"], "failed");
        assert_eq!(original["failure"], failure);
        assert_eq!(original["retryable"], failure["retryable"]);
        assert!(!original["next_step"].as_str().unwrap().is_empty());
        assert!(!original["phase"].as_str().unwrap().is_empty());
        let started = original["started_at"].as_u64().unwrap();
        assert!(started > 0 && original["finished_at"].as_u64().unwrap() >= started);
        let history = query(&profile, next, "/api/operations");
        let entries = history["operations"].as_array().unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0]["run_id"], second);
        assert_eq!(entries[0]["failure"], later_failure);
        assert_eq!(entries[1], original);
        for route in ["/api/operations", &path] {
            assert_eq!(get_response(next, route, None).0, 403);
            assert_eq!(get_response(next, route, Some(&old_token)).0, 403);
        }
        let current = token(&profile, next);
        let missing = (1..=3).find(|id| *id != first && *id != second).unwrap();
        for miss in [
            format!("/api/operations/up/{first}"),
            format!("/api/operations/setup/{missing}"),
        ] {
            assert_eq!(get_response(next, &miss, Some(&current)).0, 404);
        }
    }

    #[cfg(target_arch = "x86_64")]
    #[test]
    fn interrupted_setup_becomes_unknown_without_an_automatic_retry() {
        use creance_vm::qemu::{ARCH, image, runner};
        use std::os::unix::fs::PermissionsExt;
        let profile = setup_profile();
        let root = profile.path();
        let tools = root.join("fixture-tools");
        fs::create_dir(&tools).unwrap();
        for name in [runner::qemu_binary(), "qemu-img", "ssh", "pgrep", "curl"] {
            fs::write(tools.join(name), []).unwrap();
        }
        let cached = PathBuf::from(image::base_image_path(
            root.join("state").to_str().unwrap(),
            ARCH,
        ));
        fs::create_dir_all(cached.parent().unwrap()).unwrap();
        fs::write(cached, b"cached").unwrap();
        // Only shell builtins. Never start a VM or reach the real ssh-keygen.
        // The hold file goes away on teardown even if an assertion fails.
        let hold = root.join("hold");
        fs::write(&hold, []).unwrap();
        let helper = tools.join("ssh-keygen");
        fs::write(
            &helper,
            b"#!/bin/sh
printf x >> attempts
while [ -f hold ] && [ -d /proc/$PPID ]; do :; done
printf x > released
exit 1
",
        )
        .unwrap();
        fs::set_permissions(&helper, fs::Permissions::from_mode(0o700)).unwrap();
        let (server, addr) = Server::start(&profile);
        let _ = status(addr);
        let (code, accepted) = post_setup(&profile, addr);
        assert_eq!(code, 202);
        let id = accepted["run_id"].as_u64().unwrap();
        let path = format!("/api/operations/setup/{id}");
        wait_for(|| (fs::read(root.join("attempts")).ok().as_deref() == Some(b"x")).then_some(()));
        let active = get_response(addr, &path, Some(&token(&profile, addr)));
        drop(server);
        fs::remove_file(hold).unwrap();
        wait_for(|| root.join("released").exists().then_some(()));

        let (_server, next) = other_port(&profile, addr);
        let interrupted = query(&profile, next, &path);
        assert_eq!(interrupted["action"], "setup");
        assert_eq!(interrupted["run_id"], id);
        assert_eq!(interrupted["state"], "unknown");
        assert_eq!(interrupted["retryable"], false);
        assert!(!interrupted["next_step"].as_str().unwrap().is_empty());
        assert_eq!(active.0, 200);
        let running: Value = serde_json::from_slice(&active.2).unwrap();
        assert_eq!(running["state"], "running");
        assert_eq!(running["started_at"], interrupted["started_at"]);
        let history = query(&profile, next, "/api/operations");
        assert_eq!(history["operations"], serde_json::json!([interrupted]));
        assert_eq!(query(&profile, next, &path), interrupted);
        assert!(!events(next).iter().any(|e| e["action"] == "setup"));
        assert_eq!(fs::read(root.join("attempts")).unwrap(), b"x");
        assert!(!root.join("state/fingerprint.txt").exists());
        assert_eq!(
            fs::read(root.join("workspace/user-file")).unwrap(),
            b"host data"
        );
    }
}

#[test]
fn cli_setup_never_replaces_an_existing_disk() {
    let profile = setup_profile();
    existing_disk(&profile);
    let before = snapshot(profile.path());
    let run = profile.command().arg("setup").output().unwrap();
    assert!(!run.status.success());
    assert!(
        snapshot(profile.path()) == before,
        "profile changed on refusal"
    );
    assert!(String::from_utf8_lossy(&run.stderr).contains("保留"));
}

#[test]
fn stale_setup_post_checks_again_even_if_status_was_empty() {
    let profile = setup_profile();
    let (_server, addr) = Server::start(&profile);
    assert_eq!(status(addr)["first_run"]["after_proxy_step"], "setup");
    existing_disk(&profile);
    let before = snapshot(profile.path());
    for _ in 0..2 {
        let (code, answer) = post_setup(&profile, addr);
        assert_eq!(code, 409);
        assert!(
            !answer
                .to_string()
                .contains(profile.path().to_str().unwrap())
        );
        assert!(
            snapshot(profile.path()) == before,
            "profile changed on refusal"
        );
    }
}

#[test]
fn partial_or_inconsistent_setup_offers_recovery_only() {
    for case in [
        "missing-stamp",
        "drift",
        "disk-only",
        "stamp-only",
        "stale-ready",
        "unknown",
        "ambiguous",
        "other-backend",
        "broken-record",
        "dangling-stamp",
        "interrupted-switch",
    ] {
        let profile = setup_profile();
        let state = profile.path().join("state");
        match case {
            "missing-stamp" => {
                existing_disk(&profile);
            }
            "drift" => {
                existing_disk(&profile);
                fs::write(state.join("fingerprint.txt"), "old").unwrap();
            }
            "disk-only" => {
                fs::remove_file(existing_disk(&profile)).unwrap();
            }
            "stamp-only" => {
                fs::write(state.join("fingerprint.txt"), "old").unwrap();
            }
            "stale-ready" => {
                existing_disk(&profile);
                fs::write(state.join("environment-ready"), "ok").unwrap();
            }
            "unknown" => {
                fs::create_dir(state.join("fingerprint.txt")).unwrap();
            }
            "ambiguous" => {
                let root = creance_vm::vm::instances_root(profile.path().to_str().unwrap());
                fs::create_dir_all(Path::new(&root).join("old-instance")).unwrap();
            }
            "other-backend" => {
                let backend = if cfg!(target_os = "macos") {
                    "qemu"
                } else {
                    "lima"
                };
                let dir = state.join(backend).join("old-instance");
                fs::create_dir_all(&dir).unwrap();
                fs::write(dir.join("disk"), b"old guest").unwrap();
            }
            "broken-record" => {
                fs::write(profile.path().join("environment.json"), "{").unwrap();
            }
            "interrupted-switch" => {
                fs::create_dir_all(state.join("identity-switch/previous")).unwrap();
            }
            "dangling-stamp" => {
                std::os::unix::fs::symlink("missing", state.join("fingerprint.txt")).unwrap();
            }
            _ => unreachable!(),
        }
        let (_server, addr) = Server::start(&profile);
        let view = status(addr);
        assert_eq!(view["onboarding_complete"], false, "{case}");
        assert_eq!(
            view["readiness"]["action"]["id"], "refresh_status",
            "{case}"
        );
        assert_eq!(view["first_run"]["resume_step"], "recovery", "{case}");
        assert_eq!(view["first_run"]["after_proxy_step"], "recovery", "{case}");
        assert!(
            String::from_utf8(get(addr, "/").1)
                .unwrap()
                .contains("assets/next-")
        );
        let before = snapshot(profile.path());
        assert_eq!(post_setup(&profile, addr).0, 409, "{case}");
        assert!(
            snapshot(profile.path()) == before,
            "profile changed on refusal"
        );
    }
}

#[test]
fn busy_profile_rejects_creation_before_progress_or_acceptance() {
    let profile = setup_profile();
    let (_server, addr) = Server::start(&profile);
    let _ = status(addr);
    let guard = creance::lifecycle::acquire(profile.path().to_str().unwrap(), "test").unwrap();
    let before = snapshot(profile.path());
    assert_eq!(status(addr)["first_run"]["resume_step"], "recovery");
    assert!(
        !profile
            .command()
            .arg("setup")
            .output()
            .unwrap()
            .status
            .success()
    );
    assert!(
        snapshot(profile.path()) == before,
        "profile changed on refusal"
    );
    assert_eq!(post_setup(&profile, addr).0, 409);
    assert!(
        snapshot(profile.path()) == before,
        "profile changed on refusal"
    );
    drop(guard);
    assert_eq!(status(addr)["first_run"]["after_proxy_step"], "setup");
    assert_eq!(post_setup(&profile, addr).0, 202);
}

#[test]
fn persona_use_does_not_change_identity_before_a_failed_preflight() {
    let profile = setup_profile();
    existing_disk(&profile);
    let dir = profile.path().join("bundles/test");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("sources.json"), "{}").unwrap();
    let before = snapshot(profile.path());
    let run = profile
        .command()
        .args(["persona-use", "test"])
        .output()
        .unwrap();
    assert!(!run.status.success());
    assert!(snapshot(profile.path()) == before);
}

#[test]
fn proxy_recovery_is_explicit_and_does_not_guess_or_create_an_environment() {
    let profile = Profile::new();
    let before = snapshot(profile.path());
    let done = profile.command().arg("proxy-recover").output().unwrap();
    assert!(
        done.status.success(),
        "{}",
        String::from_utf8_lossy(&done.stderr)
    );
    assert_eq!(snapshot(profile.path()), before);
    assert!(
        profile
            .command()
            .arg("init")
            .output()
            .unwrap()
            .status
            .success()
    );
    let journal = profile.path().join("proxy/pending-revision");
    fs::create_dir_all(&journal).unwrap();
    fs::write(journal.join("intent.json"), b"private-invalid-record").unwrap();
    let cfg = fs::read(profile.path().join("config.json")).unwrap();
    for args in [
        vec!["proxy-recover"],
        vec!["proxy-status"],
        vec!["bundle-export", "--dry-run"],
        vec!["keychain-migrate"],
    ] {
        let result = profile.command().args(args).output().unwrap();
        assert!(!result.status.success());
        assert!(!String::from_utf8_lossy(&result.stderr).contains("private-invalid-record"));
        assert_eq!(fs::read(profile.path().join("config.json")).unwrap(), cfg);
        assert!(journal.exists());
    }
}

#[test]
fn a_restart_can_reconcile_only_the_selected_pair_without_replaying_selection() {
    use sha2::{Digest, Sha256};
    use std::os::unix::fs::DirBuilderExt;
    let profile = Profile::new();
    let path = profile.path().join("config.json");
    let sources = profile.path().join("proxy/sources.json");
    let invoke = |args: &[&str]| profile.command().args(args).output().unwrap();
    let read = || (fs::read(&path).unwrap(), fs::read(&sources).unwrap());
    assert!(invoke(&["init"]).status.success());
    fs::write(profile.path().join("nodes.yaml"),"proxies:\n  - {name: demo, type: ss, server: 192.0.2.1, port: 4000, cipher: aes-128-gcm, password: fixture}\n").unwrap();
    let guard =
        creance::lifecycle::acquire(profile.path().to_str().unwrap(), "keychain-migrate").unwrap();
    let import = [
        "proxy-import",
        "--name",
        "test",
        "--file",
        "nodes.yaml",
        "--select",
        "demo",
    ];
    assert!(!invoke(&import).status.success());
    assert!(
        !sources.exists(),
        "an unadmitted selection cannot partially import"
    );
    drop(guard);
    assert!(invoke(&import[..5]).status.success());
    let original = read();
    assert!(invoke(&["proxy-select", "demo"]).status.success());
    let applied = read();
    let store = creance_proxy::decode_store(&applied.1).unwrap();
    let status = invoke(&["proxy-status"]);
    assert!(status.status.success());
    assert!(!String::from_utf8_lossy(&status.stdout).contains(&store.auth));
    let journal = profile.path().join("proxy/pending-revision");
    let hash = |bytes: &[u8]| hex::encode(Sha256::digest(bytes));
    for complete in [true, false] {
        fs::DirBuilder::new().mode(0o700).create(&journal).unwrap();
        let manifest = serde_json::json!({
            "version":1, "binding":hash(path.canonicalize().unwrap().as_os_str().as_encoded_bytes()),
            "old_config":hash(&original.0),"old_store":hash(&original.1),
            "new_config":hash(&applied.0),"new_store":hash(&applied.1)
        });
        for (name, bytes) in [
            ("intent.json", &serde_json::to_vec(&manifest).unwrap()),
            ("config.before", &original.0),
            ("sources.before", &original.1),
        ] {
            creance_vm::private::write_new_file(&journal.join(name), bytes).unwrap();
        }
        if !complete {
            fs::write(&path, &original.0).unwrap();
        }
        assert!(!invoke(&["proxy-status"]).status.success());
        assert!(invoke(&["proxy-recover"]).status.success());
        assert!(!journal.exists());
        let expected = if complete { &applied } else { &original };
        assert_eq!(&read(), expected);
        assert!(invoke(&["proxy-recover"]).status.success());
        assert_eq!(&read(), expected);
    }
}

#[test]
fn importing_a_second_file_counts_only_the_nodes_from_that_file() {
    let profile = Profile::new();
    for name in ["first", "second"] {
        fs::write(
            profile.path().join("nodes.yaml"),
            format!("proxies:\n  - {{name: {name}, type: ss, server: 192.0.2.1, port: 4000, cipher: aes-128-gcm, password: fixture-password}}\n"),
        )
        .unwrap();
        let run = profile
            .command()
            .args(["proxy-import", "--name", name, "--file", "nodes.yaml"])
            .output()
            .unwrap();
        assert!(
            run.status.success(),
            "{}",
            String::from_utf8_lossy(&run.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&run.stdout).trim(),
            format!("imported 1 nodes from {name}")
        );
    }
    let file = profile.path().join("nodes.yaml");
    fs::File::create(file)
        .unwrap()
        .set_len(creance_proxy::MAX_IMPORT as u64 + 1)
        .unwrap();
    let before = fs::read(profile.path().join("proxy/sources.json")).unwrap();
    let run = profile
        .command()
        .args(["proxy-import", "--name", "large", "--file", "nodes.yaml"])
        .output()
        .unwrap();
    assert!(!run.status.success());
    assert_eq!(
        fs::read(profile.path().join("proxy/sources.json")).unwrap(),
        before
    );
}

#[test]
fn applying_only_a_seed_never_claims_a_configuration_write() {
    let profile = Profile::new();
    assert!(
        profile
            .command()
            .arg("init")
            .output()
            .unwrap()
            .status
            .success()
    );
    let config = profile.path().join("config.json");
    let before = fs::read(&config).unwrap();
    fs::write(
        profile.path().join("declaration.json"),
        r#"{"version":1,"identity_seed":"fixture-only-test-seed"}"#,
    )
    .unwrap();
    let run = profile
        .command()
        .args(["apply", "--file", "declaration.json"])
        .output()
        .unwrap();
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(fs::read(config).unwrap(), before);
    let notes = String::from_utf8_lossy(&run.stdout);
    assert!(notes.contains("身份派生"));
    assert!(!notes.contains("配置已写入"));
}

#[test]
fn apply_does_not_split_an_existing_disk_from_its_identity() {
    let profile = setup_profile();
    existing_disk(&profile);
    fs::write(
        profile.path().join("declaration.json"),
        r#"{"version":1,"identity_seed":"fixture-only-test-seed"}"#,
    )
    .unwrap();
    let before = snapshot(profile.path());
    let run = profile
        .command()
        .args(["apply", "--file", "declaration.json"])
        .output()
        .unwrap();
    assert!(!run.status.success());
    assert!(snapshot(profile.path()) == before);
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[test]
fn fresh_setup_builds_once_and_resumes_without_replacing_the_disk() {
    use creance_vm::qemu::{ARCH, image, runner};
    use std::os::unix::fs::PermissionsExt;
    let profile = setup_profile();
    let root = profile.path();
    let state = root.join("state");
    fs::write(state.join("toolchain-missing"), "old").unwrap();
    let tools = root.join("fixture-tools");
    fs::create_dir(&tools).unwrap();
    for name in [runner::qemu_binary(), "ssh", "pgrep", "curl"] {
        fs::write(tools.join(name), []).unwrap();
    }
    for (name, body) in [
        (
            "ssh-keygen",
            r#"printf dummy > "$8"
printf dummy > "$8.pub""#,
        ),
        (
            "qemu-img",
            r#"printf x >> calls
printf guest > "$6""#,
        ),
    ] {
        let path = tools.join(name);
        fs::write(&path, format!("#!/bin/sh\nset -eu\n{body}\n")).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
    }
    let cached = PathBuf::from(image::base_image_path(state.to_str().unwrap(), ARCH));
    fs::create_dir_all(cached.parent().unwrap()).unwrap();
    fs::write(&cached, b"cached").unwrap();
    let run = profile.command().arg("setup").output().unwrap();
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    let marker = instance_marker(&profile);
    let disk = marker.parent().unwrap().join("disk.qcow2");
    assert_eq!(fs::read(&disk).unwrap(), b"guest");
    assert_eq!(fs::read(root.join("calls")).unwrap(), b"x");
    assert_eq!(
        fs::read(root.join("workspace/user-file")).unwrap(),
        b"host data"
    );
    assert!(!state.join("security-check.json").exists());
    assert!(!state.join("toolchain-missing").exists());
    let (_server, addr) = Server::start(&profile);
    let view = status(addr);
    assert_eq!(view["first_run"]["after_proxy_step"], "up");
    assert_eq!(view["setup_completed"], true);
    let before = snapshot(root);
    assert!(
        !profile
            .command()
            .arg("setup")
            .output()
            .unwrap()
            .status
            .success()
    );
    assert_eq!(post_setup(&profile, addr).0, 409);
    assert!(snapshot(root) == before);
    fs::remove_file(disk).unwrap();
    let view = status(addr);
    assert_eq!(view["first_run"]["resume_step"], "recovery");
    assert_eq!(view["setup_completed"], false);
    assert_eq!(post_setup(&profile, addr).0, 409);
}

#[test]
fn damaged_config_refuses_an_old_setup_request_before_spawning() {
    let profile = setup_profile();
    fs::write(profile.path().join("config.json"), "{").unwrap();
    let (_server, addr) = Server::start(&profile);
    assert!(status(addr)["config_error"].is_string());
    let before = snapshot(profile.path());
    assert_eq!(post_setup(&profile, addr).0, 409);
    assert!(snapshot(profile.path()) == before);
}

#[test]
fn agent_discovery_is_profile_independent_and_lists_real_commands() {
    let home = Profile::new();
    let probe = |name: &str| {
        let output = home
            .command()
            .env("HOME", home.path())
            .env("CLAUDE_CAGE_CONFIG", home.path().join("old.json"))
            .args(["agent", name])
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        assert!(output.stderr.is_empty());
        String::from_utf8(output.stdout).unwrap()
    };
    let raw = probe("capabilities");
    assert_eq!(raw.lines().count(), 1);
    let json: serde_json::Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(json["protocol"], 1);
    assert_eq!(json["status"], "completed");
    let data = &json["data"];
    assert_eq!(data["product"], "creance");
    assert_eq!(data["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(data["os"], std::env::consts::OS);
    assert_eq!(data["arch"], std::env::consts::ARCH);
    let ops = data["operations"].as_array().unwrap();
    for op in [
        "agent capabilities",
        "agent prompt",
        "version",
        "doctor",
        "list",
    ] {
        assert!(ops.iter().any(|v| v == op), "missing {op}");
    }
    let guide = fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../agent.md"))
        .expect("the installer guide must ship with the source");
    for op in ops {
        let args = op.as_str().unwrap();
        assert!(guide.contains(&format!("`{args}`")), "undocumented {args}");
        assert!(
            home.command()
                .env("HOME", home.path())
                .args(args.split_whitespace())
                .arg("--help")
                .output()
                .unwrap()
                .status
                .success(),
            "unsupported command {args}"
        );
    }
    let prompt = probe("prompt");
    assert_eq!(
        prompt,
        include_str!("../../../ui/src/next/install-prompt.txt")
    );
    assert!(prompt.contains("从源码构建前"));
    assert!(prompt.contains("SHA-256"));
    assert!(fs::read_dir(home.path()).unwrap().next().is_none());

    let path = home.path().join("config.json");
    fs::write(&path, "invalid JSON with a private marker").unwrap();
    assert_eq!(probe("capabilities"), raw);
    assert_eq!(probe("prompt"), prompt);
    assert_eq!(
        fs::read_to_string(path).unwrap(),
        "invalid JSON with a private marker"
    );
    for args in [
        vec!["agent"],
        vec!["agent", "install"],
        vec!["agent", "capabilities", "--file", "config.json"],
    ] {
        let output = home
            .command()
            .env("HOME", home.path())
            .args(args)
            .output()
            .unwrap();
        assert!(!output.status.success());
        assert!(output.stdout.is_empty());
    }
    assert_eq!(fs::read_dir(home.path()).unwrap().count(), 1);
}
