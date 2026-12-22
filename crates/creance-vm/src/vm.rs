//! VM orchestration with cage's environment hygiene.
//!
//! macOS drives the `limactl` binary (Lima, vz) with the same per-profile
//! state directories and the same instance naming as the Go build; Linux
//! drives QEMU + cloud-init natively (see the qemu module, Linux-only). This module
//! owns the shared spine both backends sit on: profile state layout,
//! instance naming, the stripped environment, and the platform dispatch.

#![allow(unsafe_code)] // FFI to libc: statfs/sysctl/signal — audited, no unchecked input
use crate::paths;
#[cfg(target_os = "macos")]
use sha2::{Digest, Sha256};
use std::path::Path;
use std::time::Duration;

/// The state directory of a profile: VM markers, instance home, per-VM records.
pub fn state_dir(profile: &str) -> String {
    paths::join(profile, "state")
}

/// Coarse setup phase marker consumed by the local workbench while a setup
/// request is in flight. It is intentionally a small stable key, not a log.
pub fn write_setup_progress(profile: &str, phase: &str) {
    let state = state_dir(profile);
    let _ = crate::private::ensure_private_dir(&state);
    let path = paths::join(&state, "setup-progress");
    let _ = crate::write_private_atomic(&path, phase.as_bytes());
}

pub fn read_setup_progress(profile: &str) -> Option<String> {
    let path = paths::join(&state_dir(profile), "setup-progress");
    std::fs::read_to_string(path)
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
}

pub fn clear_setup_progress(profile: &str) {
    let path = paths::join(&state_dir(profile), "setup-progress");
    let _ = std::fs::remove_file(path);
}

/// What a fresh environment is built from — backend-neutral.
#[derive(Clone, Debug)]
pub struct SetupOptions {
    /// RAM in GiB.
    pub memory_gib: u32,
    pub cpus: u32,
    /// Disk in GiB.
    pub disk_gib: u32,
    /// Host folder mounted into the VM as the workspace.
    pub workspace: String,
    /// Guest fingerprint settings, taken from the profile config.
    pub timezone: String,
    pub locale: String,
    pub browser_language: String,
    /// Generated guest identity (hostname/username/session token).
    pub guest: crate::guestprofile::Profile,
}

impl Default for SetupOptions {
    fn default() -> Self {
        SetupOptions {
            memory_gib: 8,
            cpus: 4,
            disk_gib: 24,
            workspace: String::new(),
            timezone: "Etc/UTC".to_owned(),
            locale: "en_US.UTF-8".to_owned(),
            browser_language: "en-US".to_owned(),
            guest: crate::guestprofile::Profile::generate(),
        }
    }
}

/// Everything an ssh-based consumer (tunnel, escape probes, shell) needs to
/// reach the guest — the backend-neutral form of Lima's `sshLocalPort`,
/// `_config/user` key and per-instance known_hosts.
#[derive(Clone, Debug)]
pub struct SshTarget {
    /// Host-side port the guest's sshd answers on (hostfwd on QEMU, Lima's
    /// random local port on macOS).
    pub port: u16,
    /// The generated guest identity (never the host account's name).
    pub user: String,
    /// Private key path.
    pub key: String,
    /// Per-instance known_hosts pinning file.
    pub known_hosts: String,
    /// HostKeyAlias so pinning survives IP/port changes.
    pub host_key_alias: String,
    /// QEMU guest CID when the instance has a vhost-vsock device; 0 means
    /// no ssh-over-vsock control path is available for this instance.
    pub vsock_cid: u32,
    /// Whether the baked provisioning generation includes creance-sshwire.
    /// A CID alone is not enough: pre-generation-2 disks have the device but
    /// no guest listener on the control port.
    pub vsock_control_ready: bool,
    /// Live boot contract topology/transport when the backend recorded one.
    /// These fields steer later commands because the process invoking ssh
    /// usually does not share the environment of the process that booted qemu.
    pub boot_network_mode: Option<crate::runtime::RuntimeNetworkMode>,
    pub boot_control_transport: Option<crate::control::ControlTransport>,
}

/// The root every instance of this profile lives under — gate records,
/// running records and per-VM state sit beside the backend's own files.
pub fn instances_root(profile: &str) -> String {
    #[cfg(target_os = "macos")]
    {
        lima_home(profile)
    }
    #[cfg(not(target_os = "macos"))]
    {
        paths::join(&state_dir(profile), "qemu")
    }
}

/// The file whose existence proves an instance was set up by this profile.
pub fn instance_marker(profile: &str, instance: &str) -> String {
    #[cfg(target_os = "macos")]
    {
        paths::join(&lima_home(profile), &format!("{instance}/lima.yaml"))
    }
    #[cfg(not(target_os = "macos"))]
    {
        paths::join(
            &instances_root(profile),
            &format!("{instance}/instance.json"),
        )
    }
}

/// The instance name of `workspace` in this profile: the hashed folder name
/// cut to the home's socket budget, with recovery of instances created under
/// an earlier (smaller) budget.
pub fn instance_name(profile: &str, workspace: &str) -> String {
    let home = instances_root(profile);
    // Instance names budget socket paths on the PHYSICAL home directory (the
    // macOS symlink is resolved by limactl; QEMU's unix sockets live under
    // the real path), so the limit derives from the canonical spelling.
    let physical = std::path::Path::new(&home)
        .canonicalize()
        .map(|c| c.to_string_lossy().into_owned())
        .unwrap_or_else(|_| home.clone());
    let limit = crate::vmname::Limit(crate::vmname::home_limit(&physical, true).0);
    let expected = limit.name(workspace);
    if Path::new(&instance_marker(profile, &expected)).exists() {
        return expected;
    }
    // A profile restored from a different path can hold an instance made
    // under a previous socket limit. Only a unique, valid truncation of this
    // exact workspace's name, confirmed by a persistent instance marker, is
    // accepted.
    let suffix: String = expected
        .chars()
        .skip(expected.chars().count().saturating_sub(9))
        .collect();
    let mut candidates: Vec<String> = Vec::new();
    if let Ok(entries) = std::fs::read_dir(&home) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !entry.path().is_dir()
                || !name.ends_with(&suffix)
                || crate::vmname::Limit(name.len()).name(workspace) != name
            {
                continue;
            }
            if !Path::new(&instance_marker(profile, &name)).exists() {
                continue;
            }
            candidates.push(name);
        }
    }
    if candidates.len() == 1 {
        return candidates.pop().expect("one candidate");
    }
    expected
}

/// The single persistent environment of this profile: its transfer directory
/// and the VM instance inside it.
pub fn environment_dir(profile: &str) -> String {
    let saved = paths::join(profile, "environment.json");
    if let Ok(bytes) = std::fs::read_to_string(&saved) {
        #[derive(serde::Deserialize)]
        struct Record {
            directory: String,
        }
        if let Ok(record) = serde_json::from_str::<Record>(&bytes)
            && Path::new(&record.directory).is_absolute()
        {
            return record.directory;
        }
    }
    // Workbench-era records name the workspace directly.
    let workbench = paths::join(profile, "workbench.json");
    if let Ok(bytes) = std::fs::read_to_string(&workbench) {
        #[derive(serde::Deserialize)]
        struct Legacy {
            workspace: String,
        }
        if let Ok(legacy) = serde_json::from_str::<Legacy>(&bytes) {
            let name =
                crate::vmname::home_limit(&instances_root(profile), false).name(&legacy.workspace);
            if Path::new(&legacy.workspace).is_absolute()
                && Path::new(&instance_marker(profile, &name)).exists()
            {
                return legacy.workspace;
            }
        }
    }
    let previous = format!("{}-workspace", paths::clean(profile));
    let name = crate::vmname::home_limit(&instances_root(profile), false).name(&previous);
    if Path::new(&instance_marker(profile, &name)).exists() {
        return previous;
    }
    format!("{}-downloads", paths::clean(profile))
}

/// The environment no VM operation may inherit: host proxies, credentials,
/// and cage's own state variables.
const STRIPPED: &[&str] = &[
    "HTTP_PROXY",
    "HTTPS_PROXY",
    "ALL_PROXY",
    "FTP_PROXY",
    "NO_PROXY",
    "http_proxy",
    "https_proxy",
    "all_proxy",
    "ftp_proxy",
    "no_proxy",
    "ANTHROPIC_API_KEY",
    "CLAUDE_CODE_OAUTH_TOKEN",
    "CREANCE_BUNDLE_PASSWORD",
    "ANTHROPIC_AUTH_TOKEN",
    "CLAUDE_CONFIG_DIR",
    "CODEX_HOME",
    "CODEX_ACCESS_TOKEN",
    "GOOGLE_APPLICATION_CREDENTIALS",
    "GOOGLE_CLOUD_ACCESS_TOKEN",
    "GH_TOKEN",
    "GITHUB_TOKEN",
    "GH_ENTERPRISE_TOKEN",
    "GITHUB_ENTERPRISE_TOKEN",
    "AWS_ACCESS_KEY_ID",
    "AWS_SECRET_ACCESS_KEY",
    "AWS_SESSION_TOKEN",
    "AWS_SHARED_CREDENTIALS_FILE",
    "AWS_CONFIG_FILE",
    "SSH_AUTH_SOCK",
    "SSH_AGENT_PID",
    "BASH_ENV",
    "ENV",
    "CAGE_LIMA_CACHE_DIR",
    "CAGE_LOGICAL_LIMA_HOME",
    "AGENT_VM_STATE_DIR",
    "AGENT_VM_LIMA_HOME",
    "LIMA_HOME",
];

