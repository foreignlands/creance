use super::*;
use crate::escape;
use crate::lifecycle::{Category, Environment, Failure, Operation, Stage, Target};
use creance_gate::gate;
use creance_net::egress::Egress;
use creance_vm::running;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::time::Instant;

pub fn cmd_init() -> i32 {
    crate::lifecycle::run_cli(Operation::Init)
}

pub(super) fn init_at(target: &Target) -> Result<(), Failure> {
    let path = &target.config_path;
    let parent = &target.profile;
    let storage =
        |e: std::io::Error| Failure::new(Stage::Validate, Category::Storage, e.to_string());
    let bytes = serde_json::to_vec_pretty(&config::default_config())
        .map_err(|e| Failure::new(Stage::Validate, Category::Internal, e.to_string()))?;
    if Path::new(path).symlink_metadata().is_ok() {
        return Err(Failure::new(
            Stage::Validate,
            Category::Conflict,
            "配置已存在，已保留原文件。",
        ));
    }
    creance_vm::private::ensure_private_dir(parent).map_err(storage)?;
    use std::io::Write;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
        .map_err(storage)?;
    file.write_all(&bytes).map_err(storage)?;
    let _ = creance_vm::private::record_owner(parent);
    println!("Profile created: {path}");
    Ok(())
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
    let env = Environment::current();
    let profile = env.profile();
    let instance = instance_of(profile);
    let instance_dir = creance_vm::paths::join(&creance_vm::vm::instances_root(profile), &instance);
    if !open {
        return match gate::close_and_remove(profile, &instance_dir, proxy_store_port(profile)) {
            Ok(()) => {
                println!("gate: closed");
                0
            }
            Err(e) => fail(e),
        };
    }
    // F-144: an open gate only says the HOST's evidence passed. The wire
    // line says what the guest itself confirmed, and the exit is 0 only
    // when the guest confirmed its own route out.
    match crate::gateopen::gate_open_flow(profile, env.config_path(), &instance) {
        Ok(opened) => {
            println!("gate: {}", opened.message);
            println!("{}", opened.wire_line());
            i32::from(opened.wire.state != gate::WireState::Ready)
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

fn instance_not_confirmed_running(profile: &str, instance: &str) -> bool {
    std::path::Path::new(&creance_vm::vm::instance_marker(profile, instance)).exists()
        && !creance_vm::vm::instance_running(profile, instance)
}

fn invalidate_setup_state(profile: &str) -> Result<(), String> {
    remove_setup_records(profile, &["security-check.json", "toolchain-missing"])
}

fn remove_setup_records(profile: &str, names: &[&str]) -> Result<(), String> {
    let state = creance_vm::vm::state_dir(profile);
    for stale in names {
        let path = creance_vm::paths::join(&state, stale);
        match std::fs::remove_file(&path) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("cannot invalidate {stale}: {e}")),
        }
    }
    Ok(())
}

/// How long the in-guest probes of the escape test may take. They carry
/// their own timeouts, which add up to about forty seconds on a network
/// that does not answer — past what a guest command gets by default.
const ESCAPE_BUDGET: std::time::Duration = std::time::Duration::from_secs(120);

/// How long one try at landing the gate material in the guest may take.
const GATE_SYNC_BUDGET: std::time::Duration = std::time::Duration::from_secs(5);

/// How long `up` goes on asking for it, tries and pauses together. A guest
/// that is not ready yet answers each try at once, so this is some forty
/// tries half a second apart. A guest that holds the script costs the whole
/// budget per try: the session user can leave a FIFO with no reader where
/// the file lands, and a loop counted in tries then kept `up` for 223
/// seconds (measured on a real machine, 2026-12-14), holding the
/// lifecycle lock the while. The window is what bounds that.
const GATE_SYNC_WINDOW: std::time::Duration = std::time::Duration::from_secs(20);

pub fn cmd_escape_test() -> i32 {
    crate::lifecycle::run_cli(Operation::SecurityCheck)
}

/// One security check of a profile: the host's probes, then the guest's when
/// the environment exists (the flag file on the host is the oracle). The
/// report is persisted; the answer is the code the CLI exits with, and the
/// lines are printed as the CLI always printed them. serve runs this same
/// function on a thread of its own — one check, one reading.
pub(super) fn security_check(target: &Target) -> Result<(), Failure> {
    let profile = target.profile.clone();
    let instance = target.instance.clone();
    let instance_exists =
        std::path::Path::new(&creance_vm::vm::instance_marker(&profile, &instance)).exists();
    if instance_not_confirmed_running(&profile, &instance) {
        // A stopped environment cannot be fully probed. Refuse before writing
        // anything so a host-only partial run can never launder the previous
        // full report into a green one.
        return Err(Failure::new(
            Stage::Check,
            Category::Backend,
            format!("无法确认实例 {instance} 正在运行，请先核对运行状态（保留上一次安全检查报告）"),
        ));
    }
    // Only provisioning may mint this account. A check of an existing disk
    // needs its original identity before it can replace the last report.
    let guest = if instance_exists {
        let Ok(Some(profile)) = creance_vm::guestprofile::Profile::load(&profile) else {
            return Err(Failure::new(
                Stage::Validate,
                Category::Recovery,
                "无法读取原客机身份，请先恢复原有配置。已保留上一次安全检查报告。",
            ));
        };
        Some(profile)
    } else {
        None
    };
    // Host-side probes first: they need no VM.
    let probes = escape::host_probes(&profile, &target.config_path);
    let mut items = escape::host_items(&probes);
    let mut code = escape::probe_lines(&probes);
    // In-guest probes when the environment exists: stage the script and run
    // it through the VM shell. The flag file on the host is the oracle.
    if let Some(guest) = guest {
        let flag = format!("{}.escape-flag", target.workspace);
        // The flag is the oracle: it must exist on the host for the guest
        // probe to have anything to look for. Without it fs-flag-readable
        // was a vacuous PASS (F-068).
        let store = creance_proxy::load(&profile).ok();
        let script = escape::guest_script(
            &flag,
            // No store → no managed route → proxy-path reports SKIP,
            // not a false ESCAPE (the tunnel target legitimately does
            // not exist).
            store.as_ref().map(|s| (s.auth.as_str(), s.port)),
            &guest.username,
        );
        match creance_vm::vm::guest_script_within(&profile, &instance, &script, ESCAPE_BUDGET) {
            Ok(stdout) => {
                // F-062: the transport is under guest control (Ubuntu's
                // patched bash sources ~/.bashrc for non-interactive ssh
                // sessions — rc files can swallow or forge output). A
                // missing probe line is therefore NOT a pass: every probe
                // the script defines must answer, with a known verdict.
                // The rc files themselves are closed at the source since
                // N8 (provision: PermitUserRC no, login shell /bin/sh);
                // the reading stays fail-closed all the same.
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
        escape::print_summary(report.escaped, report.not_enforced, 1);
        return Err(Failure::new(
            Stage::Check,
            Category::Storage,
            format!("cannot persist security check report: {e}"),
        ));
    }
    escape::print_summary(report.escaped, report.not_enforced, code);
    if code != 0 {
        return Err(Failure::new(
            Stage::Check,
            Category::Backend,
            "安全检查未通过，请核对探针结果。",
        )
        .with_code(code));
    }
    Ok(())
}

pub fn cmd_setup(memory: u32, cpus: u32) -> i32 {
    crate::lifecycle::run_cli(Operation::Setup { memory, cpus })
}

impl Target {
    pub(super) fn options(
        &self,
        memory: u32,
        cpus: u32,
        cfg: &config::Config,
        guest: creance_vm::guestprofile::Profile,
    ) -> creance_vm::vm::SetupOptions {
        creance_vm::vm::SetupOptions {
            memory_gib: memory,
            cpus,
            disk_gib: 24,
            workspace: self.workspace.clone(),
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
        }
    }

    pub(super) fn run(self, memory: u32, cpus: u32) -> Result<(), Failure> {
        self.provision(memory, cpus, creance_vm::vm::setup_instance)
    }

    pub(super) fn provision(
        self,
        memory: u32,
        cpus: u32,
        create: impl FnOnce(&str, &str, &creance_vm::vm::SetupOptions) -> i32,
    ) -> Result<(), Failure> {
        if !self.still_empty() {
            return Err(Failure::new(
                Stage::Validate,
                Category::Recovery,
                creation::RECOVERY,
            ));
        }
        let profile = self.profile.as_str();
        let instance = self.instance.as_str();
        let cfg = config::load(&self.config_path)
            .map_err(|e| Failure::new(Stage::Validate, Category::Configuration, e))?;
        // Reject the shared directory before creating a guest identity,
        // writing setup progress, or materializing the workspace.
        #[cfg(target_os = "linux")]
        creance_vm::qemu::checked_workspace(&self.workspace)
            .map_err(|e| Failure::new(Stage::Validate, Category::Configuration, e))?;
        creance_vm::vm::write_setup_progress(profile, "validating");
        let guest = creance_vm::guestprofile::Profile::load_or_create(profile)
            .map_err(|e| Failure::new(Stage::Validate, Category::Storage, e))?;
        let options = self.options(memory, cpus, &cfg, guest);
        // The environment dir may not exist yet (fresh profile, the
        // `<profile>-downloads` fallback) — Lima warns on a missing mount
        // source and QEMU's share is just as dead. Materialize it before
        // the backend sees the path.
        creance_vm::vm::write_setup_progress(profile, "preparing");
        std::fs::create_dir_all(&options.workspace).map_err(|e| {
            Failure::new(
                Stage::Workspace,
                Category::Storage,
                format!("cannot create environment dir {}: {e}", options.workspace),
            )
        })?;
        // 防越权层：既有 profile 首次 setup 时补记属主绑定。
        let _ = creance_vm::private::record_owner(profile);
        if !self.still_empty() {
            return Err(Failure::new(
                Stage::Validate,
                Category::Recovery,
                creation::RECOVERY,
            ));
        }
        creance_vm::vm::write_setup_progress(profile, "creating");
        let code = create(profile, instance, &options);
        if code != 0 {
            return Err(
                Failure::new(Stage::CreateDisk, Category::Backend, "虚拟机创建失败。")
                    .with_code(code),
            );
        }
        creance_vm::vm::write_setup_progress(profile, "finalizing");
        // A new disk must not inherit a previous disk's checks. Never
        // erase a stamp or a ready marker on the create-only path.
        invalidate_setup_state(profile)
            .map_err(|e| Failure::new(Stage::Finalize, Category::Storage, e))?;
        // F-033: the fingerprint the VM was promised at creation. The
        // escape probe compares the live config against this snapshot —
        // drift after a config change means the VM and profile disagree
        // (restore the original guest settings before resuming).
        let stamp = creance_vm::paths::join(&creance_vm::vm::state_dir(profile), "fingerprint.txt");
        // F-049: a silently missing stamp permanently disarms the drift
        // check — failing to write it fails the setup.
        use std::io::Write;
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&stamp)
            .and_then(|mut f| f.write_all(cfg.guest_fingerprint().as_bytes()))
            .map_err(|e| {
                Failure::new(
                    Stage::Finalize,
                    Category::Storage,
                    format!("cannot write fingerprint stamp: {e}"),
                )
            })?;
        creance_vm::vm::write_setup_progress(profile, "done");
        println!("instance {instance} created; run `creance up` to start it");
        Ok(())
    }
}

pub fn cmd_stop(keep_proxy: bool) -> i32 {
    crate::lifecycle::run_cli(Operation::Stop { keep_proxy })
}

/// Deliver only the authenticated daemon's control material. If the
/// record changes, never pick up the successor's token on a retry.
fn sync_guest_gate(profile: &str, instance: &str, daemon: &gate::BoundGate) -> bool {
    until_taken(
        GATE_SYNC_WINDOW,
        || {
            daemon
                .control_material()
                .is_ok_and(|(port, token)| gate_material_taken(profile, instance, port, token))
        },
        || std::thread::sleep(std::time::Duration::from_millis(500)),
        std::time::Instant::now,
    )
}

/// Asks until `taken` says so or `window` of `now` has passed, pausing
/// between tries; `true` the moment `taken` says so. The bound is time,
/// not a number of tries: a try is bounded by its own budget, and forty
/// tries that each use all of it are minutes. No try starts once the
/// window is over; the one under way then is not cut, so the longest this
/// waits is the window plus one try. `now` is a parameter so that a test
/// can hold the clock.
fn until_taken(
    window: std::time::Duration,
    mut taken: impl FnMut() -> bool,
    mut pause: impl FnMut(),
    mut now: impl FnMut() -> std::time::Instant,
) -> bool {
    let until = now() + window;
    while now() < until {
        if taken() {
            return true;
        }
        pause();
    }
    false
}

/// Whether the guest has the gate's control material: the landing every
/// push uses (F-150), judged by the script's own exit. A transport that
/// comes back at once because the guest is not ready yet has said nothing
/// (F-158: it used to count as a push that succeeded, so the tries around
/// it were one).
fn gate_material_taken(profile: &str, instance: &str, tcp_port: u16, token: &str) -> bool {
    creance_vm::vm::guest_script_ok_within(
        profile,
        instance,
        &gate_material_landing(tcp_port, token),
        GATE_SYNC_BUDGET,
    )
    .is_ok()
}

/// The script that lands the control material in the guest — the one the
/// watchdog pushes, minus its restart of the forwarder: `up` only writes
/// the file.
fn gate_material_landing(tcp_port: u16, token: &str) -> String {
    creance_gate::gate::landing_script(
        "",
        "$HOME/.creance-gate",
        &creance_gate::gate::control_material(tcp_port, token),
        ":",
    )
}

// A writer must not replay a config read before an identity switch
// committed. A read-only inspection never acquires the writer lock.
fn runtime_settings(
    env: &Environment,
    write: bool,
) -> Result<(Option<Target>, config::Config), Failure> {
    let target = write.then(|| env.writer("runtime-mode")).transpose()?;
    let cfg = config::load(env.config_path())
        .map_err(|e| Failure::new(Stage::Validate, Category::Configuration, e))?;
    Ok((target, cfg))
}

/// Show or persist the runtime network mode for NEW boots. The persistent
/// profile configuration is the product surface; env vars remain explicit
/// debug overrides and are shown as such instead of silently replacing the
/// stored intent.
pub fn cmd_runtime_mode(mode: Option<&str>) -> i32 {
    let env = Environment::current();
    let (target, mut cfg) = match runtime_settings(&env, mode.is_some()) {
        Ok(settings) => settings,
        Err(e) => return fail(e.to_string()),
    };
    let profile = env.profile();
    let instance = target
        .as_ref()
        .map_or_else(|| instance_of(profile), |t| t.instance.clone());

    if let Some(mode) = mode {
        let (network, control) = match mode {
            "nat" => (
                creance_vm::runtime::RuntimeNetworkMode::Nat,
                creance_vm::control::ControlTransport::Ip,
            ),
            "none" => (
                creance_vm::runtime::RuntimeNetworkMode::None,
                creance_vm::control::ControlTransport::Vsock,
            ),
            other => {
                return fail(format!(
                    "runtime-mode 只支持 nat/none，当前为 {other}；none 会自动配对 vsock 控制面"
                ));
            }
        };
        #[cfg(target_os = "macos")]
        if network != creance_vm::runtime::RuntimeNetworkMode::Nat {
            return fail(
                "当前 macOS/Lima 后端不支持 sealed no-NIC；拒绝写入一个会被静默降级的配置"
                    .to_owned(),
            );
        }
        if creance_vm::vm::instance_running(profile, &instance) {
            return fail(format!(
                "实例 {instance} 仍在运行；runtime mode 只影响 NEW boot，请先 `creance stop`"
            ));
        }
        cfg.runtime_network = network;
        cfg.control_transport = control;
        if let Err(e) = config::write_private_config(env.config_path(), &cfg) {
            return fail(e);
        }
        println!(
            "runtime mode 已持久化：network={} control={}（仅影响下一次启动）",
            network.as_str(),
            control.as_str()
        );
    }

    println!(
        "persistent runtime_network={} control_transport={}",
        cfg.runtime_network.as_str(),
        cfg.control_transport.as_str()
    );
    let resolved_intent = creance_vm::runtime::resolve_boot_intent(&cfg);
    match &resolved_intent {
        Ok(intent) => {
            let env_note = match (intent.network_from_env, intent.control_from_env) {
                (false, false) => "none".to_owned(),
                (true, true) => "network+control".to_owned(),
                (true, false) => "network".to_owned(),
                (false, true) => "control".to_owned(),
            };
            println!(
                "next boot network={} control={} env_overrides={}",
                intent.network.as_str(),
                intent.control.as_str(),
                env_note
            );
        }
        Err(e) => println!("next boot invalid: {e}"),
    }

    #[cfg(not(target_os = "macos"))]
    if Path::new(&creance_vm::vm::instance_marker(profile, &instance)).exists() {
        match creance_vm::qemu::runtime_instance_facts(profile, &instance) {
            Ok(facts) => {
                println!(
                    "instance facts provisioned={} generation={} vsock_cid={}",
                    facts.provisioned, facts.provision_generation, facts.vsock_cid
                );
                let sealed_requested = resolved_intent.as_ref().is_ok_and(|intent| {
                    intent.network == creance_vm::runtime::RuntimeNetworkMode::None
                });
                let legacy_disk =
                    facts.vsock_cid == 0 || (facts.provisioned && facts.provision_generation < 2);
                if sealed_requested && legacy_disk {
                    println!(
                        "migration warning: 现有磁盘缺少 boot-time sshwire/vsock 条件；请保留现有磁盘和工作区，使用兼容的启动模式"
                    );
                }
                if let Some(boot) = facts.live_boot_contract {
                    println!(
                        "live boot contract network={} control={} pid={}",
                        boot.network_mode, boot.control_transport, boot.pid
                    );
                } else if let Some(boot) = facts.recorded_boot_contract {
                    println!(
                        "recorded boot contract network={} control={} pid={} (not live)",
                        boot.network_mode, boot.control_transport, boot.pid
                    );
                } else {
                    println!("live boot contract: absent");
                }
            }
            Err(e) => println!("live boot contract: unavailable ({e})"),
        }
    }
    0
}

pub fn cmd_up() -> i32 {
    crate::lifecycle::run_cli(Operation::Up)
}

pub(super) fn validate_up(target: &Target) -> Result<(), Failure> {
    boot_settings(target).map(|_| ())
}

fn boot_settings(
    target: &Target,
) -> Result<(config::Config, creance_vm::runtime::BootRuntimeIntent), Failure> {
    let profile = target.profile.as_str();
    let instance = target.instance.as_str();
    let recovery = |e: String| Failure::new(Stage::Validate, Category::Recovery, e);
    let configuration = |e: String| Failure::new(Stage::Validate, Category::Configuration, e);
    switch::require_settled(profile).map_err(recovery)?;
    #[cfg(target_os = "linux")]
    creance_vm::qemu::checked_workspace(&target.workspace).map_err(configuration)?;
    // Never boot with a config read before another process committed a switch.
    let cfg = config::load(&target.config_path).map_err(configuration)?;
    let boot_intent = creance_vm::runtime::resolve_boot_intent(&cfg).map_err(configuration)?;
    let instances = creance_vm::vm::instances_root(profile);
    running::check_running(&instances, &cfg)
        .map_err(|e| Failure::new(Stage::Validate, Category::Conflict, e))?;
    let instance_dir = creance_vm::paths::join(&instances, instance);
    gate::active_daemon(profile, &target.config_path, &instance_dir)
        .map_err(|e| Failure::new(Stage::Validate, Category::Conflict, e))?;
    // F-044/F-052: the stamp records what the guest was provisioned with,
    // and a bare backend start never re-provisions. Any stamp read
    // failure (missing, unreadable, a directory) refuses `up` — a missing
    // stamp used to skip the check, and starting a nonexistent instance
    // must never end in an unprovisioned VM behind a green exit code.
    let stamp = creance_vm::paths::join(&creance_vm::vm::state_dir(profile), "fingerprint.txt");
    match std::fs::read_to_string(&stamp) {
        Ok(pinned) if pinned.trim() == cfg.guest_fingerprint() => {}
        Ok(_) => {
            return Err(recovery(
                "时区或语言与创建时不一致。请恢复原配置后再执行 creance up，现有磁盘已保留。"
                    .to_owned(),
            ))
        }
        Err(_) => {
            return Err(recovery(
                "fingerprint 戳缺失或不可读，已拒绝启动。请保留磁盘，核对原环境目录与备份，不要手动补写创建记录。"
                    .to_owned(),
            ))
        }
    }
    // F-052's template trap: only an instance this profile set up may be
    // started — a bare start of an unknown name must refuse, not invent.
    if !Path::new(&creance_vm::vm::instance_marker(profile, instance)).exists() {
        return Err(recovery(format!(
            "实例 {instance} 不存在（未 setup 或已被删除）；拒绝启动，请先 creance setup"
        )));
    }
    // A request may have waited behind a different operation since HTTP
    // acceptance. The worker and the direct CLI must make the same check.
    if creance_vm::vm::environment_dir(profile) != target.workspace
        || creation_state(profile, instance, Some(&cfg)) != CreationState::Created
        || creance_vm::vm::instance_facts(profile, instance).is_none()
    {
        return Err(recovery(
            "无法确认环境记录、来宾身份或运行状态，拒绝启动。请核对后重新检查。".into(),
        ));
    }
    Ok((cfg, boot_intent))
}

pub(super) fn up(target: &Target) -> Result<(), Failure> {
    let (cfg, boot_intent) = boot_settings(target)?;
    let profile = target.profile.clone();
    let instance = target.instance.clone();
    let code = creance_vm::vm::up(&profile, &instance, &boot_intent);
    if code != 0 {
        return Err(
            Failure::new(Stage::Boot, Category::Backend, "虚拟机启动失败。").with_code(code),
        );
    }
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
        Err(e) => return Err(Failure::new(Stage::Verify, Category::Backend, e)),
    };

    // Sealed runtime requests are two real boots by design: the first
    // boot must use NAT+IP because provisioning itself installs the
    // boot-time sshwire unit; only after the egress proof and marker can
    // we stop that temporary boot and reboot without the upstream NIC.
    // Backend/env interpretation and recovery from a live temporary NAT
    // contract stay behind the creance-vm boundary.
    if creance_vm::runtime::provision_seal_reboot_needed(&instance_dir, wrote, boot_intent.network)
    {
        println!("正在 seal：停止临时 provisioning NAT，并以无运行时网卡形态重启");
        let stop_code = creance_vm::vm::stop_vm(&profile, &instance);
        if stop_code != 0 {
            return Err(Failure::new(
                Stage::Seal,
                Category::Backend,
                "首次供给已完成，但临时 NAT boot 无法停止；未进入 seal reboot",
            )
            .with_code(stop_code));
        }
        let code = creance_vm::vm::up(&profile, &instance, &boot_intent);
        if code != 0 {
            return Err(
                Failure::new(Stage::Seal, Category::Backend, "虚拟机 seal reboot 失败。")
                    .with_code(code),
            );
        }
        // The sealed boot is a different network topology, so the first
        // boot's egress proof is not enough. Re-run the behavioral guard;
        // the marker already exists and this call is evidence, not arming.
        verify().map_err(|e| Failure::new(Stage::Verify, Category::Backend, e))?;
    }

    // 0.4: the gate owns the wire now — Closed gate = tunnel down. Raise
    // it only on the final boot shape: during seal/reboot the temporary
    // provisioning boot must not leave a daemon/transport behind.
    if config::load(&target.config_path)
        .map_err(|e| Failure::new(Stage::Boot, Category::Configuration, e))?
        != cfg
    {
        return Err(Failure::new(
            Stage::Boot,
            Category::Conflict,
            "启动期间环境配置已变更，请重新检查。",
        ));
    }
    let port = creance_proxy::load(&profile)
        .map_err(|e| Failure::new(Stage::Boot, Category::Configuration, e))?
        .port;
    let daemon = gate::ensure_daemon(
        &profile,
        &instance,
        &target.config_path,
        &instance_dir,
        port,
    )
    .map_err(|e| Failure::new(Stage::Boot, Category::Backend, e))?;
    // Said out loud: the environment is up either way, and the gate
    // daemon goes on pushing, but `up` ending while the guest does not
    // hold the control material must not look like nothing happened.
    let taken = sync_guest_gate(&profile, &instance, &daemon);
    daemon
        .status()
        .map_err(|e| Failure::new(Stage::Boot, Category::Backend, e))?;
    if !taken {
        eprintln!("警告：客体还没有接下闸门的控制材料；gate 守护进程会继续推送");
    }
    // S1: the guest is asked what its toolchain is missing. The
    // environment is up either way — what is there works — but it is
    // not reported whole on no evidence: a question without an answer
    // withdraws the previous one.
    match crate::toolchain::refresh(&profile, &instance) {
        Ok(missing) => {
            for line in crate::toolchain::warnings(&missing) {
                eprintln!("{line}");
            }
        }
        Err(e) => {
            eprintln!("警告：无法确认环境里的工具链是否完整：{e}");
        }
    }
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
        return Err(Failure::new(
            Stage::Finalize,
            Category::Storage,
            format!("cannot write environment readiness marker: {e}"),
        ));
    }
    println!(
        "Environment is up. The guest's only route out is the managed core (`creance escape-test` proves it)."
    );
    Ok(())
}

