use super::*;
use crate::escape;
use creance_gate::gate;
use creance_net::egress::Egress;
use creance_vm::running;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::time::Instant;

pub fn cmd_init() -> i32 {
    let path = config::config_path();
    let parent = Path::new(&path)
        .parent()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|| ".".to_owned());
    if let Err(e) = creance_vm::private::ensure_private_dir(&parent) {
        return fail(e.to_string());
    }
    // 防越权层：安装期属主绑定——记录创建者 uid，越权者拿着目录也
    // 会被 access-owner-bound 探针判离。
    let _ = creance_vm::private::record_owner(&parent);
    let bytes = match serde_json::to_vec_pretty(&config::default_config()) {
        Ok(b) => b,
        Err(e) => return fail(e.to_string()),
    };
    match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)
    {
        Ok(mut f) => {
            use std::io::Write;
            if let Err(e) = f.write_all(&bytes) {
                return fail(e.to_string());
            }
            println!("Profile created: {path}");
            0
        }
        Err(e) => fail(e.to_string()),
    }
}

pub fn cmd_check() -> i32 {
    let path = config::config_path();
    let cfg = match config::load(&path) {
        Ok(c) => c,
        Err(e) => return fail(e),
    };
    let egress = match cfg
        .resolved_proxy_url()
        .and_then(|u| Egress::new(&u, &cfg.dns_url))
    {
        Ok(e) => e,
        Err(e) => return fail(e),
    };
    match creance_net::egress::request(
        &egress,
        "GET",
        CHECK_URL,
        creance_net::egress::HttpOpts::get(creance_net::egress::NEUTRAL_UA),
        Instant::now() + CHECK_BUDGET,
    ) {
        Ok(r) if r.status == 200 => {
            println!("Proxy transport OK. Guest traffic still requires VM acceptance checks.");
            // B 类 L3：出口 IP 信誉咨询——数据中心标记对平台风控是
            // 高疑信号。纯 advisory：取不到证据不阻塞任何东西。
            let deadline = Instant::now() + CHECK_BUDGET;
            if let Ok((sample, _)) = creance_net::trace::sample_pair(&egress, deadline) {
                println!("exit: {} ({})", sample.ip, sample.country);
            }
            match creance_net::trace::reputation(&egress, deadline) {
                Ok(rep) => println!("exit reputation: {}", rep.verdict()),
                Err(_) => println!("exit reputation: 未取得（不影响传输判定）"),
            }
            0
        }
        Ok(r) => fail(format!("proxy check returned HTTP {}", r.status)),
        Err(_) => fail("proxy transport check failed (no direct fallback)".to_owned()),
    }
}

pub fn cmd_gate(open: bool) -> i32 {
    let profile = profile();
    let instance = instance();
    let instance_dir =
        creance_vm::paths::join(&creance_vm::vm::instances_root(&profile), &instance);
    let outcome = if open {
        crate::gateopen::gate_open_flow(&profile, &instance)
    } else {
        gate::close_and_remove(&profile, &instance_dir, proxy_store_port(&profile))
            .map(|_| "closed".to_owned())
    };
    match outcome {
        Ok(msg) => {
            println!("gate: {msg}");
            0
        }
        Err(e) => fail(e),
    }
}

fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn transport_escape_item(detail: String) -> crate::api::SecurityCheckItem {
    crate::api::SecurityCheckItem {
        id: "transport".to_owned(),
        layer: "transport".to_owned(),
        outcome: crate::api::SecurityOutcome::Escaped,
        detail,
    }
}

fn existing_stopped_instance(profile: &str, instance: &str) -> bool {
    std::path::Path::new(&creance_vm::vm::instance_marker(profile, instance)).exists()
        && !creance_vm::vm::instance_running(profile, instance)
}

fn invalidate_setup_state(profile: &str) -> Result<(), String> {
    let state = creance_vm::vm::state_dir(profile);
    for stale in [
        "environment-ready",
        "fingerprint.txt",
        "security-check.json",
    ] {
        let path = creance_vm::paths::join(&state, stale);
        match std::fs::remove_file(&path) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("cannot invalidate {stale}: {e}")),
        }
    }
    Ok(())
}