fn sensitive_name(name: &str) -> bool {
    name.starts_with("OTEL_") || name.ends_with("_API_KEY") || STRIPPED.contains(&name)
}

/// The child environment cage's checks see: everything but `STRIPPED`, plus
/// `extra`. Documented and tested here; `limactl` applies the same filter
/// through `env_remove`, and QEMU/ssh children get it applied by us.
fn sanitize_env_pairs(
    vars: impl IntoIterator<Item = (String, String)>,
    extra: &[(&str, String)],
) -> Vec<(String, String)> {
    vars.into_iter()
        .filter(|(k, _)| !sensitive_name(k))
        .chain(extra.iter().map(|(k, v)| (k.to_string(), v.clone())))
        .collect()
}

pub fn sanitized_env(extra: &[(&str, String)]) -> Vec<(String, String)> {
    sanitize_env_pairs(
        std::env::vars_os()
            .filter_map(|(k, v)| Some((k.into_string().ok()?, v.into_string().ok()?))),
        extra,
    )
}

/// Applies `STRIPPED` to a Command the way [`sanitized_env`] documents.
pub fn strip_env(cmd: &mut std::process::Command) {
    // Cover inherited names and overrides already queued on the Command.
    // Do not decode values or require a Unicode process environment.
    let names: Vec<_> = std::env::vars_os()
        .map(|(name, _)| name)
        .chain(cmd.get_envs().map(|(name, _)| name.to_owned()))
        .filter(|name| sensitive_name(&name.to_string_lossy()))
        .collect();
    for name in names {
        cmd.env_remove(name);
    }
}

/// Current executable path suitable for re-spawning helper commands. On
/// Linux, replacing the binary while it is running makes `/proc/self/exe`
/// read as `<path> (deleted)`; using that literal in a ProxyCommand makes
/// every later control connection fail even after the replacement binary is
/// in place. Helper command lines are small and stable across patch builds,
/// so the replacement at the canonical path is the correct re-exec target.
fn normalize_current_exe_path(exe: String) -> String {
    exe.strip_suffix(" (deleted)")
        .map(str::to_owned)
        .unwrap_or(exe)
}

pub fn current_exe_path() -> Result<String, String> {
    let exe = std::env::current_exe()
        .map_err(|e| format!("cannot resolve current exe: {e}"))?
        .to_string_lossy()
        .into_owned();
    Ok(normalize_current_exe_path(exe))
}

// ---------------------------------------------------------------------------
// macOS: the Lima backend (drives `limactl`)
// ---------------------------------------------------------------------------

#[cfg(target_os = "macos")]
mod imp {
    use super::*;

    /// The per-profile Lima home: a short symlink in the temp dir pointing at
    /// the real `state/lima`. Lima's instance sockets must fit UNIX_PATH_MAX,
    /// and a profile stored in a deep temp path cannot, so — like the Go
    /// build's managed storage link — every Lima path goes through the link.
    pub fn lima_home(profile: &str) -> String {
        let real = paths::join(&state_dir(profile), "lima");
        let _ = std::fs::create_dir_all(&real);
        let digest = Sha256::digest(paths::clean(profile).as_bytes());
        let link = format!("/tmp/vmhome-{}-{}", users_uid(), hex::encode(&digest[..4]));
        // Re-create the link when missing or dangling (a cleared temp dir).
        match std::fs::read_link(&link) {
            Ok(_target) if Path::new(&link).exists() => {}
            _ => {
                let _ = std::fs::remove_file(&link);
                let _ = std::os::unix::fs::symlink(&real, &link);
            }
        }
        // Opportunistic GC (M-A5): every profile that ever ran on this
        // machine leaves a `vmhome-<uid>-<hash>` link; deleted profiles
        // leave dangling ones that pile up forever. Prune only links
        // whose target is GONE — a live profile's link is left alone,
        // and a pruned link is cheaply re-created on that profile's
        // next call anyway (the real dir is made above first).
        let prefix = format!("vmhome-{}-", users_uid());
        if let Ok(entries) = std::fs::read_dir("/tmp") {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                let path = entry.path();
                if name.starts_with(&prefix) && path.is_symlink() && !path.exists() {
                    let _ = std::fs::remove_file(&path);
                }
            }
        }
        link
    }

    fn users_uid() -> u32 {
        unsafe { libc::getuid() }
    }

    pub fn limactl(profile: &str, args: &[std::ffi::OsString]) -> std::process::Command {
        let mut cmd = std::process::Command::new("limactl");
        // Strip the inherited environment FIRST, then inject ours: env_remove
        // clears any earlier env() of the same name, and LIMA_HOME itself sits
        // in STRIPPED — setting it before the strip loop silently deleted it,
        // sending every VM operation to the global ~/.lima (FINDING-010).
        strip_env(&mut cmd);
        cmd.env("LIMA_HOME", lima_home(profile));
        cmd.args(args);
        cmd
    }

    /// Runs `limactl <args>` in this terminal, inheriting stdio.
    pub fn run_attached(profile: &str, args: &[&str]) -> i32 {
        let args: Vec<std::ffi::OsString> = args.iter().map(Into::into).collect();
        match limactl(profile, &args).status() {
            Ok(status) => status.code().unwrap_or(1),
            Err(e) => {
                eprintln!("cannot run limactl: {e}");
                1
            }
        }
    }

    /// Runs `limactl <args>` capturing output; used by management commands.
    pub fn run_captured(profile: &str, args: &[&str]) -> Result<(bool, String), String> {
        let args: Vec<std::ffi::OsString> = args.iter().map(Into::into).collect();
        let out = limactl(profile, &args)
            .output()
            .map_err(|e| e.to_string())?;
        let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
        text.push_str(&String::from_utf8_lossy(&out.stderr));
        Ok((out.status.success(), text))
    }
}

// The glob is the API surface: `lima_home` (and friends) were top-level
// `pub fn`s before the backend split, and lima.rs plus the harness
// regression tools still reach them as `vm::lima_home`. A private glob
// re-export is invisible across modules — macOS failed to compile while
// the Linux CI stayed green, blind to cfg'd-out code it never built.
#[cfg(target_os = "macos")]
pub use imp::*;

/// Lists this profile's VMs.
pub fn list(profile: &str) -> i32 {
    #[cfg(target_os = "macos")]
    {
        run_attached(profile, &["list"])
    }
    #[cfg(not(target_os = "macos"))]
    {
        crate::qemu::list(profile)
    }
}

/// Stops the profile's environment VM if it is running.
pub fn stop_vm(profile: &str, instance: &str) -> i32 {
    #[cfg(target_os = "macos")]
    {
        // `limactl stop` refuses an instance that is already stopped, and a
        // caller that trusts that exit code returns before the rest of its
        // own cleanup (the proxy core stayed up after a failed start). A
        // stopped VM is the goal here.
        if instance_stopped(profile, instance) {
            return 0;
        }
        run_attached(profile, &["stop", instance])
    }
    #[cfg(not(target_os = "macos"))]
    {
        crate::qemu::stop_vm(profile, instance)
    }
}

/// Whether the backend definitely reports this instance as stopped. Only
/// that answer counts: running, broken, an unknown name or a backend that
/// could not be asked all read as false, and the stop is then attempted.
pub fn instance_stopped(profile: &str, instance: &str) -> bool {
    instance_facts(profile, instance).is_some_and(|facts| !facts.running)
}

/// Reads a `limactl list --json` answer for one instance: true only when
/// the backend answered and that instance's line says `Stopped`.
pub fn reports_stopped(asked_ok: bool, list_output: &str, instance: &str) -> bool {
    asked_ok && facts_from_list(list_output, instance).is_some_and(|facts| !facts.running)
}

/// The egress NAT peers each backend owns — the single source rendered
/// into rules.v4 (guest_bootstrap nat_allows) AND into the up-gate
/// probe's allowlist, so the two can never drift (F-086).
pub const NAT_HOSTS_QEMU: &[&str] = &["10.0.2.2", "10.0.2.3"];
pub const NAT_HOSTS_LIMA: &[&str] = &["192.168.5.2", "192.168.5.3"];

/// This platform's sanctioned NAT /32 destinations.
pub fn nat_allow_hosts() -> &'static [&'static str] {
    if cfg!(target_os = "macos") {
        NAT_HOSTS_LIMA
    } else {
        NAT_HOSTS_QEMU
    }
}