pub fn cmd_oauth() -> i32 {
    let profile = profile();
    let instance = instance();
    // The channel is an ssh -L forward into the guest's loopback Xvnc
    // and can borrow a desktop already in use by the workbench.
    // Native OAuth clients use their own RFB tunnel to the shared X session.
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
    if let Err(e) = crate::desktop::open_session(&profile, &instance, crate::desktop::Client::OAuth)
    {
        let _ = child.kill();
        let _ = child.wait();
        return fail(e);
    }
    println!(
        "OAuth 通道已开：用 VNC 客户端连接 vnc://127.0.0.1:{local_port}（macOS 可直接 open vnc://127.0.0.1:{local_port}）；浏览器内嵌桌面请用 creance serve 的工作台"
    );
    // A workbench may have joined or replaced this desktop while we waited.
    println!("回车仅关闭本次转发。来宾桌面会继续运行，请在工作台确认保存后结束共享桌面会话。");
    let mut line = String::new();
    let _ = std::io::stdin().read_line(&mut line);
    let _ = child.kill();
    let _ = child.wait();
    println!("OAuth 转发已关闭");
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
    fn oauth_returns_only_the_forward_even_if_a_desktop_was_replaced() {
        let code = include_str!("vm.rs")
            .split("pub fn cmd_oauth()")
            .nth(1)
            .unwrap();
        let oauth = code.split("pub fn cmd_shell(").next().unwrap();
        assert!(!oauth.contains(" stop "));
        assert!(oauth.contains("desktop::open_session("));
        assert!(!oauth.contains("close_session("));
        let finish = oauth.split("read_line(").nth(1).unwrap();
        assert!(finish.contains("child.kill()") && finish.contains("child.wait()"));
    }

    #[test]
    fn runtime_mode_writers_lock_before_reading_but_readers_need_no_permit() {
        use std::fs;
        let root = std::env::temp_dir().join(format!("mode-{}", &creance_vm::token()[..12]));
        let env = Environment::from_config(root.join("custom.json").to_str().unwrap());
        let other = env.lock("identity-reset").unwrap();
        // A switch can temporarily withdraw the old config. A writer
        // must report contention before attempting any config read.
        let failure = runtime_settings(&env, true).err().unwrap().public();
        assert_eq!(failure.stage, Stage::Lock);
        assert_eq!(failure.category, Category::Busy);
        let mut cfg = config::default_config();
        cfg.name = "new".into();
        config::write_private_config(env.config_path(), &cfg).unwrap();
        let (permit, read) = runtime_settings(&env, false).unwrap();
        assert!(permit.is_none());
        assert_eq!(read.name, "new");
        drop(other);
        let (permit, read) = runtime_settings(&env, true).unwrap();
        assert!(!crate::lifecycle::idle(env.profile()));
        assert_eq!(read.name, "new");
        drop(permit);
        fs::create_dir(root.join("state/identity-switch")).unwrap();
        assert_eq!(
            runtime_settings(&env, true)
                .err()
                .unwrap()
                .public()
                .category,
            Category::Recovery
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn setup_uses_the_locked_target_and_preserves_backend_failure() {
        use std::fs;
        let root = std::env::temp_dir().join(format!("setup-{}", &creance_vm::token()[..12]));
        let config = root.join("custom.json");
        let env = Environment::from_config(config.to_str().unwrap());
        let journal = root.join("state/identity-switch");
        fs::create_dir_all(&journal).unwrap();
        assert!(env.execute(Operation::Init).is_err());
        assert!(!config.exists());
        fs::remove_dir(journal).unwrap();
        env.execute(Operation::Init).unwrap();
        let mut cfg = config::load(env.config_path()).unwrap();
        cfg.timezone = "Asia/Shanghai".into();
        config::write_private_config(env.config_path(), &cfg).unwrap();
        assert!(env.execute(Operation::Init).is_err());
        let workspace = root.join("workspace");
        fs::write(
            root.join("environment.json"),
            serde_json::json!({"directory":workspace}).to_string(),
        )
        .unwrap();
        let target = env.lock("setup").unwrap();
        let expected = target.instance.clone();
        let failure = target
            .provision(6, 2, |profile, instance, options| {
                assert_eq!(profile, root.to_str().unwrap());
                assert!(!crate::lifecycle::idle(profile));
                assert_eq!(instance, expected);
                assert_eq!(options.workspace, workspace.to_str().unwrap());
                assert_eq!(options.timezone, "Asia/Shanghai");
                assert_eq!((options.memory_gib, options.cpus), (6, 2));
                17
            })
            .unwrap_err();
        assert_eq!(failure.exit_code(), 17);
        assert_eq!(failure.public().stage, Stage::CreateDisk);
        assert_eq!(failure.public().category, Category::Backend);
        assert!(crate::lifecycle::idle(env.profile()));
        assert!(!root.join("state/fingerprint.txt").exists());
        assert!(!root.join("config.json").exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn ambiguous_qemu_workspace_never_creates_guest_or_workspace() {
        use std::fs;
        let root = std::env::temp_dir().join(format!("ws-{}", &creance_vm::token()[..12]));
        let env = Environment::from_config(root.join("custom.json").to_str().unwrap());
        env.execute(Operation::Init).unwrap();
        let workspace = root.join("reports,2026");
        fs::write(
            root.join("environment.json"),
            serde_json::json!({"directory": workspace}).to_string(),
        )
        .unwrap();
        let target = env.lock("setup").unwrap();
        let failure = target.provision(6, 2, |_, _, _| 17).unwrap_err().public();
        assert!(!workspace.exists());
        assert!(!root.join(creance_vm::guestprofile::FILENAME).exists());
        assert!(!root.join("state/setup-progress").exists());
        assert_eq!(failure.stage, Stage::Validate);
        assert_eq!(failure.category, Category::Configuration);
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn ambiguous_qemu_workspace_refuses_boot_admission() {
        let (root, _, target) = prepared_boot_target("reports,2026");
        let failure = validate_up(&target).unwrap_err().public();
        assert_eq!(failure.stage, Stage::Validate);
        assert_eq!(failure.category, Category::Configuration);
        assert!(creance_vm::vm::instance_stopped(
            &target.profile,
            &target.instance
        ));
        drop(target);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[cfg(target_os = "linux")]
    fn prepared_boot_target(directory: &str) -> (std::path::PathBuf, Environment, Target) {
        use std::fs;
        let root = std::env::temp_dir().join(format!("up-{}", &creance_vm::token()[..12]));
        let env = Environment::from_config(root.join("custom.json").to_str().unwrap());
        env.execute(Operation::Init).unwrap();
        fs::write(
            root.join("environment.json"),
            serde_json::json!({"directory":root.join(directory)}).to_string(),
        )
        .unwrap();
        let target = env.lock("up").unwrap();
        let cfg = config::load(env.config_path()).unwrap();
        creance_vm::guestprofile::Profile::load_or_create(env.profile()).unwrap();
        let marker = creance_vm::vm::instance_marker(env.profile(), &target.instance);
        let dir = Path::new(&marker).parent().unwrap();
        fs::create_dir_all(dir).unwrap();
        fs::write(
            &marker,
            serde_json::json!({
                "version":1, "instance_id":"fixture", "name":target.instance,
                "workspace":target.workspace, "ssh_local_port":1, "memory_gib":8,
                "cpus":4, "disk_gib":24, "arch":"amd64", "created":"test"
            })
            .to_string(),
        )
        .unwrap();
        fs::write(dir.join("disk.qcow2"), b"guest").unwrap();
        fs::write(root.join("state/fingerprint.txt"), cfg.guest_fingerprint()).unwrap();
        (root, env, target)
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn boot_settings_recheck_the_same_target_after_admission() {
        use std::fs;
        let (root, env, target) = prepared_boot_target("workspace");
        let marker = creance_vm::vm::instance_marker(env.profile(), &target.instance);
        let dir = Path::new(&marker).parent().unwrap();
        validate_up(&target).unwrap();
        fs::write(dir.join("qemu.pid"), b"invalid").unwrap();
        let failure = boot_settings(&target).unwrap_err().public();
        assert_eq!(failure.stage, Stage::Validate);
        assert_eq!(failure.category, Category::Recovery);
        fs::remove_file(dir.join("qemu.pid")).unwrap();
        fs::write(env.config_path(), "invalid").unwrap();
        assert_eq!(
            boot_settings(&target).unwrap_err().public().category,
            Category::Configuration
        );
        drop(target);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn guest_calls_name_a_budget_when_the_default_does_not_fit() {
        // F-146, the rest of the family: every guest call waits within a
        // budget — creance-vm gives the ones that name none a short one.
        // Two callers here need their own. The escape test's probes carry
        // timeouts that add up past the default, and `up` tries forty
        // times to land the gate material, so each try gives up quickly.
        let prod = include_str!("vm.rs")
            .split("\n#[cfg(test)]\nmod tests {")
            .next()
            .unwrap();
        assert!(prod.contains("guest_script_within(&profile, &instance, &script, ESCAPE_BUDGET)"));
        assert!(!prod.contains("vm::guest_script(&profile, &instance, &script)"));
        // The gate material: each try is bounded, and what decides it is
        // the script's own exit, never the transport's (F-158).
        let asks = |name: &str| {
            let start = prod.find(name).unwrap();
            &prod[start..start + prod[start..].find("\n}\n").unwrap()]
        };
        let taken = asks("fn gate_material_taken(");
        assert!(taken.contains("guest_script_ok_within("), "{taken}");
        assert!(taken.contains("GATE_SYNC_BUDGET,"), "{taken}");
        assert!(!taken.contains("guest_script_within("), "{taken}");
        let sync = asks("fn sync_guest_gate(");
        assert!(sync.contains("until_taken("), "{sync}");
        assert!(sync.contains(".control_material()"), "{sync}");
        // Bounded by time, not by a number of tries: a try that is held
        // costs its whole budget, and forty of those are minutes.
        assert!(sync.contains("\n        GATE_SYNC_WINDOW,\n"), "{sync}");
        assert!(!sync.contains("\n        40,\n"), "{sync}");
        assert!(!sync.contains("guest_script"), "{sync}");
        // And `up` says when the guest did not take it: the gate daemon
        // goes on pushing, but that is not the same as nothing to report.
        assert!(
            prod.contains("let taken = sync_guest_gate(&profile, &instance, &daemon);")
                && prod.contains("if !taken {"),
            "the answer of the asking is dropped again"
        );
        assert!(ESCAPE_BUDGET <= std::time::Duration::from_secs(300));
        assert!(GATE_SYNC_BUDGET <= std::time::Duration::from_secs(10));
        // The window lets a held script be asked a few times more, and
        // keeps `up` well under half a minute however the guest answers.
        assert!(GATE_SYNC_BUDGET * 3 <= GATE_SYNC_WINDOW);
        assert!(GATE_SYNC_WINDOW <= std::time::Duration::from_secs(30));
    }

    #[test]
    fn the_gate_material_is_asked_for_until_the_guest_takes_it() {
        // F-158, without a guest and without sleeping: the clock is the
        // test's. The transport used to be asked whether it came back in
        // time, and a guest that is not ready makes ssh come back at once:
        // the first try read as a push that succeeded, and the forty tries
        // were one. A push now counts only when the script itself ended
        // well, and a try that did not is followed by another.
        //
        // `run` asks for `window`; a try costs `try_takes` and a pause half
        // a second, both on the test's clock, and the guest takes it from
        // the `takes`-th try on.
        let half = std::time::Duration::from_millis(500);
        let run = |window, try_takes, takes| {
            // One real instant for the whole run: the clock the loop sees
            // moves only when the test moves it, edge included.
            let base = std::time::Instant::now();
            let clock = std::cell::Cell::new(std::time::Duration::ZERO);
            let (mut tries, mut pauses) = (0, 0);
            let taken = until_taken(
                window,
                || {
                    tries += 1;
                    clock.set(clock.get() + try_takes);
                    // A loop that would never end is ended here, and
                    // fails on the count.
                    if tries > 200 {
                        clock.set(window * 2);
                    }
                    tries >= takes
                },
                || {
                    pauses += 1;
                    clock.set(clock.get() + half);
                },
                || base + clock.get(),
            );
            (taken, tries, pauses, clock.get())
        };
        let window = std::time::Duration::from_secs(20);
        let at_once = std::time::Duration::ZERO;
        // A guest that answers at once and never takes it: asked for the
        // whole window, and not once past the mark.
        let (taken, tries, pauses, spent) = run(window, at_once, usize::MAX);
        assert!(!taken);
        assert_eq!((tries, pauses), (40, 40));
        assert_eq!(spent, window);
        // The same guest taking it on the third try.
        let (taken, tries, pauses, _) = run(window, at_once, 3);
        assert!(taken);
        assert_eq!((tries, pauses), (3, 2));
        // ...or at once.
        let (taken, tries, pauses, _) = run(window, at_once, 1);
        assert!(taken);
        assert_eq!((tries, pauses), (1, 0));
        // A guest that holds the script: every try costs its whole budget,
        // and the window is what ends the asking — a loop counted in tries
        // kept `up` for 223 seconds on a real machine (2026-12-14). The
        // last try starts inside the window and is not cut.
        let (taken, tries, pauses, spent) = run(window, GATE_SYNC_BUDGET, usize::MAX);
        assert!(!taken);
        assert_eq!((tries, pauses), (4, 4));
        assert!(spent >= window, "{spent:?}");
        assert!(
            spent <= window + GATE_SYNC_BUDGET + half,
            "{spent:?} for a window of {window:?}"
        );
    }

    #[test]
    fn the_up_landing_writes_the_file_and_nothing_else() {
        // F-162: `up` uses the watchdog's landing minus its restart of the
        // forwarder. On the ssh -R fallback (every macOS instance) that
        // restart would fight the tunnel for the guest's port, and nothing
        // used to hold the fourth argument to ":".
        let script = gate_material_landing(43121, "tok");
        assert!(script.contains("umask 077; "), "{script}");
        assert!(script.contains("> \"$HOME/.creance-gate\""), "{script}");
        assert!(script.ends_with("&& { :; }"), "{script}");
        for not in [
            "systemctl",
            ".creance-vsock",
            "creance-gatewire",
            "pkill",
            "touch",
        ] {
            assert!(!script.contains(not), "{not} in: {script}");
        }
    }

    #[test]
    fn the_gate_material_lands_private_or_the_script_does_not_end_well() {
        // F-156 and F-158, executed with the real `sh` under the guest's
        // umask: written, read back, the session user's alone — and a
        // script that could not write does not end well, however quickly
        // the transport came back.
        let home =
            std::env::temp_dir().join(format!("creance-gate-material-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).unwrap();
        let landing = gate_material_landing(43121, "tok");
        let run = || {
            std::process::Command::new("/bin/sh")
                .args([
                    "-c",
                    "umask 002; exec /bin/sh -c \"$1\"",
                    "landing",
                    &landing,
                ])
                .env("HOME", &home)
                .env("PATH", "/usr/bin:/bin")
                .output()
                .unwrap()
        };
        let landed = run();
        assert!(landed.status.success(), "{:?}", landed.stderr);
        let file = home.join(".creance-gate");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "43121\ntok\n");
        {
            use std::os::unix::fs::PermissionsExt as _;
            assert_eq!(
                std::fs::metadata(&file).unwrap().permissions().mode() & 0o777,
                0o600,
                "the material is not the session user's alone"
            );
        }
        // A directory sits where the file goes: nothing can be written.
        std::fs::remove_file(&file).unwrap();
        std::fs::create_dir(&file).unwrap();
        let blocked = run();
        assert!(
            !blocked.status.success(),
            "a push that could not write ended well"
        );
        let _ = std::fs::remove_dir_all(&home);
    }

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
        for name in ["security-check.json", "toolchain-missing"] {
            std::fs::write(creance_vm::paths::join(&state, name), b"stale").unwrap();
        }
        std::fs::write(
            creance_vm::paths::join(&state, "exit-evidence.json"),
            b"keep",
        )
        .unwrap();
        invalidate_setup_state(&profile).unwrap();
        for name in ["security-check.json", "toolchain-missing"] {
            assert!(!Path::new(&creance_vm::paths::join(&state, name)).exists());
        }
        assert!(Path::new(&creance_vm::paths::join(&state, "exit-evidence.json")).exists());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn security_check_keeps_the_previous_report_when_guest_identity_is_lost() {
        use std::fs;
        let root = std::env::temp_dir().join(format!("check-{}", creance_vm::token()));
        let env = Environment::from_config(root.join("custom.json").to_str().unwrap());
        env.execute(Operation::Init).unwrap();
        let profile = env.profile();
        let instance =
            creance_vm::vm::instance_name(profile, &creance_vm::vm::environment_dir(profile));
        let marker = creance_vm::vm::instance_marker(profile, &instance);
        let dir = Path::new(&marker).parent().unwrap();
        fs::create_dir_all(dir).unwrap();
        // Present the running marker, but no usable SSH coordinates even if
        // the check regresses and tries to resolve a guest target.
        fs::write(&marker, b"{}").unwrap();
        creance_vm::pidfile::write(
            dir.join("qemu.pid").to_str().unwrap(),
            std::process::id() as i32,
        )
        .unwrap();
        assert!(creance_vm::vm::instance_running(profile, &instance));
        let report = root.join("state/security-check.json");
        let identity = root.join(creance_vm::guestprofile::FILENAME);
        fs::write(&report, b"last completed report").unwrap();
        for previous in [None, Some(b"damaged".to_vec())] {
            if let Some(bytes) = &previous {
                fs::write(&identity, bytes).unwrap();
            }
            let failure = env.execute(Operation::SecurityCheck).unwrap_err().public();
            assert!(fs::read(&identity).ok() == previous, "identity changed");
            assert_eq!(failure.category, Category::Recovery);
            assert_eq!(fs::read(&report).unwrap(), b"last completed report");
            assert!(crate::lifecycle::idle(profile));
        }
        fs::remove_dir_all(root).unwrap();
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
        assert!(!instance_not_confirmed_running(&profile, &instance));
        let marker = creance_vm::vm::instance_marker(&profile, &instance);
        std::fs::create_dir_all(Path::new(&marker).parent().unwrap()).unwrap();
        std::fs::write(&marker, b"{}").unwrap();
        assert!(instance_not_confirmed_running(&profile, &instance));
        #[cfg(target_os = "linux")]
        {
            let report = root.join("state/security-check.json");
            std::fs::write(&report, b"last completed report").unwrap();
            let env = Environment::from_config(root.join("custom.json").to_str().unwrap());
            let failure = env.execute(Operation::SecurityCheck).unwrap_err();
            assert_eq!(failure.public().stage, Stage::Check);
            assert_eq!(failure.public().category, Category::Backend);
            assert_eq!(std::fs::read(&report).unwrap(), b"last completed report");
            assert!(crate::lifecycle::idle(&profile));
        }
        std::fs::remove_dir_all(&root).unwrap();
    }
}