pub fn cmd_escape_test() -> i32 {
    let profile = profile();
    let config_path = config::config_path();
    let instance = instance();
    let instance_exists =
        std::path::Path::new(&creance_vm::vm::instance_marker(&profile, &instance)).exists();
    if existing_stopped_instance(&profile, &instance) {
        // A stopped environment cannot be fully probed. Refuse before writing
        // anything so a host-only partial run can never launder the previous
        // full report into a green one.
        eprintln!(
            "实例 {instance} 已创建但未运行；先 `creance up`，再运行 escape-test（保留上一次安全检查报告）"
        );
        return 1;
    }
    // Host-side probes first: they need no VM.
    let probes = escape::host_probes(&profile, &config_path);
    let mut items = escape::host_items(&probes);
    let mut code = escape::probe_lines(&probes);
    // In-guest probes when the environment exists: stage the script and run
    // it through the VM shell. The flag file on the host is the oracle.
    if instance_exists {
        let flag = format!("{}.escape-flag", creance_vm::vm::environment_dir(&profile));
        // The flag is the oracle: it must exist on the host for the guest
        // probe to have anything to look for. Without it fs-flag-readable
        // was a vacuous PASS (F-068).
        let store = creance_proxy::load(&profile).ok();
        let guest = creance_vm::guestprofile::Profile::load_or_create(&profile).ok();
        let script = escape::guest_script(
            &flag,
            // No store → no managed route → proxy-path reports SKIP,
            // not a false ESCAPE (the tunnel target legitimately does
            // not exist).
            store.as_ref().map(|s| (s.auth.as_str(), s.port)),
            &guest.map(|g| g.username).unwrap_or_default(),
        );
        match creance_vm::vm::guest_script(&profile, &instance, &script) {
            Ok(stdout) => {
                // F-062: the transport is under guest control (Ubuntu's
                // patched bash sources ~/.bashrc for non-interactive ssh
                // sessions — rc files can swallow or forge output). A
                // missing probe line is therefore NOT a pass: every probe
                // the script defines must answer, with a known verdict.
                let expected: Vec<&str> = script
                    .lines()
                    .filter_map(|l| {
                        l.split_once("echo \"PROBE ")
                            .and_then(|(_, rest)| rest.split('"').next())
                            // The first token after "PROBE " is the id;
                            // the rest of the literal is the verdict.
                            .and_then(|id| id.split_whitespace().next())
                    })
                    // Only fully literal ids: the socket loop's
                    // `sock-$s` is a parameterized emit site, not a
                    // statically knowable probe name. (F-064 removed
                    // the probe() helper — every probe now emits
                    // literally and lands in this net.)
                    .filter(|id| !id.contains('$'))
                    .collect();
                let mut missing = Vec::new();
                for id in &expected {
                    let answered = stdout
                        .lines()
                        // The answer is the second whitespace token — a
                        // substring match would let `PROBE x` spoof `PROBE xy`.
                        .any(|l| l.split_whitespace().nth(1) == Some(*id));
                    if !answered {
                        missing.push(*id);
                    }
                }
                if !missing.is_empty() {
                    println!(
                        "PROBE transport ESCAPE — 探针行缺失（传输可能被 guest 致盲）：{missing:?}"
                    );
                    items.push(transport_escape_item(format!("探针行缺失：{missing:?}")));
                    code = 1;
                }
                for line in stdout.lines() {
                    println!("{line}");
                }
                let (guest_items, conflicts) =
                    escape::collect_guest_probe_items(&stdout, &expected);
                if guest_items
                    .iter()
                    .any(|item| matches!(item.outcome, crate::api::SecurityOutcome::Escaped))
                {
                    code = 1;
                }
                if !conflicts.is_empty() {
                    items.push(transport_escape_item(format!(
                        "guest 探针输出不可信：{}",
                        conflicts.join("；")
                    )));
                    code = 1;
                }
                items.extend(guest_items);
            }
            Err(e) => {
                eprintln!("cannot run in-guest probes: {e}");
                items.push(transport_escape_item(format!("无法运行 guest 内探针：{e}")));
                code = 1;
            }
        }
        // The flag was placed (or attempted) inside guest_script itself;
        // removing it unconditionally is harmless when it never landed.
        let _ = std::fs::remove_file(&flag);
    } else {
        println!("⏭️  guest-probes  [guest] (environment not running)");
        items.push(crate::api::SecurityCheckItem {
            id: "guest-probes".to_owned(),
            layer: "guest".to_owned(),
            outcome: crate::api::SecurityOutcome::NotEnforced,
            detail: "环境未运行，guest 内探针未执行".to_owned(),
        });
    }
    let report = escape::security_report(items, code == 0, unix_now());
    if let Err(e) = escape::persist_report(&profile, &report) {
        eprintln!("cannot persist security check report: {e}");
        code = 1;
    }
    escape::print_summary(report.escaped, report.not_enforced, code);
    code
}