/// Arms the post-provisioning second line of defense (QEMU slirp
/// `restrict=on`) once the up-time egress guard has passed. The
/// `_proof` is the sealed token [`crate::gateprobe::egress_verdict`]
/// mints only on a real pass — a call site that did not come out of a
/// passing verdict cannot type-check (F-099/F-100). The Lima backend
/// has no restrict equivalent — a no-op there. Returns true only when
/// this call armed it.
pub(crate) fn mark_provisioned(
    profile: &str,
    instance: &str,
    _proof: &crate::gateprobe::EgressVerified,
) -> bool {
    #[cfg(target_os = "macos")]
    {
        let _ = (profile, instance);
        false
    }
    #[cfg(not(target_os = "macos"))]
    {
        crate::qemu::mark_provisioned(profile, instance, _proof)
    }
}

/// Opens a shell (or runs a command) inside the environment VM.
pub fn shell(profile: &str, instance: &str, command: &[&str]) -> i32 {
    #[cfg(target_os = "macos")]
    {
        let mut args = vec!["shell", instance];
        args.extend_from_slice(command);
        run_attached(profile, &args)
    }
    #[cfg(not(target_os = "macos"))]
    {
        crate::qemu::shell(profile, instance, command)
    }
}

/// How long a guest command may take when its caller names no budget.
/// No caller needs a guest that stopped answering to pin it (F-146).
pub const GUEST_SCRIPT_BUDGET: Duration = Duration::from_secs(30);

/// Runs `sh -s` inside the guest with `script` on stdin, capturing stdout —
/// the escape suite's transport. The child sees the stripped environment.
/// It waits no longer than [`GUEST_SCRIPT_BUDGET`]; a script that honestly
/// needs longer says so through [`guest_script_within`].
pub fn guest_script(profile: &str, instance: &str, script: &str) -> Result<String, String> {
    guest_script_within(profile, instance, script, GUEST_SCRIPT_BUDGET)
}

/// `guest_script` with a deadline, and the deadline covers the whole
/// call: finding the guest is paid out of the same budget as reaching it
/// and running the script. A guest that stops answering must not pin the
/// caller forever: on expiry the transport process is killed and the call
/// fails, while the script itself may still be running inside the guest —
/// callers give their scripts their own timeouts.
pub fn guest_script_within(
    profile: &str,
    instance: &str,
    script: &str,
    budget: Duration,
) -> Result<String, String> {
    let until = std::time::Instant::now() + budget;
    feed_script(
        &mut guest_command(profile, instance, until)?,
        script,
        left(until),
    )
    .map(|answer| answer.stdout)
}

/// What is left of a budget that started when the call did.
fn left(until: std::time::Instant) -> Duration {
    until.saturating_duration_since(std::time::Instant::now())
}

/// `guest_script_within` for a caller that takes the script's own word for
/// whether it worked. The transport hands the script's exit code through,
/// so a script that exits with anything but zero is an error, whatever it
/// printed. The plain call only says what was printed: a material push used
/// to be marked as taken because a script that had failed printed nothing
/// and came back in time (F-150).
pub fn guest_script_ok_within(
    profile: &str,
    instance: &str,
    script: &str,
    budget: Duration,
) -> Result<String, String> {
    let until = std::time::Instant::now() + budget;
    ended_well(feed_script(
        &mut guest_command(profile, instance, until)?,
        script,
        left(until),
    )?)
}

/// The answer to a script that had to work: what it printed when it ended
/// with zero, and otherwise an error naming how it ended — whatever it
/// printed on the way.
fn ended_well(answer: GuestAnswer) -> Result<String, String> {
    match answer.status {
        Some(status) if status.success() => Ok(answer.stdout),
        Some(status) => Err(format!("guest script ended with {status}")),
        None => Err("guest script did not end".to_owned()),
    }
}

/// The transport of every guest script, on every backend: ssh to the
/// account, which starts the script through the account's login shell —
/// `/bin/sh`, since N8 — and nothing else.
///
/// macOS used to go through `limactl shell`. Lima wraps what it is given
/// in a login bash of its own (`… ; exec /bin/bash -l -c '…'`), and that
/// bash reads the session user's startup files before the script runs
/// (seen on a real machine: `~/.bashrc` planted, the wire probe answered
/// `route`). Lima's own health checks at boot travel the same way, which
/// is a gap left open on purpose — the guest's login shell cannot be
/// Lima's business — but nothing the host *asks* the guest goes there
/// any more. `until` is the caller's deadline: the instance listing that
/// finds the guest's port ends with it, not after it.
fn guest_command(
    profile: &str,
    instance: &str,
    until: std::time::Instant,
) -> Result<std::process::Command, String> {
    use std::process::Command;
    let target = ssh_target_until(profile, instance, Some(until))?;
    let mut cmd = Command::new("ssh");
    apply_ssh_options(&mut cmd, &target)?;
    cmd.arg("-o")
        .arg("StrictHostKeyChecking=yes")
        .arg("127.0.0.1")
        .args(["sh", "-s"]);
    Ok(cmd)
}

/// What came back from a guest script: how it ended, and what it printed.
/// The two travel together — a reader that only looks at one of them is
/// reading half the answer.
#[derive(Debug)]
pub struct GuestAnswer {
    /// `None` when the script had not ended by the time its caller gave up.
    pub status: Option<std::process::ExitStatus>,
    pub stdout: String,
}

/// Feeds `script` to a `sh -s` command's stdin and collects its stdout.
/// There is no way to wait without a deadline: every guest call names one.
fn feed_script(
    cmd: &mut std::process::Command,
    script: &str,
    budget: Duration,
) -> Result<GuestAnswer, String> {
    use std::io::Write as _;
    use std::process::Stdio;
    use std::time::Instant;
    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = cmd.spawn().map_err(|e| format!("guest exec: {e}"))?;
    child
        .stdin
        .take()
        .expect("piped stdin")
        .write_all(script.as_bytes())
        .map_err(|e| format!("guest exec stdin: {e}"))?;
    // The stdout pipe is drained on its own thread: waiting for it to close
    // could hang on a transport that inherited the fd.
    let mut stdout = child.stdout.take().expect("piped stdout");
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        use std::io::Read as _;
        let mut buf = Vec::new();
        let _ = stdout.read_to_end(&mut buf);
        let _ = tx.send(buf);
    });
    let deadline = Instant::now() + budget;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(100));
            }
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
            Err(e) => return Err(format!("guest exec wait: {e}")),
        }
    };
    let out = rx.recv_timeout(Duration::from_secs(2)).unwrap_or_default();
    if status.is_none() {
        return Err(format!("guest exec timed out after {}s", budget.as_secs()));
    }
    Ok(GuestAnswer {
        status,
        stdout: String::from_utf8_lossy(&out).into_owned(),
    })
}

/// Applies the cage ssh discipline to a Command: its own configuration and
/// no other, our key, pinned host key, the generated identity, no control
/// sockets, nothing of the host carried into the guest, batch mode. The
/// destination (and any remote command) is appended by the caller.
pub fn apply_ssh_options(
    cmd: &mut std::process::Command,
    target: &SshTarget,
) -> Result<(), String> {
    strip_env(cmd);
    // The connection reads no configuration but its own (F-157). What the
    // host user's `~/.ssh/config` — or the system's — could add to it is
    // not the product's to give the guest: a `RemoteForward` under
    // `Host *` hands the guest a port on the host, `ForwardAgent yes`
    // hands it the host's ssh agent, `ControlMaster auto` lets the next
    // connection ride one authenticated before the guest's rules were in
    // place. `-o` comes first and wins for most keywords, but it cannot
    // take a forward away; only reading no file can. `-F` is last-wins, so
    // this stays the first argument and nothing may name another file.
    cmd.arg("-F").arg("/dev/null");
    cmd.arg("-p")
        .arg(target.port.to_string())
        .arg("-i")
        .arg(&target.key)
        .arg("-o")
        .arg("BatchMode=yes")
        .arg("-o")
        .arg("IdentitiesOnly=yes")
        .arg("-o")
        .arg(format!("UserKnownHostsFile={}", target.known_hosts))
        .arg("-o")
        .arg(format!("HostKeyAlias={}", target.host_key_alias))
        .arg("-o")
        .arg(format!("User={}", target.user))
        .arg("-o")
        .arg("ControlMaster=no")
        .arg("-o")
        .arg("ControlPath=none")
        .arg("-o")
        .arg("ConnectTimeout=10")
        .arg("-o")
        .arg("ServerAliveInterval=5")
        .arg("-o")
        .arg("ServerAliveCountMax=3")
        // Kept although no file is read: each holds on its own, should one
        // ever be read again.
        .arg("-o")
        .arg("ForwardAgent=no")
        .arg("-o")
        .arg("ForwardX11=no")
        .arg("-o")
        .arg("ForwardX11Trusted=no")
        .arg("-o")
        .arg("PermitLocalCommand=no");
    // Provisioning restarts systemd-networkd under an in-flight ssh poll;
    // without server keepalives that blackholed TCP session can sit silent
    // for minutes even though the guest is healthy again. Fifteen seconds is
    // long enough for a busy boot, short enough for the cloud-init retry loop.
    // Deliberately NO StrictHostKeyChecking here: OpenSSH honors the FIRST
    // -o for a name, so a caller's later override would be silently dead.
    // The first-ever connect (runner::wait_ssh) passes accept-new to pin
    // the key; every later consumer passes yes.
    let control = effective_control_transport(
        std::env::var(crate::control::CONTROL_TRANSPORT_ENV)
            .ok()
            .as_deref(),
        target,
    )?;
    if control == crate::control::ControlTransport::Ip
        && target.boot_network_mode == Some(crate::runtime::RuntimeNetworkMode::None)
    {
        return Err(
            "当前 VM 以无运行时网卡启动，IP ssh 控制面不存在；请不要显式设置 CREANCE_CONTROL_TRANSPORT=ip"
                .to_owned(),
        );
    }
    match control {
        crate::control::ControlTransport::Ip => {}
        crate::control::ControlTransport::Vsock => {
            if target.vsock_cid == 0 {
                return Err(format!(
                    "{}=vsock 要求实例带 vhost-vsock；当前实例没有可用 CID",
                    crate::control::CONTROL_TRANSPORT_ENV
                ));
            }
            if !target.vsock_control_ready {
                return Err(format!(
                    "{}=vsock 要求 generation>=2 的 provisioning；请重建环境以安装 creance-sshwire",
                    crate::control::CONTROL_TRANSPORT_ENV
                ));
            }
            let exe = current_exe_path()?;
            cmd.arg("-o").arg(vsock_proxy_command(&exe, target));
        }
    }
    Ok(())
}

