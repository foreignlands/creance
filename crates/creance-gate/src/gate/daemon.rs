use super::*;
use std::fs;
use std::io::ErrorKind;
use std::process::Child;

fn open_instance(instance_dir: &str) -> Result<fs::File, String> {
    use std::os::unix::fs::OpenOptionsExt;
    fs::File::options()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_DIRECTORY)
        .open(instance_dir)
        .map_err(|e| e.to_string())
}

/// Serialize publication and conditional retirement, without creating a
/// lock file in profiles that may belong to another configuration.
pub(super) fn record_lock(instance_dir: &str) -> Result<fs::File, String> {
    let dir = open_instance(instance_dir)?;
    fs4::FileExt::lock(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

/// Store writers already hold the other lock. Do not wait for a
/// daemon that can itself be checking the store.
pub(super) fn try_record_lock(instance_dir: &str) -> Result<fs::File, String> {
    let dir = open_instance(instance_dir)?;
    fs4::FileExt::try_lock(&dir).map_err(|_| "闸门记录正在使用，请稍后重试")?;
    Ok(dir)
}

/// Directory aliases are fine. The final filename is significant even
/// across atomic rewrites, so do not resolve a symlink in that position.
pub(super) fn selected_config(profile: &str, path: &str) -> Result<String, String> {
    let invalid = "无法确认闸门所属配置，请检查环境目录和配置文件";
    let selected = Path::new(path);
    let name = selected.file_name().ok_or(invalid)?;
    let parent = selected
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let dir = parent.canonicalize().map_err(|_| invalid)?;
    if dir != fs::canonicalize(profile).map_err(|_| invalid)?
        || !selected.symlink_metadata().is_ok_and(|m| m.is_file())
    {
        return Err(invalid.into());
    }
    dir.join(name)
        .into_os_string()
        .into_string()
        .map_err(|_| invalid.into())
}

pub(super) fn config_id(path: &str) -> String {
    use sha2::{Digest, Sha256};
    hex::encode(Sha256::digest(path.as_bytes()))
}

/// A virgin profile may have no proxy directory. Never chmod an
/// existing directory or follow a link when preparing the first lock.
fn prepare_proxy_dir(profile: &str) -> Result<(), String> {
    use std::os::unix::fs::DirBuilderExt;
    let dir = creance_vm::proxy_dir(profile);
    match fs::DirBuilder::new().mode(0o700).create(&dir) {
        Ok(()) => Ok(()),
        Err(e)
            if e.kind() == ErrorKind::AlreadyExists
                && fs::symlink_metadata(&dir).is_ok_and(|m| m.is_dir()) =>
        {
            Ok(())
        }
        Err(e) => Err(e.to_string()),
    }
}

/// Called under the instance lock, before starting any serving threads.
/// A writer can be revoking gates, so never wait for its store lock here.
pub(super) fn publish(
    profile: &str,
    instance_dir: &str,
    config_path: &str,
    record: &GateRecord,
) -> Result<Config, String> {
    let dir = Path::new(instance_dir);
    let root = dir.parent().and_then(Path::to_str).ok_or("实例目录无效")?;
    prepare_proxy_dir(profile)?;
    creance_proxy::try_with_store_lock(profile, || {
        let config = config::load(config_path)?;
        creance_vm::running::check_running(root, &config)?;
        let bytes = serde_json::to_vec_pretty(record).map_err(|e| e.to_string())?;
        creance_vm::private::write_new_file(&dir.join("cage-gate.json"), &bytes)?;
        // Record the long-lived owner, never the CLI that happened to
        // launch it. No client can receive a grant until both writes pass.
        if let Err(e) = creance_vm::running::record_running(instance_dir, &config) {
            if let Ok(current) = GateClient::open(instance_dir)
                && current.record == *record
            {
                current.remove_current(instance_dir)?;
            }
            return Err(e);
        }
        Ok(config)
    })
}

/// Only a refused or vanished socket proves death (F-029). An unreadable
/// record, an invalid address or a timeout licenses neither reuse nor cleanup.
pub(super) fn socket_live(record: &GateRecord) -> Result<bool, String> {
    use std::os::unix::fs::FileTypeExt;
    use std::os::unix::net::{SocketAddr, UnixStream};
    if !Path::new(&record.socket).is_absolute()
        || record.run_id.is_empty()
        || record.token.is_empty()
    {
        return Err("闸门记录不完整，拒绝复用".into());
    }
    let addr = SocketAddr::from_pathname(&record.socket).map_err(|_| "闸门地址无效")?;
    match fs::symlink_metadata(&record.socket) {
        Ok(meta) if meta.file_type().is_socket() => {}
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(false),
        _ => return Err("无法确认闸门套接字，拒绝复用".into()),
    }
    match UnixStream::connect_addr(&addr) {
        Ok(_) => Ok(true),
        Err(e) if matches!(e.kind(), ErrorKind::ConnectionRefused | ErrorKind::NotFound) => {
            Ok(false)
        }
        Err(e) => Err(format!("无法确认闸门状态：{e}")),
    }
}

/// Read-only lookup for operations on an existing daemon. Shutdown has a
/// separate path so a legacy record can still be closed and removed.
pub fn active_daemon(
    profile_dir: &str,
    config_path: &str,
    instance_dir: &str,
) -> Result<Option<BoundGate>, String> {
    if let Some(client) = GateClient::find(instance_dir)?
        && socket_live(&client.record)?
    {
        let path = selected_config(profile_dir, config_path)?;
        return BoundGate::bind(client, instance_dir, &path).map(Some);
    }
    let pid_file = creance_vm::pidfile::proxy_pid_file(profile_dir, "gate.pid");
    if creance_vm::pidfile::alive(&pid_file) {
        return Err("闸门进程仍在运行但无法确认配置归属，请稍后重试".into());
    }
    Ok(None)
}

/// Reuse only an authenticated daemon for this configuration and endpoint.
/// Check the same contract when a PID precedes its record (F-035) and when
/// waiting for a child. A successful spawn alone never proves readiness.
pub fn ensure_daemon(
    profile_dir: &str,
    instance: &str,
    config_path: &str,
    instance_dir: &str,
    proxy_port: u16,
) -> Result<BoundGate, String> {
    let config_path = selected_config(profile_dir, config_path)?;
    if proxy_port == 0 {
        return Err("闸门代理端口无效".into());
    }
    let pid_file = creance_vm::pidfile::proxy_pid_file(profile_dir, "gate.pid");
    let deadline = Instant::now() + Duration::from_millis(1200);
    let mut child = loop {
        let lock = record_lock(instance_dir)?;
        if let Some(client) = GateClient::find(instance_dir)? {
            let old_port = recorded_proxy_port(&client.record);
            let old_bridge = client.record.tcp_port;
            if socket_live(&client.record)? {
                let gate = BoundGate::bind(client, instance_dir, &config_path)?;
                if gate.proxy_port() == proxy_port {
                    return Ok(gate);
                }
                // Relocation is allowed only after the old binding is
                // proven. A slow or unresponsive daemon is left intact.
                gate.retire_for_relocation()?;
            } else {
                if creance_vm::pidfile::alive(&pid_file) {
                    return Err("闸门进程仍在运行，无法确认记录归属，请先停止环境".into());
                }
                client.remove_current(instance_dir)?;
            }
            cut_wire(profile_dir, instance, old_port, old_bridge);
        }
        if !creance_vm::pidfile::alive(&pid_file) {
            break launch(
                profile_dir,
                instance,
                &config_path,
                instance_dir,
                proxy_port,
                &pid_file,
            )?;
        }
        drop(lock);
        if Instant::now() >= deadline {
            return Err("闸门进程仍在运行但缺少可验证的记录，请先停止环境".into());
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(client) = GateClient::find(instance_dir)? {
            let gate = BoundGate::bind(client, instance_dir, &config_path)?;
            if gate.proxy_port() != proxy_port {
                return Err("启动期间闸门代理端口发生变化，请重新检查".into());
            }
            return Ok(gate);
        }
        if child.try_wait().map_err(|e| e.to_string())?.is_some() || Instant::now() >= deadline {
            return Err("闸门守护进程没有及时就绪，请检查配置后重试".into());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

pub(super) fn cut_wire(profile_dir: &str, instance: &str, proxy_port: u16, bridge_port: u16) {
    let _ = creance_vm::tunnel::stop(profile_dir);
    let _ = creance_vm::tunnel::stop_named(profile_dir, "gatebridge");
    creance_vm::tunnel::reap_orphans(profile_dir, instance, proxy_port);
    if bridge_port != 0 {
        creance_vm::tunnel::reap_orphans(profile_dir, instance, bridge_port);
    }
}

fn launch(
    profile_dir: &str,
    instance: &str,
    config_path: &str,
    instance_dir: &str,
    proxy_port: u16,
    pid_file: &str,
) -> Result<Child, String> {
    let exe = creance_vm::vm::current_exe_path()?;
    use std::process::{Command, Stdio};
    // F-025: a virgin profile has no proxy/ directory yet — create it
    // before touching the log or the pid file, or a healthy spawn reads
    // back as ENOENT failure.
    prepare_proxy_dir(profile_dir)?;
    let log = creance_vm::paths::join(&creance_vm::proxy_dir(profile_dir), "gate-daemon.log");
    let log = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log)
        .ok();
    let mut cmd = Command::new(exe);
    cmd.arg("gate-daemon")
        .arg(profile_dir)
        .arg(instance)
        .arg(config_path)
        .arg(instance_dir)
        .arg(proxy_port.to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(match &log {
            Some(f) => Stdio::from(f.try_clone().map_err(|e| e.to_string())?),
            None => Stdio::null(),
        });
    // Same daemon discipline the proxy relay got: the daemon outlives the
    // CLI, so it inherits nothing of the caller's shell (hygiene) and sits
    // in its own process group (a terminal hangup must not reach it).
    creance_vm::vm::strip_env(&mut cmd);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt as _;
        cmd.process_group(0);
    }
    let child = cmd
        .spawn()
        .map_err(|e| format!("cannot spawn gate daemon: {e}"))?;
    creance_vm::pidfile::write(pid_file, child.id() as i32)?;
    Ok(child)
}

pub(crate) fn recorded_proxy_port(record: &GateRecord) -> u16 {
    if record.proxy_port == 0 {
        creance_proxy::DEFAULT_PORT
    } else {
        record.proxy_port
    }
}

/// The `creance gate-daemon` body: hold the gate until its record vanishes
/// (host-side close/removal — `close_and_remove` and `close_gates` both
/// remove it, which retires the daemon) or the process is signaled.
///
/// F-028: never cut a successor's wire, including after a concurrent
/// shutdown removed this daemon's record and a new one was published.
pub fn run_daemon(
    profile_dir: &str,
    instance: &str,
    config_path: &str,
    instance_dir: &str,
    proxy_port: u16,
) -> i32 {
    let handle = match Gate::start(instance_dir, config_path, profile_dir, instance, proxy_port) {
        Ok(h) => h,
        Err(e) => {
            eprintln!("gate daemon: {e}");
            return 1;
        }
    };
    let mine = handle.record.run_id.clone();
    let record = creance_vm::paths::join(instance_dir, "cage-gate.json");
    let mut replaced = false;
    loop {
        std::thread::sleep(Duration::from_millis(500));
        match GateClient::find(instance_dir) {
            Ok(Some(current)) if current.record.run_id == mine => {}
            Ok(Some(_)) => {
                replaced = true;
                break;
            }
            Ok(None) => break,
            Err(_) => continue, // Inconclusive; retry next tick.
        }
    }
    let bridge_port = handle.record.tcp_port;
    handle.gate.shutdown();
    if replaced {
        // Leave the winner's record (and wire) standing: dropping a
        // disowned handle stops only this gate's own server and socket.
        handle.disown();
    }
    drop(handle);
    if replaced {
        return 0;
    }
    if let Ok(_lock) = record_lock(instance_dir)
        && matches!(fs::symlink_metadata(&record), Err(e) if e.kind() == ErrorKind::NotFound)
    {
        cut_wire(profile_dir, instance, proxy_port, bridge_port);
    }
    0
}