pub fn cmd_setup(memory: u32, cpus: u32) -> i32 {
    let path = config::config_path();
    creance_vm::vm::write_setup_progress(&profile(), "validating");
    let cfg = match config::load(&path) {
        Ok(c) => c,
        Err(e) => return fail(e),
    };
    let profile = profile();
    let _lifecycle = match crate::lifecycle::acquire(&profile, "setup") {
        Ok(g) => g,
        Err(e) => return fail(e),
    };
    let instance = instance();
    let guest = match creance_vm::guestprofile::Profile::load_or_create(&profile) {
        Ok(g) => g,
        Err(e) => return fail(e),
    };
    let options = creance_vm::vm::SetupOptions {
        memory_gib: memory,
        cpus,
        disk_gib: 24,
        workspace: creance_vm::vm::environment_dir(&profile),
        // "auto" follows the observed exit at gate-open time; the
        // provision-time guest env still needs a concrete IANA name, so
        // the neutral baseline stands in until the first observation.
        timezone: if cfg.timezone == "auto" {
            "Etc/UTC".to_owned()
        } else {
            cfg.timezone.clone()
        },
        locale: cfg.locale.clone(),
        browser_language: cfg.browser_language.clone(),
        guest,
    };
    // The environment dir may not exist yet (fresh profile, the
    // `<profile>-downloads` fallback) — Lima warns on a missing mount
    // source and QEMU's share is just as dead. Materialize it before
    // the backend sees the path.
    creance_vm::vm::write_setup_progress(&profile, "preparing");
    if let Err(e) = std::fs::create_dir_all(&options.workspace) {
        return fail(format!(
            "cannot create environment dir {}: {e}",
            options.workspace
        ));
    }
    // 防越权层：既有 profile 首次 setup 时补记属主绑定。
    let _ = creance_vm::private::record_owner(&profile);
    // F-051: setup on an existing instance rebuilds it — the backend's
    // create refuses to touch a live directory, and every "re-run setup"
    // guidance (drift, promise changes) depends on this path existing.
    // The VM disk goes; the host workspace does not.
    let had_instance = Path::new(&creance_vm::vm::instance_marker(&profile, &instance)).exists();
    if had_instance {
        creance_vm::vm::write_setup_progress(&profile, "rebuilding");
        println!("rebuilding existing instance {instance} (VM disk replaced; workspace untouched)");
        let code = creance_vm::vm::delete(&profile, &instance);
        if code != 0 {
            return fail(format!(
                "cannot remove the existing instance {instance}; run `creance stop` first"
            ));
        }
    }
    // A setup is a new disk and a new fingerprint promise. Invalidate the
    // completed-up marker before building it: if creation dies halfway, the
    // old marker must not keep routing the user into the legacy workbench.
    if let Err(e) = invalidate_setup_state(&profile) {
        return fail(e);
    }
    creance_vm::vm::write_setup_progress(&profile, "creating");
    let code = creance_vm::vm::setup_instance(&profile, &instance, &options);
    if code == 0 {
        creance_vm::vm::write_setup_progress(&profile, "finalizing");
        // F-033: the fingerprint the VM was promised at creation. The
        // escape probe compares the live config against this snapshot —
        // drift after a config change means the VM and profile disagree
        // (re-run setup after `creance stop` to re-pin).
        let stamp =
            creance_vm::paths::join(&creance_vm::vm::state_dir(&profile), "fingerprint.txt");
        // F-049: a silently missing stamp permanently disarms the drift
        // check — failing to write it fails the setup.
        if let Err(e) = std::fs::write(&stamp, cfg.guest_fingerprint()) {
            return fail(format!("cannot write fingerprint stamp: {e}"));
        }
        creance_vm::vm::write_setup_progress(&profile, "done");
        println!("instance {instance} created; run `creance up` to start it");
    }
    code
}