fn effective_control_transport(
    requested: Option<&str>,
    target: &SshTarget,
) -> Result<crate::control::ControlTransport, String> {
    // A live boot contract is authoritative. The env var selects the shape
    // of a NEW boot; once qemu is running, later ssh consumers must follow
    // the contract instead of inheriting the boot-time intent. This matters
    // for seal/reboot: the final intent may be vsock while the temporary
    // provisioning boot is deliberately IP+NAT.
    if let Some(boot) = target.boot_control_transport {
        return Ok(boot);
    }
    crate::control::parse_control_transport(requested)
}

fn vsock_proxy_command(exe: &str, target: &SshTarget) -> String {
    format!(
        "ProxyCommand={} control-stdio {} {}",
        shell_quote(exe),
        target.vsock_cid,
        crate::vsockctl::SSH_VSOCK_PORT
    )
}

fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\''"))
}

/// The ssh host-key alias for an instance — pining identity, not address.
pub fn host_key_alias(instance: &str) -> String {
    #[cfg(target_os = "macos")]
    {
        format!("lima-{instance}")
    }
    #[cfg(not(target_os = "macos"))]
    {
        format!("creance-{instance}")
    }
}

/// The backend's ssh coordinates for this instance (tunnel, escape probes,
/// shell). Refuses when the instance is not running.
pub fn ssh_target(profile: &str, instance: &str) -> Result<SshTarget, String> {
    ssh_target_until(profile, instance, None)
}

/// How long `limactl list --json` may take when the caller has no deadline
/// of its own. A healthy Lima home answers in tens of milliseconds; one
/// whose guest stopped answering has no reason to answer at all, and no
/// caller may be left waiting for that.
#[cfg(target_os = "macos")]
const LIST_BUDGET: Duration = Duration::from_secs(10);

/// `ssh_target`, for a caller whose deadline is `until`: the instance
/// listing behind it ends with that deadline, not after it.
fn ssh_target_until(
    profile: &str,
    instance: &str,
    until: Option<std::time::Instant>,
) -> Result<SshTarget, String> {
    #[cfg(target_os = "macos")]
    {
        let home = lima_home(profile);
        let text = lima_instances(profile, until)?;
        let mut port = None;
        for line in text.lines() {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(line)
                && v["name"] == instance
            {
                port = v["sshLocalPort"].as_u64().map(|p| p as u16);
                break;
            }
        }
        let Some(port) = port else {
            return Err(format!("instance {instance} is not running"));
        };
        let user = crate::guestprofile::Profile::load_or_create(profile)
            .map_err(|e| format!("guest profile unavailable: {e}"))?
            .username;
        Ok(SshTarget {
            port,
            user,
            key: paths::join(&home, "_config/user"),
            known_hosts: paths::join(&home, &format!("{instance}/ssh.known_hosts")),
            host_key_alias: host_key_alias(instance),
            vsock_cid: 0,
            vsock_control_ready: false,
            boot_network_mode: None,
            boot_control_transport: None,
        })
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = until;
        crate::qemu::ssh_target(profile, instance)
    }
}

/// What Lima reports about its instances, read under a deadline: the
/// shorter of [`LIST_BUDGET`] and whatever is left of the caller's own.
///
/// FINDING-010 discipline, same as the imp::limactl helper: strip the
/// inherited environment FIRST, then set LIMA_HOME — a user shell
/// exporting LIMA_HOME would otherwise send this query to the global Lima
/// home while every other operation used ours.
#[cfg(target_os = "macos")]
fn lima_instances(profile: &str, until: Option<std::time::Instant>) -> Result<String, String> {
    let budget = until.map_or(LIST_BUDGET, left).min(LIST_BUDGET);
    let mut cmd = std::process::Command::new("limactl");
    strip_env(&mut cmd);
    cmd.env("LIMA_HOME", lima_home(profile))
        .args(["list", "--json"]);
    let out = bounded_output(&mut cmd, budget, "limactl list")?;
    String::from_utf8(out.stdout).map_err(|e| format!("limactl list: {e}"))
}

/// `Command::output` with a deadline. stdout is collected and stderr is
/// not: reading two pipes without a standstill takes a thread each, and
/// the callers here never read the second. A command that has not ended
/// by its deadline is killed and reported as a timeout.
#[cfg(any(target_os = "macos", test))]
fn bounded_output(
    cmd: &mut std::process::Command,
    budget: Duration,
    what: &str,
) -> Result<std::process::Output, String> {
    use std::io::Read as _;
    use std::process::Stdio;
    use std::time::Instant;
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = cmd.spawn().map_err(|e| format!("{what} failed: {e}"))?;
    let mut stdout = child.stdout.take().expect("piped stdout");
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = tx.send(stdout.read_to_end(&mut buf).map(|_| buf));
    });
    let deadline = Instant::now() + budget;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(50));
            }
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("{what} timed out after {}ms", budget.as_millis()));
            }
            Err(e) => return Err(format!("{what} wait: {e}")),
        }
    };
    // Partial stdout can say "Stopped" even though the query failed.
    if !status.success() {
        return Err(format!("{what} failed: {status}"));
    }
    let out = rx
        .recv_timeout(deadline.saturating_duration_since(Instant::now()))
        .map_err(|e| format!("{what} stdout: {e}"))?
        .map_err(|e| format!("{what} stdout: {e}"))?;
    Ok(std::process::Output {
        status,
        stdout: out,
        stderr: Vec::new(),
    })
}

/// Starts the environment VM. The intent describes NEW boots only; a live
/// boot contract remains authoritative for consumers of the running VM.
pub fn up(profile: &str, instance: &str, intent: &crate::runtime::BootRuntimeIntent) -> i32 {
    #[cfg(target_os = "macos")]
    {
        if intent.network != crate::runtime::RuntimeNetworkMode::Nat
            || intent.control != crate::control::ControlTransport::Ip
        {
            eprintln!(
                "当前 macOS/Lima 后端不支持 runtime_network={} control_transport={}；拒绝静默降级为 NAT+IP",
                intent.network.as_str(),
                intent.control.as_str()
            );
            return 1;
        }
        run_attached(profile, &["start", instance])
    }
    #[cfg(not(target_os = "macos"))]
    {
        crate::qemu::up(profile, instance, intent)
    }
}

/// Creates (provisions) the environment VM. Unifies with the sibling
/// `-> i32` surface: errors print and return 1.
pub fn setup_instance(profile: &str, instance: &str, options: &SetupOptions) -> i32 {
    #[cfg(target_os = "macos")]
    {
        if let Err(e) = crate::lima::setup_instance(profile, instance, options) {
            eprintln!("creance: {e}");
            return 1;
        }
        let yaml = paths::join(
            &paths::join(&state_dir(profile), "setup"),
            &format!("{instance}.yaml"),
        );
        run_attached(profile, &["create", &yaml])
    }
    #[cfg(not(target_os = "macos"))]
    {
        match crate::qemu::setup_instance(profile, instance, options) {
            Ok(code) => code,
            Err(e) => {
                eprintln!("creance: {e}");
                1
            }
        }
    }
}