pub fn cmd_stop(keep_proxy: bool) -> i32 {
    let profile = profile();
    let _lifecycle = match crate::lifecycle::acquire(&profile, "stop") {
        Ok(g) => g,
        Err(e) => return fail(e),
    };
    let code = creance_vm::vm::stop_vm(&profile, &instance());
    // F-019: the gate retires by its record going away — close over the
    // socket if a daemon still serves, remove the record either way, and
    // cut the tunnel now (close_and_remove does all three).
    let _ = gate::close_and_remove(&profile, &gate_instance_dir(), proxy_store_port(&profile));
    if code == 0 && !keep_proxy {
        let _ = gate::close_gates(&profile);
        return cmd_simple(|| creance_proxy::service::stop(&profile));
    }
    code
}

/// Guest 认证桥材料下发：cage-gate.json 由 daemon 异步写出——轮询到
/// 出现再经 ssh 落 `~/.creance-gate`（0600：bridge 端口 + bearer）。
/// token 逐次轮换不进 provision，只能走这条信道。
fn sync_guest_gate(profile: &str, instance: &str, instance_dir: &str) {
    for _ in 0..40 {
        if let Ok(client) = gate::GateClient::open(instance_dir)
            && client.record.tcp_port != 0
            && creance_vm::vm::guest_script(
                profile,
                instance,
                &format!(
                    "umask 077; printf '%s\\n%s\\n' '{}' '{}' > \"$HOME/.creance-gate\"",
                    client.record.tcp_port, client.record.token
                ),
            )
            .is_ok()
        {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
}

pub fn cmd_up() -> i32 {
    let path = config::config_path();
    let cfg = match config::load(&path) {
        Ok(c) => c,
        Err(e) => return fail(e),
    };
    let profile = profile();
    let _lifecycle = match crate::lifecycle::acquire(&profile, "up") {
        Ok(g) => g,
        Err(e) => return fail(e),
    };
    if let Err(e) = running::check_running(&creance_vm::vm::instances_root(&profile), &cfg) {
        return fail(e);
    }
    // F-044/F-052: the stamp records what the guest was provisioned with,
    // and a bare backend start never re-provisions. Any stamp read
    // failure (missing, unreadable, a directory) refuses `up` — a missing
    // stamp used to skip the check, and starting a nonexistent instance
    // must never end in an unprovisioned VM behind a green exit code.
    let stamp = creance_vm::paths::join(&creance_vm::vm::state_dir(&profile), "fingerprint.txt");
    match std::fs::read_to_string(&stamp) {
        Ok(pinned) if pinned.trim() == cfg.guest_fingerprint() => {}
        Ok(_) => {
            return fail(
                "guest 环境（时区/语言）自创建以来已变更，且启动不会重新供给；请先 creance stop 再 creance setup 重建环境"
                    .to_owned(),
            )
        }
        Err(_) => {
            return fail(
                "fingerprint 戳缺失或不可读（应由 creance setup 写入）；拒绝启动，请先 creance stop 再 creance setup 重建环境"
                    .to_owned(),
            )
        }
    }
    let instance = instance();
    // F-052's template trap: only an instance this profile set up may be
    // started — a bare start of an unknown name must refuse, not invent.
    if !Path::new(&creance_vm::vm::instance_marker(&profile, &instance)).exists() {
        return fail(format!(
            "实例 {instance} 不存在（未 setup 或已被删除）；拒绝启动，请先 creance setup"
        ));
    }
    let mut code = creance_vm::vm::up(&profile, &instance);
    if code == 0 {
        let instance_dir =
            creance_vm::paths::join(&creance_vm::vm::instances_root(&profile), &instance);
        // F-059's universal guard: whatever the backend did on THIS boot,
        // the guest must not reach the internet directly. Behavior, not
        // artifacts — a missing boot replay (or a backend that stopped
        // replaying) fails `up` loudly instead of shipping an open VM.
        // F-099/F-100: probe, verdict, sealed token and marker are one
        // creance-vm call; no forgeable intermediate exists here.
        let verify = || creance_vm::gateprobe::verify_and_mark(&profile, &instance);
        let wrote = match verify() {
            Ok(wrote) => {
                if wrote {
                    println!("供给完成——首次 provisioning 防线验证通过");
                }
                wrote
            }
            Err(e) => return fail(e),
        };

        // Sealed runtime requests are two real boots by design: the first
        // boot must use NAT+IP because provisioning itself installs the
        // boot-time sshwire unit; only after the egress proof and marker can
        // we stop that temporary boot and reboot without the upstream NIC.
        #[cfg(target_os = "linux")]
        let seal_requested = matches!(
            creance_vm::qemu::runner::requested_runtime_network(),
            Ok(creance_vm::runtime::RuntimeNetworkMode::None)
        );
        #[cfg(not(target_os = "linux"))]
        let seal_requested = false;
        // Recovery matters as much as the happy path: a crash after the
        // marker but before the reboot must not strand the environment in
        // the temporary NAT shape merely because the next verify call did
        // not write the marker again.
        #[cfg(target_os = "linux")]
        let unsealed_boot =
            creance_vm::runtime::live_boot_contract(&instance_dir).is_some_and(|contract| {
                contract.network_mode == creance_vm::runtime::RuntimeNetworkMode::Nat.as_str()
            });
        #[cfg(not(target_os = "linux"))]
        let unsealed_boot = false;
        if seal_requested && (wrote || unsealed_boot) {
            println!("正在 seal：停止临时 provisioning NAT，并以无运行时网卡形态重启");
            let stop_code = creance_vm::vm::stop_vm(&profile, &instance);
            if stop_code != 0 {
                return fail(
                    "首次供给已完成，但临时 NAT boot 无法停止；未进入 seal reboot".to_owned(),
                );
            }
            code = creance_vm::vm::up(&profile, &instance);
            if code != 0 {
                return code;
            }
            // The sealed boot is a different network topology, so the first
            // boot's egress proof is not enough. Re-run the behavioral guard;
            // the marker already exists and this call is evidence, not arming.
            if let Err(e) = verify() {
                return fail(e);
            }
        }

        // 0.4: the gate owns the wire now — Closed gate = tunnel down. Raise
        // it only on the final boot shape: during seal/reboot the temporary
        // provisioning boot must not leave a daemon/transport behind.
        let port = creance_proxy::load(&profile)
            .map(|s| s.port)
            .unwrap_or(creance_proxy::DEFAULT_PORT);
        if let Err(e) = gate::spawn_daemon(&profile, &instance, &path, &instance_dir, port) {
            eprintln!("warning: gate daemon not raised: {e}");
            if let Err(e) = creance_vm::tunnel::ensure(&profile, &instance, port) {
                eprintln!("warning: guest tunnel not established: {e}");
            }
        }
        let _ = running::record_running(&instance_dir, &cfg);
        sync_guest_gate(&profile, &instance, &instance_dir);
        // First-run routing needs one durable fact: this environment has
        // completed the full up pipeline at least once. The marker is not a
        // liveness signal (stop must not remove it); it only ends onboarding.
        let state_dir = creance_vm::vm::state_dir(&profile);
        if let Err(e) = std::fs::create_dir_all(&state_dir).and_then(|_| {
            std::fs::write(
                creance_vm::paths::join(&state_dir, "environment-ready"),
                b"ok\n",
            )
        }) {
            return fail(format!("cannot write environment readiness marker: {e}"));
        }
        println!(
            "Environment is up. The guest's only route out is the managed core (`creance escape-test` proves it)."
        );
    }
    code
}

pub fn cmd_oauth() -> i32 {
    let profile = profile();
    let instance = instance();
    // The channel is an ssh -L forward into the guest's loopback Xvnc
    // plus the ephemeral display stack `creance-oauth` runs. Everything
    // tears down when this command exits — nothing outlives the session.
    // STRICT-REVIEW §5.3: websockify/noVNC web 面已移除——CLI 路径用裸
    // RFB 转发，配原生 VNC 客户端（macOS: open vnc://…）；浏览器内嵌
    // 桌面走 serve 的 Rust WS 桥。
    let target = match creance_vm::vm::ssh_target(&profile, &instance) {
        Ok(t) => t,
        Err(e) => return fail(e),
    };
    // Guest side is fixed 127.0.0.1:5900 (Xvnc RFB); the HOST side takes
    // any free loopback port — a fixed one collides with unrelated listeners.
    let local_port = match std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)) {
        Ok(l) => l.local_addr().map(|a| a.port()).unwrap_or(0),
        Err(e) => return fail(format!("cannot allocate a local port: {e}")),
    };
    let mut fwd = std::process::Command::new("ssh");
    if let Err(e) = creance_vm::vm::apply_ssh_options(&mut fwd, &target) {
        return fail(e);
    }
    let mut child = match fwd
        .arg("-o")
        .arg("StrictHostKeyChecking=yes")
        .arg("-o")
        .arg("ExitOnForwardFailure=yes")
        .arg("-N")
        .arg("-L")
        .arg(format!("127.0.0.1:{local_port}:127.0.0.1:5900"))
        .arg("127.0.0.1")
        .stdin(std::process::Stdio::null())
        .spawn()
    {
        Ok(c) => c,
        Err(e) => return fail(format!("cannot spawn ssh forward: {e}")),
    };
    std::thread::sleep(std::time::Duration::from_millis(500));
    match child.try_wait() {
        Ok(Some(_)) => return fail("ssh forward exited immediately".to_owned()),
        Ok(None) => {}
        Err(e) => return fail(format!("ssh forward: {e}")),
    }
    if let Err(e) =
        creance_vm::vm::guest_script(&profile, &instance, "sh /usr/local/bin/creance-oauth start")
    {
        let _ = child.kill();
        return fail(e);
    }
    println!(
        "OAuth 通道已开：用 VNC 客户端连接 vnc://127.0.0.1:{local_port}（macOS 可直接 open vnc://127.0.0.1:{local_port}）；浏览器内嵌桌面请用 creance serve 的工作台"
    );
    println!("完成验证后回车，通道即销毁（X 桌面、浏览器全部回收）");
    let mut line = String::new();
    let _ = std::io::stdin().read_line(&mut line);
    let _ =
        creance_vm::vm::guest_script(&profile, &instance, "sh /usr/local/bin/creance-oauth stop");
    let _ = child.kill();
    let _ = child.wait();
    println!("oauth channel torn down");
    0
}