/// Deletes the instance outright — the VM disk, not the host workspace.
/// Reserved for explicit replacement operations. Ordinary setup is create-only.
pub fn delete(profile: &str, instance: &str) -> i32 {
    #[cfg(target_os = "macos")]
    {
        run_attached(profile, &["delete", "-f", instance])
    }
    #[cfg(not(target_os = "macos"))]
    {
        crate::qemu::delete(profile, instance)
    }
}

/// What the backend reports of one instance, for whoever only reports it
/// (the status). A `None` member is a fact this backend does not have —
/// never filled in from what was asked for at setup.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InstanceFacts {
    pub running: bool,
    pub cpus: Option<u32>,
    pub memory_bytes: Option<u64>,
    pub disk_bytes: Option<u64>,
    pub arch: Option<String>,
}

/// A single observation, including the reported sizes. Only a confirmed
/// stop yields `Some` with `running == false`. A missing instance or
/// inconclusive backend evidence yields `None`.
pub fn instance_facts(profile: &str, instance: &str) -> Option<InstanceFacts> {
    #[cfg(target_os = "macos")]
    {
        let text = lima_instances(profile, None).ok()?;
        facts_from_list(&text, instance)
    }
    #[cfg(not(target_os = "macos"))]
    {
        // The QEMU backend answers only whether it runs; its sizes are
        // not read here (no Linux machine to verify that on).
        Some(InstanceFacts {
            running: crate::qemu::observed_running(profile, instance)?,
            ..Default::default()
        })
    }
}

/// One instance's facts out of `limactl list --json` output: one JSON
/// object per line, the instance's own report of what it runs with.
pub(crate) fn facts_from_list(text: &str, instance: &str) -> Option<InstanceFacts> {
    let mut matches = text
        .lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .filter(|v| v["name"] == instance);
    let v = matches.next()?;
    if matches.next().is_some() {
        return None;
    }
    let running = match v["status"].as_str()? {
        "Running" => true,
        "Stopped" => false,
        _ => return None,
    };
    Some(InstanceFacts {
        running,
        cpus: v["cpus"].as_u64().and_then(|n| u32::try_from(n).ok()),
        memory_bytes: v["memory"]
            .as_u64()
            .or_else(|| v["memory"].as_str().and_then(size_bytes)),
        disk_bytes: v["disk"]
            .as_u64()
            .or_else(|| v["disk"].as_str().and_then(size_bytes)),
        arch: v["arch"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(str::to_owned),
    })
}

/// Lima 2.3 writes sizes as a number of bytes; older versions wrote
/// `8GiB` or `512MiB`. Anything else is not a size this can read.
fn size_bytes(s: &str) -> Option<u64> {
    let at = s.find(|c: char| c.is_ascii_alphabetic()).unwrap_or(s.len());
    let (number, unit) = s.split_at(at);
    let n: u64 = number.trim().parse().ok()?;
    let power = match unit.trim() {
        "" | "B" => 0,
        "KiB" | "KB" | "K" => 1,
        "MiB" | "MB" | "M" => 2,
        "GiB" | "GB" | "G" => 3,
        "TiB" | "TB" | "T" => 4,
        _ => return None,
    };
    n.checked_mul(1024u64.checked_pow(power)?)
}

/// Legacy liveness check, also used during boot. A negative answer
/// is not proof of a stop. Use [`instance_stopped`] for that.
pub fn instance_running(profile: &str, instance: &str) -> bool {
    #[cfg(target_os = "macos")]
    {
        instance_facts(profile, instance).is_some_and(|facts| facts.running)
    }
    #[cfg(not(target_os = "macos"))]
    {
        crate::qemu::instance_running(profile, instance)
    }
}

/// How many workspace mounts this instance's config declares — the escape
/// probe's input (exactly one is contained; anything else, or anything the
/// parser cannot count, is an escape).
pub fn declared_mount_count(profile: &str, instance: &str) -> Result<usize, String> {
    #[cfg(target_os = "macos")]
    {
        count_declared_mounts(&instance_marker(profile, instance))
    }
    #[cfg(not(target_os = "macos"))]
    {
        crate::qemu::declared_mounts(profile, instance).map(|mounts| mounts.len())
    }
}

/// Counts `location` entries in a Lima instance YAML, fail-closing on
/// anything uncountable (merge keys, malformed structure — FINDING-016).
/// Pure parsing: compiled everywhere, exercised by tests on every host.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn count_declared_mounts(lima_yaml: &str) -> Result<usize, String> {
    let text =
        std::fs::read_to_string(lima_yaml).map_err(|e| format!("lima.yaml unreadable: {e}"))?;
    let root: serde_yaml::Value =
        serde_yaml::from_str(&text).map_err(|_| "lima.yaml is not valid YAML".to_owned())?;
    let mapping = root
        .as_mapping()
        .ok_or_else(|| "lima.yaml root is not a mapping".to_owned())?;
    if mapping.contains_key("<<") {
        return Err("lima.yaml uses merge keys; probe cannot count mounts".to_owned());
    }
    let Some(mounts) = mapping.get(serde_yaml::Value::String("mounts".into())) else {
        return Ok(0);
    };
    let entries = mounts
        .as_sequence()
        .ok_or_else(|| "mounts is not a sequence".to_owned())?;
    let mut count = 0;
    for entry in entries {
        let m = entry
            .as_mapping()
            .ok_or_else(|| "mounts entry is not a mapping".to_owned())?;
        if m.contains_key("<<") {
            return Err("mounts entry uses merge keys; probe cannot count".to_owned());
        }
        count += m
            .iter()
            .filter(|(k, _)| {
                k.as_str()
                    .map(|key| key.eq_ignore_ascii_case("location"))
                    .unwrap_or(false)
            })
            .count();
    }
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listed(instance: &str, status: &str) -> String {
        format!(r#"{{"name":"{instance}","status":"{status}"}}"#)
    }

    #[test]
    fn the_facts_of_an_instance_are_what_it_says_not_what_was_asked_for() {
        let text = format!(
            "{}\n{}\n{}\n",
            listed("env-other", "Running"),
            r#"{"name":"env-downloads-1","status":"Running","cpus":4,"memory":8589934592,"disk":25769803776,"arch":"aarch64"}"#,
            r#"{"name":"env-old","status":"Stopped","cpus":2,"memory":"8GiB","disk":"512MiB"}"#,
        );
        assert_eq!(
            facts_from_list(&text, "env-downloads-1"),
            Some(InstanceFacts {
                running: true,
                cpus: Some(4),
                memory_bytes: Some(8 * 1024 * 1024 * 1024),
                disk_bytes: Some(24 * 1024 * 1024 * 1024),
                arch: Some("aarch64".to_owned()),
            })
        );
        // An older Lima wrote sizes as strings; one with no arch has none.
        assert_eq!(
            facts_from_list(&text, "env-old"),
            Some(InstanceFacts {
                running: false,
                cpus: Some(2),
                memory_bytes: Some(8 * 1024 * 1024 * 1024),
                disk_bytes: Some(512 * 1024 * 1024),
                arch: None,
            })
        );
        assert_eq!(facts_from_list(&text, "env-never"), None);
        assert_eq!(facts_from_list("", "env-downloads-1"), None);
        assert_eq!(facts_from_list("not json", "env-downloads-1"), None);
    }

    #[test]
    fn observed_vm_status_from_lima_requires_one_definite_answer() {
        let it = "env-1";
        for answer in [
            listed(it, "Broken"),
            listed(it, "Starting"),
            format!(r#"{{"name":"{it}"}}"#),
            format!("{}\n{}", listed(it, "Stopped"), listed(it, "Running")),
        ] {
            assert_eq!(facts_from_list(&answer, it), None, "{answer}");
            assert!(!reports_stopped(true, &answer, it));
        }
        assert!(!reports_stopped(false, &listed(it, "Stopped"), it));
    }

    #[test]
    fn a_size_this_cannot_read_is_no_size() {
        assert_eq!(size_bytes("1024"), Some(1024));
        assert_eq!(size_bytes("2GiB"), Some(2 * 1024 * 1024 * 1024));
        assert_eq!(size_bytes("1TiB"), Some(1 << 40));
        for unreadable in ["GiB", "-1GiB", "1PiB", "many GiB", "1 GiB extra"] {
            assert_eq!(size_bytes(unreadable), None, "{unreadable}");
        }
        // More than a u64 holds is not a size either.
        assert_eq!(size_bytes("18446744073709551616"), None);
    }

    #[test]
    fn only_a_definite_stopped_answer_counts() {
        let (it, other) = ("env-downloads-1", "env-downloads-2");
        let says = |asked_ok: bool, who: &str, status: &str| {
            reports_stopped(asked_ok, &listed(who, status), it)
        };
        assert!(says(true, it, "Stopped"));
        // Up, or in a state limactl refuses to stop: not "already stopped".
        assert!(!says(true, it, "Running"));
        assert!(!says(true, it, "Broken"));
        // Another instance being stopped says nothing about this one.
        assert!(!says(true, other, "Stopped"));
        // A backend that could not be asked, or that does not know the name.
        assert!(!says(false, it, "Stopped"));
        assert!(!reports_stopped(true, "[]", it));
        assert!(!reports_stopped(true, "", it));
    }

    #[test]
    fn the_answer_is_read_past_log_lines_and_other_instances() {
        let (it, other) = ("env-downloads-1", "env-downloads-2");
        let before = format!(
            "WARN[0000] experimental format\n{}\n{}\n",
            listed(other, "Running"),
            listed(it, "Stopped")
        );
        assert!(reports_stopped(true, &before, it));
        let after = format!("{}\nWARN[0000] trailing warning", listed(it, "Stopped"));
        assert!(reports_stopped(true, &after, it));
    }

    #[test]
    fn stop_asks_the_backend_before_it_tells_limactl_to_stop() {
        let src = include_str!("vm.rs");
        let start = src.find("pub fn stop_vm(").unwrap();
        let end = src[start..].find("\n}\n").unwrap() + start;
        let stop = &src[start..end];
        let ask = stop
            .find("if instance_stopped(profile, instance) {\n            return 0;\n        }")
            .expect("an instance the backend reports stopped is already stopped");
        let tell = stop
            .find("run_attached(profile, &[\"stop\", instance])")
            .expect("everything else is stopped for real");
        assert!(ask < tell, "the question comes before limactl stop");
        // Both stop and status use the same deadline-bound, profile-scoped listing.
        let gate = src.find("pub fn instance_stopped(").unwrap();
        let gate_end = src[gate..].find("\n}\n").unwrap() + gate;
        assert!(src[gate..gate_end].contains("instance_facts(profile, instance)"));
        let facts = src.find("pub fn instance_facts(").unwrap();
        let facts_end = src[facts..].find("\n}\n").unwrap() + facts;
        assert!(src[facts..facts_end].contains("lima_instances(profile, None)"));
        let list = src.find("fn lima_instances(").unwrap();
        let list_end = src[list..].find("\n}\n").unwrap() + list;
        let list = &src[list..list_end];
        assert!(
            list.find("strip_env(&mut cmd)").unwrap()
                < list
                    .find("cmd.env(\"LIMA_HOME\", lima_home(profile))")
                    .unwrap()
        );
        assert!(list.contains("bounded_output(&mut cmd, budget, \"limactl list\")"));
    }

    #[test]
    fn host_agent_secrets_and_telemetry_stay_out_of_transport_children() {
        let names = [
            "CREANCE_BUNDLE_PASSWORD",
            "OPENAI_API_KEY",
            "ANTHROPIC_AUTH_TOKEN",
            "GEMINI_API_KEY",
            "GOOGLE_APPLICATION_CREDENTIALS",
            "GOOGLE_API_KEY",
            "GH_TOKEN",
            "GITHUB_TOKEN",
            "SSH_AUTH_SOCK",
            "CODEX_HOME",
            "CLAUDE_CONFIG_DIR",
            "AWS_SECRET_ACCESS_KEY",
            "AWS_SESSION_TOKEN",
            "OTEL_EXPORTER_OTLP_HEADERS",
            "OTEL_EXPORTER_OTLP_ENDPOINT",
            "OTEL_EXPORTER_OTLP_LOGS_HEADERS",
            "OTEL_RESOURCE_ATTRIBUTES",
            "MY_PROVIDER_API_KEY",
            "BASH_ENV",
        ];
        let input = names.map(|n| (n.to_owned(), "fixture".to_owned()));
        let mut cmd = std::process::Command::new("unused");
        cmd.envs(input.clone()).env("LANG", "C");
        strip_env(&mut cmd);
        let allowed = sanitize_env_pairs(input, &[]);
        assert!(allowed.is_empty(), "{allowed:?}");
        let entries: std::collections::HashMap<_, _> = cmd.get_envs().collect();
        for name in names {
            assert_eq!(
                entries.get(std::ffi::OsStr::new(name)),
                Some(&None),
                "{name}"
            );
        }
        assert_eq!(
            entries.get(std::ffi::OsStr::new("LANG")),
            Some(&Some(std::ffi::OsStr::new("C")))
        );
    }

    #[test]
    fn env_strips_proxies_and_credentials() {
        let input = vec![
            ("HTTP_PROXY".to_owned(), "http://corp:3128".to_owned()),
            (
                "ANTHROPIC_API_KEY".to_owned(),
                "dummy-test-value".to_owned(),
            ),
            ("PATH".to_owned(), "/usr/bin".to_owned()),
        ];
        let env = sanitize_env_pairs(input, &[]);
        assert!(!env.iter().any(|(k, _)| k == "HTTP_PROXY"));
        assert!(!env.iter().any(|(k, _)| k == "ANTHROPIC_API_KEY"));
        assert!(env.iter().any(|(k, _)| k == "PATH"));
        // Extra values pass through.
        let env = sanitize_env_pairs([], &[("LIMA_HOME", "/tmp/lima".to_owned())]);
        assert!(
            env.iter()
                .any(|(k, v)| k == "LIMA_HOME" && v == "/tmp/lima")
        );
    }

    #[test]
    fn nat_allow_hosts_are_pinned_to_the_backend_tables() {
        // F-091: the exact sanctioned hosts — adding an entry would
        // silently widen BOTH rules.v4 and the up-gate allowlist.
        assert_eq!(NAT_HOSTS_QEMU, ["10.0.2.2", "10.0.2.3"]);
        assert_eq!(NAT_HOSTS_LIMA, ["192.168.5.2", "192.168.5.3"]);
        assert_eq!(
            nat_allow_hosts(),
            if cfg!(target_os = "macos") {
                NAT_HOSTS_LIMA
            } else {
                NAT_HOSTS_QEMU
            }
        );
    }

    #[test]
    fn environment_dir_falls_back_to_downloads() {
        let dir = std::env::temp_dir().join(format!("cage-vm-{}", std::process::id()));
        let profile = dir.to_string_lossy().into_owned();
        std::fs::create_dir_all(&profile).unwrap();
        assert_eq!(environment_dir(&profile), format!("{profile}-downloads"));
        std::fs::remove_dir_all(&profile).unwrap();
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn limactl_carries_lima_home_despite_stripping() {
        // FINDING-010 regression: STRIPPED contains LIMA_HOME, so an env()
        // issued before the strip loop was silently deleted.
        let profile = std::env::temp_dir()
            .join(format!("cage-env-{}", crate::token()[..12].to_owned()))
            .to_string_lossy()
            .into_owned();
        let cmd = limactl(&profile, &[]);
        let seen: Vec<_> = cmd
            .get_envs()
            .filter(|(k, _)| k.to_string_lossy() == "LIMA_HOME")
            .collect();
        assert_eq!(seen.len(), 1, "LIMA_HOME must be set exactly once");
        let value = seen[0]
            .1
            .expect("set, not removed")
            .to_string_lossy()
            .into_owned();
        assert_eq!(value, lima_home(&profile));
        let _ = std::fs::remove_dir_all(&profile);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn lima_home_is_a_short_link() {
        let profile = std::env::temp_dir()
            .join(format!("cage-link-{}", crate::token()[..12].to_owned()))
            .to_string_lossy()
            .into_owned();
        let home = lima_home(&profile);
        // Short, hash-spaced link in the temp dir.
        assert!(home.starts_with("/tmp/vmhome-"), "{home}");
        // It resolves to the real state/lima directory.
        let resolved = std::fs::read_link(&home)
            .unwrap()
            .to_string_lossy()
            .into_owned();
        assert!(resolved.ends_with("state/lima"), "{resolved}");
        // Survives a dangling-link scenario (temp cleared, real dir back).
        std::fs::remove_dir_all(&profile).unwrap();
        std::fs::create_dir_all(&resolved).unwrap();
        std::fs::remove_file(&home).ok();
        let again = lima_home(&profile);
        assert!(std::path::Path::new(&again).exists(), "{again}");
        std::fs::remove_dir_all(&profile).unwrap();
        let _ = std::fs::remove_file(&home);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn lima_home_prunes_dangling_sibling_links() {
        // M-A5: a dead profile's short link dangles forever — lima_home
        // must sweep it while planting its own, and leave live links
        // (its own just-created one included) untouched.
        let profile = std::env::temp_dir()
            .join(format!("cage-gc-{}", crate::token()[..12].to_owned()))
            .to_string_lossy()
            .into_owned();
        let home = lima_home(&profile);
        // home is /tmp/vmhome-<uid>-<hash>: another profile's link shares
        // the "/tmp/vmhome-<uid>-" prefix.
        let prefix = &home[..=home.rfind('-').unwrap()];
        let gone_target = std::env::temp_dir()
            .join(format!("cage-gone-{}", crate::token()[..8].to_owned()))
            .to_string_lossy()
            .into_owned();
        let dangling = format!("{prefix}deadbeef");
        std::os::unix::fs::symlink(&gone_target, &dangling).unwrap();
        assert!(
            !std::path::Path::new(&dangling).exists(),
            "link must dangle"
        );
        let _ = lima_home(&profile);
        assert!(
            std::fs::read_link(&dangling).is_err(),
            "dangling link not pruned: {dangling}"
        );
        assert!(std::path::Path::new(&home).exists(), "own link must live");
        std::fs::remove_dir_all(&profile).unwrap();
        let _ = std::fs::remove_file(&home);
    }

    #[test]
    fn vsock_proxy_command_shell_quotes_the_executable() {
        let target = SshTarget {
            port: 22,
            user: "dev".to_owned(),
            key: "key".to_owned(),
            known_hosts: "kh".to_owned(),
            host_key_alias: "alias".to_owned(),
            vsock_cid: 12345,
            vsock_control_ready: true,
            boot_network_mode: None,
            boot_control_transport: None,
        };
        assert_eq!(
            vsock_proxy_command("/tmp/creance", &target),
            "ProxyCommand='/tmp/creance' control-stdio 12345 2222"
        );
        assert_eq!(shell_quote("a'b"), "'a'\''b'");
    }

    #[test]
    fn current_exe_path_strips_linux_deleted_suffix() {
        assert_eq!(
            normalize_current_exe_path("/tmp/creance (deleted)".to_owned()),
            "/tmp/creance"
        );
        assert_eq!(
            normalize_current_exe_path("/tmp/creance".to_owned()),
            "/tmp/creance"
        );
    }

    #[test]
    fn ssh_options_include_blackhole_keepalives() {
        let target = SshTarget {
            port: 22,
            user: "dev".to_owned(),
            key: "key".to_owned(),
            known_hosts: "kh".to_owned(),
            host_key_alias: "alias".to_owned(),
            vsock_cid: 12345,
            vsock_control_ready: true,
            boot_network_mode: None,
            boot_control_transport: None,
        };
        let mut cmd = std::process::Command::new("ssh");
        apply_ssh_options(&mut cmd, &target).unwrap();
        let args: Vec<String> = cmd
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        for needle in [
            "ConnectTimeout=10",
            "ServerAliveInterval=5",
            "ServerAliveCountMax=3",
        ] {
            assert!(
                args.windows(2).any(|w| w[0] == "-o" && w[1] == needle),
                "missing -o {needle}: {args:?}"
            );
        }
    }

    /// A target as the Lima backend hands them out: reached over IP.
    fn an_ip_target() -> SshTarget {
        SshTarget {
            port: 2222,
            user: "dev".to_owned(),
            key: "key".to_owned(),
            known_hosts: "kh".to_owned(),
            host_key_alias: "alias".to_owned(),
            vsock_cid: 0,
            vsock_control_ready: false,
            boot_network_mode: None,
            boot_control_transport: None,
        }
    }

    /// The worst a host user's `~/.ssh/config` can say under `Host *`:
    /// a control socket, the agent and an X display forwarded, a command
    /// on the host after the connection, three forwards into and out of the
    /// guest.
    fn a_host_configuration(dir: &Path) -> std::path::PathBuf {
        let config = dir.join("host.conf");
        std::fs::write(
            &config,
            format!(
                "Host *\n\
                 ControlMaster auto\n\
                 ControlPath {dir}/cm-%C\n\
                 ForwardAgent yes\n\
                 ForwardX11 yes\n\
                 ForwardX11Trusted yes\n\
                 PermitLocalCommand yes\n\
                 LocalCommand touch {dir}/local-command-ran\n\
                 RemoteForward 18080 127.0.0.1:8080\n\
                 LocalForward 18081 127.0.0.1:81\n\
                 DynamicForward 11080\n",
                dir = dir.display()
            ),
        )
        .unwrap();
        config
    }

    /// What ssh itself resolves for the command `apply_ssh_options`
    /// builds, asked with `ssh -G`: it prints and exits, so nothing is
    /// connected to. With `host_configuration` the host's file is put where
    /// the command's own is.
    fn resolved_by_ssh(target: &SshTarget, host_configuration: Option<&Path>) -> String {
        let mut cmd = std::process::Command::new("ssh");
        apply_ssh_options(&mut cmd, target).unwrap();
        let mut args: Vec<std::ffi::OsString> = cmd.get_args().map(|a| a.to_os_string()).collect();
        // First, because `-F` is last-wins.
        assert_eq!(&args[..2], ["-F", "/dev/null"], "{args:?}");
        if let Some(config) = host_configuration {
            args[1] = config.as_os_str().to_os_string();
        }
        args.insert(2, "-G".into());
        args.push("creance-resolved".into());
        let out = std::process::Command::new("ssh")
            .args(&args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{args:?}: {:?}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    /// The value ssh resolved for a keyword, if it printed one.
    fn resolved<'a>(text: &'a str, keyword: &str) -> Option<&'a str> {
        text.lines()
            .find(|line| line.starts_with(&format!("{keyword} ")))
            .map(|line| &line[keyword.len() + 1..])
    }

    #[test]
    fn the_connection_reads_no_configuration_but_its_own() {
        // F-157, executed with ssh's own parser. What the connection is
        // told is all there is: nothing rides a control socket, nothing of
        // the host is forwarded or run, and nothing comes from a file.
        let dir = std::env::temp_dir().join(format!("creance-ssh-own-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let text = resolved_by_ssh(&an_ip_target(), None);
        for (keyword, wanted) in [
            ("controlmaster", "false"),
            ("batchmode", "yes"),
            ("identitiesonly", "yes"),
            ("forwardagent", "no"),
            ("forwardx11", "no"),
            ("forwardx11trusted", "no"),
            ("permitlocalcommand", "no"),
            ("user", "dev"),
            ("port", "2222"),
            ("userknownhostsfile", "kh"),
            ("hostkeyalias", "alias"),
        ] {
            assert_eq!(resolved(&text, keyword), Some(wanted), "{keyword}: {text}");
        }
        for keyword in [
            "controlpath",
            "localforward",
            "remoteforward",
            "dynamicforward",
            "localcommand",
            "proxycommand",
            "proxyjump",
        ] {
            assert!(
                matches!(resolved(&text, keyword), None | Some("none")),
                "{keyword} is set, and nothing asked for it: {text}"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_options_hold_wherever_the_host_s_configuration_is_read() {
        // The second layer, on its own: the host's file is back and says
        // the worst it can. The command's own options come first and win —
        // for everything but a forward, which is why the command reads no
        // file at all (F-157).
        let dir = std::env::temp_dir().join(format!("creance-ssh-host-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let config = a_host_configuration(&dir);
        // The file says what it is taken to say.
        let theirs = resolved_by_ssh(&an_ip_target(), Some(&config));
        assert_eq!(
            resolved(&theirs, "remoteforward"),
            Some("18080 [127.0.0.1]:8080")
        );
        for (keyword, wanted) in [
            ("controlmaster", "false"),
            ("forwardagent", "no"),
            ("forwardx11", "no"),
            ("forwardx11trusted", "no"),
            ("permitlocalcommand", "no"),
        ] {
            assert_eq!(
                resolved(&theirs, keyword),
                Some(wanted),
                "{keyword}: {theirs}"
            );
        }
        assert!(
            matches!(resolved(&theirs, "controlpath"), None | Some("none")),
            "{}",
            theirs
        );
        // What `-o` cannot take away.
        assert_eq!(
            resolved(&theirs, "localforward"),
            Some("18081 [127.0.0.1]:81")
        );
        assert_eq!(resolved(&theirs, "dynamicforward"), Some("11080"));
        assert!(
            resolved(&theirs, "localcommand")
                .unwrap()
                .contains("local-command-ran"),
            "{}",
            theirs
        );
        assert!(!dir.join("local-command-ran").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn live_boot_contract_transport_wins_over_process_env() {
        let mut target = SshTarget {
            port: 22,
            user: "dev".to_owned(),
            key: "key".to_owned(),
            known_hosts: "kh".to_owned(),
            host_key_alias: "alias".to_owned(),
            vsock_cid: 12345,
            vsock_control_ready: true,
            boot_network_mode: Some(crate::runtime::RuntimeNetworkMode::None),
            boot_control_transport: Some(crate::control::ControlTransport::Vsock),
        };
        assert_eq!(
            effective_control_transport(None, &target).unwrap(),
            crate::control::ControlTransport::Vsock
        );
        assert_eq!(
            effective_control_transport(Some("ip"), &target).unwrap(),
            crate::control::ControlTransport::Vsock
        );
        target.boot_control_transport = None;
        assert_eq!(
            effective_control_transport(None, &target).unwrap(),
            crate::control::ControlTransport::Ip
        );
        assert!(effective_control_transport(Some("auto"), &target).is_err());
    }

    mod guest_script_tests {
        use super::*;

        /// The file without its test modules. The test modules sit in the
        /// middle of this file, so "everything before the first one" — which
        /// is what the pins used to read — left half the production code
        /// unchecked.
        fn production(src: &str) -> String {
            let mut prod = String::new();
            let mut rest = src;
            while let Some(i) = rest.find("\n#[cfg(test)]\nmod ") {
                prod.push_str(&rest[..i]);
                let module = &rest[i + 1..];
                let end = module.find("\n}\n").map_or(module.len(), |e| e + 3);
                rest = &module[end..];
            }
            prod.push_str(rest);
            prod
        }

        #[test]
        fn bounded_call_returns_the_stdout_of_a_script_that_finishes() {
            let out = feed_script(
                &mut {
                    let mut cmd = std::process::Command::new("sh");
                    cmd.args(["-s"]);
                    cmd
                },
                "printf 'creance-wire-probe v1 %s\\n' route",
                Duration::from_secs(10),
            )
            .unwrap();
            assert_eq!(out.stdout, "creance-wire-probe v1 route\n");
        }

        fn sh() -> std::process::Command {
            let mut cmd = std::process::Command::new("sh");
            cmd.args(["-s"]);
            cmd
        }

        #[test]
        fn the_exit_code_travels_with_the_output() {
            // F-150: a reader that sees only the output cannot tell a script
            // that worked from one that failed quietly.
            let answer =
                feed_script(&mut sh(), "echo partial; exit 3", Duration::from_secs(10)).unwrap();
            assert_eq!(answer.stdout, "partial\n");
            assert_eq!(answer.status.and_then(|s| s.code()), Some(3));
        }

        #[test]
        fn a_script_that_did_not_end_well_is_no_answer_to_whoever_needed_it_to_work() {
            use std::os::unix::process::ExitStatusExt;
            // `from_raw` takes a wait status: an exit code sits in its high byte.
            let answer = |code: i32, out: &str| GuestAnswer {
                status: Some(std::process::ExitStatus::from_raw(code << 8)),
                stdout: out.to_owned(),
            };
            assert_eq!(ended_well(answer(0, "done\n")).unwrap(), "done\n");
            let quiet = ended_well(answer(1, "")).unwrap_err();
            assert!(quiet.contains("exit status: 1"), "{quiet}");
            // What it printed does not redeem a failure...
            assert!(ended_well(answer(2, "all good, trust me\n")).is_err());
            // ...nor does a kill: the script stopped, it did not finish.
            let killed = std::process::Command::new("sh")
                .args(["-c", "echo half done; kill -9 $$"])
                .output()
                .unwrap();
            assert!(killed.status.code().is_none(), "{:?}", killed.status);
            assert!(
                ended_well(GuestAnswer {
                    status: Some(killed.status),
                    stdout: String::from_utf8_lossy(&killed.stdout).into_owned()
                })
                .is_err()
            );
            // ...and a script that did not end is no answer either.
            assert!(
                ended_well(GuestAnswer {
                    status: None,
                    stdout: String::new()
                })
                .is_err()
            );
        }

        #[test]
        fn bounded_call_gives_up_on_a_script_that_never_finishes() {
            let started = std::time::Instant::now();
            let err = feed_script(
                &mut {
                    let mut cmd = std::process::Command::new("sh");
                    cmd.args(["-s"]);
                    cmd
                },
                // exec: the kill below must reach the sleeping process itself,
                // not a shell that leaves an orphan behind.
                "echo started; exec sleep 60",
                Duration::from_millis(500),
            )
            .unwrap_err();
            assert!(err.contains("timed out"), "{err}");
            assert!(
                started.elapsed() < Duration::from_secs(5),
                "the deadline must end the wait"
            );
        }

        #[test]
        fn a_guest_call_waits_no_longer_than_the_caller_was_told() {
            // F-146, the whole family: `feed_script` takes a deadline and
            // nothing else, so no caller can wait for a guest that stopped
            // answering. The calls that name no budget share one that is
            // short enough to be an answer in itself.
            let src = include_str!("vm.rs");
            let prod = production(src);
            assert!(
                !prod.contains("#[cfg(test)]"),
                "a test module survived in the production text"
            );
            assert!(
                prod.contains("fn apply_ssh_options("),
                "half the file is missing"
            );
            let wait = &prod[prod.find("fn feed_script(").unwrap()..];
            let wait = &wait[..wait.find("-> Result<GuestAnswer, String>").unwrap()];
            assert!(wait.contains("budget: Duration,"), "{wait}");
            assert!(
                !wait.contains("Option<"),
                "a call without a deadline is back"
            );
            assert!(!wait.contains("wait_with_output()"), "{wait}");
            assert!(
                !prod.contains(".wait_with_output()"),
                "an untimed wait on the guest transport is back"
            );
            let call = &src[src.find("pub fn guest_script(").unwrap()..];
            let call = &call[..call.find("\n}").unwrap()];
            assert!(
                call.contains(
                    "guest_script_within(profile, instance, script, GUEST_SCRIPT_BUDGET)"
                ),
                "{call}"
            );
            assert!(
                GUEST_SCRIPT_BUDGET <= Duration::from_secs(60),
                "{GUEST_SCRIPT_BUDGET:?}"
            );
            // And it is ssh to the account's login shell, on every backend:
            // `limactl shell` wraps what it sends in a login bash of Lima's
            // own, and that reads the session user's startup files before the
            // script (N8, seen on a real machine).
            let transport = &prod[prod.find("fn guest_command(").unwrap()..];
            let transport = &transport[..transport.find("\n}\n").unwrap()];
            assert!(transport.contains("Command::new(\"ssh\")"), "{transport}");
            assert!(!transport.contains("limactl"), "{transport}");
            assert!(transport.contains(".args([\"sh\", \"-s\"])"), "{transport}");
            assert!(!transport.contains("bash"), "{transport}");
            // The deadline starts when the call does, and covers the listing
            // that finds the guest's port: it used to be `Command::output`,
            // with no end, in front of a bounded ssh.
            for call in [
                "pub fn guest_script_within(",
                "pub fn guest_script_ok_within(",
            ] {
                let body = &src[src.find(call).unwrap()..];
                let body = &body[..body.find("\n}\n").unwrap()];
                assert!(
                    body.contains("guest_command(profile, instance, until)"),
                    "{body}"
                );
                assert!(body.contains("left(until)"), "{body}");
            }
            #[cfg(target_os = "macos")]
            {
                let listing = &prod[prod.find("fn lima_instances(").unwrap()..];
                let listing = &listing[..listing.find("\n}\n").unwrap()];
                assert!(
                    listing.contains("until.map_or(LIST_BUDGET, left).min(LIST_BUDGET)"),
                    "{listing}"
                );
                assert!(
                    listing.contains("bounded_output(&mut cmd, budget, \"limactl list\")"),
                    "{listing}"
                );
                assert_eq!(
                    prod.matches("args([\"list\", \"--json\"])").count(),
                    1,
                    "a listing outside the bounded one is back"
                );
            }
        }

        #[test]
        fn observed_vm_status_rejects_unsuccessful_lima_listing_with_partial_stdout() {
            let mut failed = std::process::Command::new("sh");
            failed.args([
                "-c",
                r#"echo '{"name":"env-1","status":"Stopped"}'; exit 1"#,
            ]);
            assert!(bounded_output(&mut failed, Duration::from_secs(2), "limactl list").is_err());
        }

        #[test]
        fn a_listing_that_does_not_end_is_given_up_at_its_deadline() {
            let mut quick = std::process::Command::new("sh");
            quick.args(["-c", "echo listed"]);
            let out = bounded_output(&mut quick, Duration::from_secs(10), "limactl list").unwrap();
            assert!(out.status.success());
            assert_eq!(String::from_utf8_lossy(&out.stdout), "listed\n");

            // Each call runs on a thread of its own and the test waits a
            // bounded time for its answer: a listing that is never given up
            // must fail this test, not hang it.
            let list = |budget: Duration| {
                let (tx, rx) = std::sync::mpsc::channel();
                std::thread::spawn(move || {
                    let mut stuck = std::process::Command::new("sh");
                    stuck.args(["-c", "exec sleep 60"]);
                    let _ = tx.send(bounded_output(&mut stuck, budget, "limactl list"));
                });
                let started = std::time::Instant::now();
                let answer = rx
                    .recv_timeout(Duration::from_secs(10))
                    .expect("the listing was not given up");
                (answer.unwrap_err(), started.elapsed())
            };
            let (err, took) = list(Duration::from_millis(300));
            assert!(err.contains("limactl list timed out"), "{err}");
            assert!(took < Duration::from_secs(5), "given up late: {took:?}");
            // A deadline that has already passed is no wait at all.
            let (err, took) = list(Duration::ZERO);
            assert!(err.contains("timed out"), "{err}");
            assert!(took < Duration::from_secs(5), "given up late: {took:?}");
        }
    }
}