pub fn cmd_shell(command: Vec<String>) -> i32 {
    let path = config::config_path();
    let cfg = match config::load(&path) {
        Ok(c) => c,
        Err(e) => return fail(e),
    };
    let profile = profile();
    if let Err(e) = running::check_running(&creance_vm::vm::instances_root(&profile), &cfg) {
        return fail(e);
    }
    let instance = instance();
    let refs: Vec<&str> = command.iter().map(String::as_str).collect();
    creance_vm::vm::shell(&profile, &instance, &refs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn setup_invalidation_removes_stale_security_evidence() {
        let root = std::env::temp_dir().join(format!(
            "creance-invalidate-test-{}-{}",
            std::process::id(),
            creance_vm::token()[..8].to_owned()
        ));
        let profile = root.to_string_lossy().into_owned();
        let state = creance_vm::vm::state_dir(&profile);
        std::fs::create_dir_all(&state).unwrap();
        for name in [
            "environment-ready",
            "fingerprint.txt",
            "security-check.json",
        ] {
            std::fs::write(creance_vm::paths::join(&state, name), b"stale").unwrap();
        }
        std::fs::write(
            creance_vm::paths::join(&state, "exit-evidence.json"),
            b"keep",
        )
        .unwrap();
        invalidate_setup_state(&profile).unwrap();
        for name in [
            "environment-ready",
            "fingerprint.txt",
            "security-check.json",
        ] {
            assert!(!Path::new(&creance_vm::paths::join(&state, name)).exists());
        }
        assert!(Path::new(&creance_vm::paths::join(&state, "exit-evidence.json")).exists());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn stopped_instance_detection_requires_a_marker() {
        let root = std::env::temp_dir().join(format!(
            "creance-stopped-test-{}-{}",
            std::process::id(),
            creance_vm::token()[..8].to_owned()
        ));
        let profile = root.to_string_lossy().into_owned();
        let workspace = creance_vm::vm::environment_dir(&profile);
        let instance = creance_vm::vm::instance_name(&profile, &workspace);
        assert!(!existing_stopped_instance(&profile, &instance));
        let marker = creance_vm::vm::instance_marker(&profile, &instance);
        std::fs::create_dir_all(Path::new(&marker).parent().unwrap()).unwrap();
        std::fs::write(&marker, b"{}").unwrap();
        assert!(existing_stopped_instance(&profile, &instance));
        std::fs::remove_dir_all(&root).unwrap();
    }
}
