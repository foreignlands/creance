//! Native QEMU + cloud-init environment lifecycle for Linux hosts.
//!
//! No Lima, no vmnet, no root: one `qemu-system-x86_64` per instance on
//! KVM, slirp user networking whose ONLY opening is the hostfwd'd ssh port
//! (after provisioning the `restrict=on` marker arms the second,
//! topology-level enforcement: the guest cannot reach the host or the
//! outside by itself — the first boot still needs open NAT to install),
//! a NoCloud seed on virtio-blk, and the single 9p workspace
//! share. All instance facts live in `instance.json`; the host-side ssh
//! keypair is ours, generated per instance at setup.

pub mod hwid;
pub mod image;
pub mod provision;
pub mod runner;
pub mod seed;

use crate::paths;
use crate::pidfile;
use crate::vm::{self, SetupOptions, SshTarget};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// The QEMU backend runs x86_64 Linux guests on x86_64 hosts only (KVM is
/// a hard requirement; TCG's 8–12× slowdown is no sandbox an agent can
/// work in). The product targets Ubuntu 24.04 x86_64 on the Linux side.
pub const ARCH: &str = if cfg!(target_arch = "x86_64") {
    "amd64"
} else {
    "unsupported"
};

/// Every persistent fact about one instance. Written once by setup (with a
/// fresh `instance_id` — cloud-init's first-boot trigger on rebuilds) and
/// read by every later operation.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Instance {
    pub version: u32,
    pub name: String,
    /// cloud-init instance-id; rotates per setup.
    pub instance_id: String,
    /// The NIC's MAC. cloud-init renders the guest's netplan with a
    /// macaddress match at first boot, so this must equal whatever the
    /// first boot saw — changing it for an already-provisioned disk
    /// strands the guest (verified live). Legacy records (pre-scrub)
    /// deserialize to QEMU's default and keep it.
    #[serde(default = "hw_mac_legacy")]
    pub hw_mac: String,

    /// Host-side port forwarded to the guest's sshd.
    pub ssh_local_port: u16,
    pub memory_gib: u32,
    pub cpus: u32,
    pub disk_gib: u32,
    /// Image arch spelling (amd64/arm64), matching Ubuntu cloud images.
    pub arch: String,
    /// The single 9p workspace mount (host path == guest path).
    pub workspace: String,
    pub created: String,
}

impl Instance {
    fn new(name: &str, options: &SetupOptions, port: u16) -> Self {
        let instance_id = format!("creance-{}-{}", name, crate::token()[..12].to_owned());
        Instance {
            version: 1,
            name: name.to_owned(),
            hw_mac: hwid::signature(&instance_id).mac,
            instance_id,
            ssh_local_port: port,
            memory_gib: options.memory_gib,
            cpus: options.cpus,
            disk_gib: options.disk_gib,
            arch: ARCH.to_owned(),
            workspace: options.workspace.clone(),
            created: crate::iso8601_now(),
        }
    }
}

/// Scrub/dataplane facts of one instance, kept in `hw.json` beside
/// `instance.json` so `Instance` stays frozen — adding a field to an
/// all-pub struct is a semver break on exhaustive literals (verified
/// by the CI semver gate).
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct HwRecord {
    pub version: u32,
    /// `sata` (AHCI + ide-hd with OEM ATA strings) or `virtio` —
    /// missing hw.json = provisioned before the scrub, stays virtio.
    pub disks: String,
    /// vsock guest CID for the own-wire dataplane (vhost-vsock-pci).
    /// 0 = legacy record: no vsock device, keeps the ssh -R wire.
    pub cid: u32,
}

impl HwRecord {
    /// CID space: 0,1,2 are reserved (any/host/hypervisor); the seed
    /// keeps the allocation away from low hand-picked values.
    fn for_instance(instance_id: &str) -> Self {
        Self {
            version: 1,
            disks: "sata".to_owned(),
            cid: 3 + (hwid::seed(instance_id) % 60_000) as u32,
        }
    }

    /// Pre-scrub defaults — the record a pre-0.7.19 instance would
    /// have written.
    fn legacy() -> Self {
        Self {
            version: 1,
            disks: "virtio".to_owned(),
            cid: 0,
        }
    }
}

fn hw_file(profile: &str, instance: &str) -> String {
    paths::join(&instance_dir(profile, instance), "hw.json")
}

/// The instance's hw record by its directory — `dir` already IS the
/// instance dir in the runner path, so no profile lookup is needed.
pub fn load_hw_dir(dir: &str) -> HwRecord {
    std::fs::read_to_string(paths::join(dir, "hw.json"))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .filter(|h: &HwRecord| h.version == 1)
        .unwrap_or_else(HwRecord::legacy)
}

/// The instance's hw record: `hw.json`, defaulting to the pre-scrub
/// legacy shape (virtio disks, ssh -R wire) when absent or corrupt.
pub fn load_hw(profile: &str, instance: &str) -> Result<HwRecord, String> {
    // Instance must exist — a missing record is a real error (the
    // caller would otherwise start wiring a phantom instance).
    load_instance(profile, instance)?;
    Ok(load_hw_dir(&instance_dir(profile, instance)))
}

fn save_hw(profile: &str, instance: &str, hw: &HwRecord) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(hw).map_err(|e| e.to_string())?;
    crate::write_private_atomic(&hw_file(profile, instance), &bytes)
        .map_err(|e| format!("cannot write hw record: {e}"))
}

/// QEMU's default first-NIC MAC — what every pre-scrub instance was
/// provisioned with (netplan's macaddress match pins it). Keep it for
/// records that predate hw_mac.
fn hw_mac_legacy() -> String {
    "52:54:00:12:34:56".to_owned()
}

/// The directory of one instance under the profile's qemu root.
pub fn instance_dir(profile: &str, instance: &str) -> String {
    paths::join(&vm::instances_root(profile), instance)
}

fn instance_file(profile: &str, instance: &str) -> String {
    vm::instance_marker(profile, instance)
}

pub fn load_instance(profile: &str, instance: &str) -> Result<Instance, String> {
    let text = std::fs::read_to_string(instance_file(profile, instance)).map_err(|_| {
        format!("instance {instance} 不存在（未 setup 或已被删除）；请先 creance setup")
    })?;
    let inst: Instance =
        serde_json::from_str(&text).map_err(|e| format!("instance 记录损坏：{e}"))?;
    if inst.version != 1 {
        return Err(format!("instance 记录版本 {} 不受此构建支持", inst.version));
    }
    Ok(inst)
}

/// Creates the instance: base image (downloaded + verified once per
/// profile), ssh keypair, NoCloud seed, qcow2 overlay, and the
/// `instance.json` record. Nothing boots here.
pub fn setup_instance(
    profile: &str,
    instance: &str,
    options: &SetupOptions,
) -> Result<i32, String> {
    runner::require_tools()?;
    if ARCH == "unsupported" {
        return Err("QEMU 后端当前仅支持 x86_64 Linux 主机".to_owned());
    }
    // Validate the arguments BEFORE the ~600 MB image download: the 9p
    // share is handed to qemu by path (a missing dir makes the fsdev
    // refuse to start), and the guest mount script quotes the path in
    // single quotes — a quote in the path would break provisioning.
    if options.workspace.is_empty() || !crate::paths::is_abs(&options.workspace) {
        return Err("workspace must be an absolute host directory".to_owned());
    }
    if options.workspace.contains('\'') {
        return Err(format!(
            "workspace 路径含单引号，guest 挂载脚本无法安全引用：{}",
            options.workspace
        ));
    }
    let dir = instance_dir(profile, instance);
    let state = vm::state_dir(profile);
    // Two-layer access control: every state parent is owner-only too —
    // the profile dir's 0700 already fences it, this is defense-in-depth.
    crate::private::ensure_private_dir(&state).map_err(|e| e.to_string())?;
    crate::private::ensure_private_dir(&vm::instances_root(profile)).map_err(|e| e.to_string())?;
    vm::write_setup_progress(profile, "downloading-image");
    image::ensure_base_image(&state)?;
    vm::write_setup_progress(profile, "creating-disk");
    std::fs::create_dir_all(&options.workspace).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    crate::private::ensure_private_dir(&dir).map_err(|e| e.to_string())?;
    let key = runner::ensure_keypair(&dir)?;

    let port = runner::free_localhost_port()?;
    let inst = Instance::new(instance, options, port);
    let user_data = provision::user_data(options, &key)?;
    let meta_data = provision::meta_data(&inst.instance_id, &options.guest.hostname);
    seed::build(std::path::Path::new(&dir), &user_data, &meta_data)?;

    let base = image::base_image_path(&state, ARCH);
    let disk = image::overlay_path(&dir);
    image::create_overlay(&base, &disk, options.disk_gib)?;

    let bytes = serde_json::to_vec_pretty(&inst).map_err(|e| e.to_string())?;
    crate::write_private_atomic(&instance_file(profile, instance), &bytes)
        .map_err(|e| format!("cannot write instance record: {e}"))?;
    save_hw(
        profile,
        instance,
        &HwRecord::for_instance(&inst.instance_id),
    )?;
    Ok(0)
}

/// An exclusive flock serializing `up` per instance (see below).
struct UpLock {
    fd: std::os::unix::io::RawFd,
}

#[allow(unsafe_code)] // libc::flock/close on our own instance lock file
impl Drop for UpLock {
    fn drop(&mut self) {
        unsafe {
            libc::flock(self.fd, libc::LOCK_UN);
            libc::close(self.fd);
        }
    }
}

#[allow(unsafe_code)] // libc::flock/close on our own instance lock file
fn instance_up_lock(dir: &str) -> Result<UpLock, String> {
    let file = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(paths::join(dir, ".up.lock"))
        .map_err(|e| format!("cannot open instance up-lock: {e}"))?;
    let fd = std::os::unix::io::IntoRawFd::into_raw_fd(file);
    unsafe {
        if libc::flock(fd, libc::LOCK_EX) != 0 {
            let err = std::io::Error::last_os_error();
            libc::close(fd);
            return Err(format!("cannot take instance up-lock: {err}"));
        }
    }
    Ok(UpLock { fd })
}

/// Boots the instance and waits until ssh answers. Idempotent: an already
/// running instance is waited on, never re-spawned — a second `up` used to
/// spawn a second qemu, which died on the qcow2 lock, overwrote qemu.pid
/// on its way out and left the real qemu an orphan no `stop` could find.
/// The flock makes the liveness check atomic with the spawn decision and
/// serializes racing `up`s; a failure only stops the qemu THIS call booted.
pub fn up(profile: &str, instance: &str, intent: &crate::runtime::BootRuntimeIntent) -> i32 {
    let mut inst = match load_instance(profile, instance) {
        Ok(i) => i,
        Err(e) => {
            eprintln!("{e}");
            return 1;
        }
    };
    let dir = instance_dir(profile, instance);
    let pid_file = paths::join(&dir, "qemu.pid");
    let _lock = match instance_up_lock(&dir) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("{e}");
            return 1;
        }
    };
    let we_started = !pidfile::alive(&pid_file);
    if we_started {
        // The recorded ssh port was picked at setup; days later another
        // process may hold it — probing the bind here is cheaper than a
        // qemu that dies on the hostfwd and takes the pid file with it.
        if std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, inst.ssh_local_port))
            .is_err()
        {
            match runner::free_localhost_port() {
                Ok(port) => {
                    eprintln!("ssh 端口 {} 已被占用，改用 {port}", inst.ssh_local_port);
                    inst.ssh_local_port = port;
                    if let Ok(bytes) = serde_json::to_vec_pretty(&inst) {
                        let _ =
                            crate::write_private_atomic(&instance_file(profile, instance), &bytes);
                    }
                }
                Err(e) => {
                    eprintln!(
                        "ssh 端口 {} 已被占用且无法重新分配：{e}",
                        inst.ssh_local_port
                    );
                    return 1;
                }
            }
        }
        if let Err(e) = runner::start(&inst, &dir, &vm::state_dir(profile), intent) {
            eprintln!("{e}");
            return 1;
        }
    }
    let target = match ssh_target(profile, instance) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("{e}");
            if we_started {
                let _ = runner::stop(&dir);
            }
            return 1;
        }
    };
    // First boots download nothing (image is pre-seeded) but cloud-init
    // still takes minutes; later boots answer in seconds.
    match runner::wait_ssh(&target, &pid_file, std::time::Duration::from_secs(600)) {
        Ok(()) => {}
        Err(e) => {
            eprintln!("{e}");
            // Never leave a half-booted qemu behind a failed up — the
            // next up would lose the hostfwd bind race to this corpse.
            // (Only ours: a VM someone else booted is theirs to keep.)
            if we_started {
                let _ = runner::stop(&dir);
            }
            return 1;
        }
    }
    // sshd answers long before first-boot provisioning lands: the runcmd
    // leg (bounded toolchain download, then the egress lockdown) can take
    // minutes while the guest's egress is still open. Lima's `start`
    // waits for cloud-init before returning; parity demands the QEMU
    // backend do the same — otherwise the caller's egress probe fires
    // inside the provisioning window and kills a healthy first boot.
    // The behavioral egress check afterwards still judges the outcome.
    match wait_cloud_init(
        profile,
        instance,
        &pid_file,
        // The first boot downloads the toolchain (node tarball, mihomo
        // core, agent installer) over the host's link — on a slow link
        // that outlasts a tight budget and an otherwise-healthy first
        // boot gets stopped mid-provision. 20 minutes keeps the probe
        // out of the window without killing real downloads.
        std::time::Duration::from_secs(1200),
    ) {
        Ok(()) => {}
        Err(e) => {
            eprintln!("{e}");
            if we_started {
                let _ = runner::stop(&dir);
            }
            return 1;
        }
    }
    // F-075: cloud-init "done" does not prove the workspace mount landed —
    // an interrupted provision skips every runcmd leg that never ran, and
    // the semaphore means they never re-run. The fstab line persists, so
    // `mount -a` heals it; a still-absent mount fails honestly instead of
    // handing back a VM that silently drops work on its local disk.
    let ws = inst.workspace.replace('\\', "\\\\").replace('\'', "\\'");
    let check = format!(
        "export PATH=/usr/bin:/bin\n\
         if mountpoint -q '{ws}' 2>/dev/null || (mount -a 2>/dev/null && mountpoint -q '{ws}'); then echo mount-ok; else echo mount-missing; fi\n"
    );
    match vm::guest_script(profile, instance, &check) {
        Ok(out) if out.contains("mount-ok") => 0,
        Ok(out) => {
            eprintln!("guest 工作区未挂载（{out:?}）——请 creance stop 后 creance setup 重建环境");
            if we_started {
                let _ = runner::stop(&dir);
            }
            1
        }
        Err(e) => {
            eprintln!("无法校验 guest 工作区挂载：{e}");
            if we_started {
                let _ = runner::stop(&dir);
            }
            1
        }
    }
}

/// Writes the `provisioned` marker AFTER the caller's behavioral egress
/// guard has passed — `runner::build_args` arms slirp `restrict=on` from
/// the next boot. F-081: the marker must follow the gate, never precede
/// it, or a failed gate would still arm the second line unverified.
/// F-099: the sealed `_proof` makes "without a passing verdict" a
/// compile error, not a convention. Returns true only when this call
/// wrote it.
pub(crate) fn mark_provisioned(
    profile: &str,
    instance: &str,
    _proof: &crate::gateprobe::EgressVerified,
) -> bool {
    write_marker(&instance_dir(profile, instance))
}

/// Generation 2 added the boot-time sshwire/vsock control plane.
pub const PROVISION_GENERATION_VSOCK: u32 = 2;
/// Generation 3 adds the needrestart override that keeps unattended upgrades
/// from killing that control plane.
pub const CURRENT_PROVISION_GENERATION: u32 = 3;

/// Separated from instance_dir so the write semantics themselves are
/// testable (F-087): absent → write + true; present → false.
fn write_marker(dir: &str) -> bool {
    let marker = paths::join(dir, "provisioned");
    if Path::new(&marker).is_file() {
        return false;
    }
    if !std::fs::write(&marker, b"ok\n").is_ok() {
        return false;
    }
    // Generation stamp: the guest-internal unit/resolver set is
    // provision-time baked, so a disk built before generation 2 can never
    // grow the boot-time sshwire control forwarder or the no-NIC resolver
    // bootstrap. The stamp lets `up` name that drift instead of leaving a
    // dead-control-plane mystery.
    let _ = std::fs::write(
        paths::join(dir, "provision-gen"),
        format!("{CURRENT_PROVISION_GENERATION}\n"),
    );
    true
}

/// Polls `cloud-init status` in the guest until it reports a terminal
/// state. Terminal does NOT mean healthy — the caller's egress probe
/// remains the authority; this only keeps that probe out of the
/// provisioning window.
///
/// Terminal = `done`/`degraded` (success or partial failure — the probe
/// judges the outcome) and `error`/`disabled` (provision failed — the
/// probe still judges, but we stop waiting). Everything else keeps
/// polling: sshd answers while cloud-init is still early, when the
/// status file does not exist yet and the command exits non-zero —
/// reading that as "no cloud-init" once let the egress probe fire one
/// second into modules-final and brick a healthy first boot.
fn wait_cloud_init(
    profile: &str,
    instance: &str,
    pid_file: &str,
    budget: std::time::Duration,
) -> Result<(), String> {
    let deadline = std::time::Instant::now() + budget;
    loop {
        if !pidfile::alive(pid_file) {
            return Err(
                "qemu 进程已退出（hostfwd 端口被占用或启动即败）；请查看实例目录 serial.log"
                    .to_owned(),
            );
        }
        if let Ok(out) = vm::guest_script(
            profile,
            instance,
            "cloud-init status 2>/dev/null || echo 'status: pending'",
        ) {
            if out.contains("status: error") || out.contains("status: disabled") {
                return Err(format!(
                    "cloud-init 供给失败（{}）；请查看实例目录 serial.log",
                    out.lines().next().unwrap_or("status: error").trim()
                ));
            }
            if out.contains("status: done") || out.contains("status: degraded") {
                return Ok(());
            }
        }
        if std::time::Instant::now() >= deadline {
            return Err(
                "cloud-init 未在预算内完成供给（首次启动需下载工具链）；请查看实例目录 serial.log"
                    .to_owned(),
            );
        }
        std::thread::sleep(std::time::Duration::from_secs(5));
    }
}

/// Attaches an ssh session (or one command) to the guest.
pub fn shell(profile: &str, instance: &str, command: &[&str]) -> i32 {
    let target = match ssh_target(profile, instance) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("{e}");
            return 1;
        }
    };
    let mut cmd = std::process::Command::new("ssh");
    if let Err(e) = vm::apply_ssh_options(&mut cmd, &target) {
        eprintln!("{e}");
        return 1;
    }
    cmd.arg("-o")
        .arg("StrictHostKeyChecking=yes")
        .arg("127.0.0.1")
        .args(command);
    match cmd.status() {
        Ok(status) => status.code().unwrap_or(1),
        Err(e) => {
            eprintln!("cannot run ssh: {e}");
            1
        }
    }
}

/// Graceful stop: QMP system_powerdown (guest acpid), then SIGTERM, then a
/// token-proven SIGKILL — mirroring pidfile discipline.
pub fn stop_vm(profile: &str, instance: &str) -> i32 {
    let dir = instance_dir(profile, instance);
    match runner::stop(&dir) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}

/// Deletes the instance outright — VM disk included, host workspace not.
pub fn delete(profile: &str, instance: &str) -> i32 {
    let dir = instance_dir(profile, instance);
    let _ = runner::stop(&dir);
    match std::fs::remove_dir_all(&dir) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("cannot remove instance directory: {e}");
            1
        }
    }
}

/// Lists this profile's instances with their liveness.
pub fn list(profile: &str) -> i32 {
    let root = vm::instances_root(profile);
    let mut rows: Vec<(String, bool, u16)> = Vec::new();
    if let Ok(entries) = std::fs::read_dir(&root) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if let Ok(inst) = load_instance(profile, &name) {
                let alive = qemu_alive(&root, &name);
                rows.push((name, alive, inst.ssh_local_port));
            }
        }
    }
    rows.sort();
    println!("STATE  SSH-PORT   NAME");
    for (name, alive, port) in rows {
        println!(
            "{:<6} {:<10} {}",
            if alive { "Running" } else { "Stopped" },
            port,
            name
        );
    }
    0
}

/// The ssh coordinates, reconstructed from the instance record.
fn provision_generation(dir: &str) -> u32 {
    std::fs::read_to_string(paths::join(dir, "provision-gen"))
        .ok()
        .and_then(|s| s.trim().parse::<u32>().ok())
        .unwrap_or(0)
}

/// Provision facts diagnostics may read without knowing marker filenames or
/// generation storage layout. The first bool is the proof marker's presence;
/// the integer is the provisioning generation (0 = legacy/unknown).
fn provision_state(dir: &str) -> (bool, u32) {
    (
        Path::new(&paths::join(dir, "provisioned")).exists(),
        provision_generation(dir),
    )
}

/// Runtime topology facts for diagnostics. Keeping the path/marker/hw record
/// assembly inside qemu preserves the backend boundary: callers ask for facts,
/// not for the instance directory layout.
#[derive(Clone, Debug)]
pub struct RuntimeInstanceFacts {
    pub provisioned: bool,
    pub provision_generation: u32,
    pub vsock_cid: u32,
    pub live_boot_contract: Option<crate::runtime::BootContract>,
    pub recorded_boot_contract: Option<crate::runtime::BootContract>,
}

pub fn runtime_instance_facts(
    profile: &str,
    instance: &str,
) -> Result<RuntimeInstanceFacts, String> {
    load_instance(profile, instance)?;
    let dir = instance_dir(profile, instance);
    let (provisioned, generation) = provision_state(&dir);
    Ok(RuntimeInstanceFacts {
        provisioned,
        provision_generation: generation,
        vsock_cid: load_hw_dir(&dir).cid,
        live_boot_contract: crate::runtime::live_boot_contract(&dir),
        recorded_boot_contract: crate::runtime::load_boot_contract(&dir),
    })
}

pub fn ssh_target(profile: &str, instance: &str) -> Result<SshTarget, String> {
    let inst = load_instance(profile, instance)?;
    if !qemu_alive(&vm::instances_root(profile), instance) {
        return Err(format!("instance {instance} is not running"));
    }
    let dir = instance_dir(profile, instance);
    let guest = crate::guestprofile::Profile::load_or_create(profile)?;
    let boot = crate::runtime::live_boot_contract(&dir);
    Ok(SshTarget {
        port: inst.ssh_local_port,
        user: guest.username,
        key: paths::join(&dir, "id_ed25519"),
        known_hosts: paths::join(&dir, "known_hosts"),
        host_key_alias: format!("creance-{instance}"),
        vsock_cid: load_hw_dir(&dir).cid,
        vsock_control_ready: provision_generation(&dir) >= 2,
        boot_network_mode: boot.as_ref().and_then(|c| match c.network_mode.as_str() {
            "nat" => Some(crate::runtime::RuntimeNetworkMode::Nat),
            "none" => Some(crate::runtime::RuntimeNetworkMode::None),
            _ => None,
        }),
        boot_control_transport: boot
            .as_ref()
            .and_then(|c| match c.control_transport.as_str() {
                "ip" => Some(crate::control::ControlTransport::Ip),
                "vsock" => Some(crate::control::ControlTransport::Vsock),
                _ => None,
            }),
    })
}

/// Whether the instance's qemu is alive (start-token bound).
pub fn instance_running(profile: &str, instance: &str) -> bool {
    qemu_alive(&vm::instances_root(profile), instance)
}

fn qemu_alive(root: &str, instance: &str) -> bool {
    let pid_file = paths::join(root, &format!("{instance}/qemu.pid"));
    pidfile::alive(&pid_file)
}

/// The declared mounts — the one 9p workspace, straight from the record.
pub fn declared_mounts(profile: &str, instance: &str) -> Result<Vec<String>, String> {
    let inst = load_instance(profile, instance)?;
    Ok(vec![inst.workspace])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options() -> SetupOptions {
        SetupOptions {
            workspace: "/home/me/ws".to_owned(),
            guest: crate::guestprofile::Profile {
                version: 1,
                hostname: "cage-abc12345".to_owned(),
                username: "devabc12345".to_owned(),
                session_token: "ab".repeat(24),
            },
            ..Default::default()
        }
    }

    #[test]
    fn instance_record_round_trips() {
        let inst = Instance::new("ws-0123abcd", &options(), 40022);
        assert_eq!(inst.version, 1);
        assert_eq!(inst.arch, "amd64");
        assert!(inst.instance_id.starts_with("creance-ws-0123abcd-"));
        let text = serde_json::to_string(&inst).unwrap();
        let back: Instance = serde_json::from_str(&text).unwrap();
        assert_eq!(back.name, inst.name);
        assert_eq!(back.ssh_local_port, 40022);
        assert_eq!(back.workspace, "/home/me/ws");
        // Every setup mints a fresh cloud-init instance-id.
        let other = Instance::new("ws-0123abcd", &options(), 40022);
        assert_ne!(inst.instance_id, other.instance_id);
    }

    #[test]
    fn runtime_instance_facts_hide_marker_layout() {
        let profile = std::env::temp_dir()
            .join(format!(
                "creance-qemu-facts-{}",
                crate::token()[..8].to_owned()
            ))
            .to_string_lossy()
            .into_owned();
        let instance = "ws-facts";
        let dir = instance_dir(&profile, instance);
        std::fs::create_dir_all(&dir).unwrap();
        let inst = Instance::new(instance, &options(), 40022);
        std::fs::write(
            instance_file(&profile, instance),
            serde_json::to_vec_pretty(&inst).unwrap(),
        )
        .unwrap();
        std::fs::write(
            paths::join(&dir, "provisioned"),
            b"ok
",
        )
        .unwrap();
        std::fs::write(
            paths::join(&dir, "provision-gen"),
            b"2
",
        )
        .unwrap();
        let facts = runtime_instance_facts(&profile, instance).unwrap();
        assert!(facts.provisioned);
        assert_eq!(facts.provision_generation, 2);
        assert_eq!(facts.vsock_cid, 0, "missing hw record is legacy zero");
        assert!(facts.live_boot_contract.is_none());
        assert!(facts.recorded_boot_contract.is_none());
        std::fs::remove_dir_all(&profile).unwrap();
    }

    #[test]
    fn marker_is_instance_json_under_the_qemu_root() {
        let profile = std::env::temp_dir()
            .join(format!("creance-qemu-{}", crate::token()[..8].to_owned()))
            .to_string_lossy()
            .into_owned();
        let marker = vm::instance_marker(&profile, "ws-0123abcd");
        assert!(
            marker.ends_with("state/qemu/ws-0123abcd/instance.json"),
            "{marker}"
        );
    }

    #[test]
    fn write_marker_writes_once_then_refuses() {
        // F-087/F-091/F-093: absent → writes "ok\n" + true; present →
        // false, file untouched. Three dir shapes — two names AND a
        // dir outside the temp dir — so a dir-name gate or a
        // temp-dir prefix gate that silently declines to write would
        // be caught (the assert reads the file back, so a "true but
        // unwritten" gate fails too).
        let outside = std::env::current_dir()
            .unwrap()
            .join(format!("target-mk-{}", crate::token()[..8].to_owned()))
            .to_string_lossy()
            .into_owned();
        // F-095/NC-MP4: a fourth dir shaped like the PRODUCT's own
        // instance_dir (`…/state/qemu/<inst>`) — a path-prefix gate
        // such as `dir.contains("/state/qemu/")` that declines to
        // write is caught by the read-back assert.
        let product_shaped = instance_dir(
            &std::env::temp_dir()
                .join(format!("creance-prof-{}", crate::token()[..8].to_owned()))
                .to_string_lossy(),
            "plain-inst",
        );
        for dir in [
            std::env::temp_dir()
                .join(format!("creance-mk-{}", crate::token()[..8].to_owned()))
                .to_string_lossy()
                .into_owned(),
            std::env::temp_dir()
                .join(format!("plain-dir-{}", crate::token()[..8].to_owned()))
                .to_string_lossy()
                .into_owned(),
            outside,
            product_shaped,
            // F-097/NC-MPhome: a dir under the product's own
            // `~/.creance/` home shape — a `contains("/.creance/")`
            // gate that declines to write is caught by read-back.
            std::env::temp_dir()
                .join(format!("x-{}", crate::token()[..8].to_owned()))
                .join(".creance")
                .join("prof")
                .to_string_lossy()
                .into_owned(),
            // F-099/NC-MPhome2: a dir carrying BOTH `/.creance/` AND
            // `/state/qemu/` — a two-condition gate would survive the
            // one-condition shapes above.
            std::env::temp_dir()
                .join(format!("y-{}", crate::token()[..8].to_owned()))
                .join(".creance")
                .join("state")
                .join("qemu")
                .join("inst")
                .to_string_lossy()
                .into_owned(),
        ] {
            std::fs::create_dir_all(&dir).unwrap();
            assert!(write_marker(&dir), "{dir}");
            let marker = paths::join(&dir, "provisioned");
            assert_eq!(std::fs::read(&marker).unwrap(), b"ok\n");
            assert_eq!(
                std::fs::read(paths::join(&dir, "provision-gen")).unwrap(),
                b"3\n"
            );
            std::fs::write(&marker, b"keep\n").unwrap();
            assert!(!write_marker(&dir), "{dir}");
            assert_eq!(std::fs::read(&marker).unwrap(), b"keep\n");
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn mark_provisioned_is_called_only_from_the_cli_crate() {
        // F-087/F-091/F-093: the marker may only be written via the
        // vm.rs dispatch the cli up-gate calls. Counts are taken on the
        // PRE-TEST region only (the test code itself names both
        // symbols), the needle is the bare name so any arg shape or
        // alias counts, and `write_marker(` is pinned too — a direct
        // call would skip the whole call-site guard.
        // F-095: the needles are the BARE names — `(write_marker)(dir)`
        // and `use … as` aliases carry no `write_marker(`/`mark_provisioned(`
        // spelling but still add one bare-name occurrence. The pre-test
        // region is cut at the LAST line-start `#[cfg(test)]` so an
        // injected `// #[cfg(test)]` comment or an early test-attribute
        // cannot truncate the scan before a smuggled call.
        // F-097: walk EVERY .rs under the crate's src/ RECURSIVELY —
        // a new submodule file (qemu/arm.rs, a lima.rs relay) is in
        // scope (NC-WMsub/NC-MKxcrate). Per file at most one
        // `#[cfg(test)]` attribute; the prod region is the file minus
        // ONLY the trailing test module — code appended after its
        // column-0 `}` still counts (NC-WMtail/NC-VMtail). Global
        // totals: bare `mark_provisioned` — mod.rs def 1 + vm.rs
        // def+call 2 + gateprobe.rs call 1 + gateprobe.rs doc mentions
        // 2 = 6 (comments count too — a smuggled call or a new mention
        // both bump it). `mark_provisioned(` — def/call sites only = 4.
        // write_marker — mod.rs def+call = 2. Inner cfg-attrs and
        // path-attribute module indirection (source outside src/) are
        // banned outright; needles are concat-built where this comment
        // would self-match.
        let mut marks = 0usize;
        let mut calls = 0usize;
        let mut writes = 0usize;
        let root = std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/src"));
        let mut dirs = vec![root.clone()];
        while let Some(dir) = dirs.pop() {
            for entry in std::fs::read_dir(&dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    dirs.push(path);
                    continue;
                }
                if path.extension().and_then(|e| e.to_str()) != Some("rs") {
                    continue;
                }
                let text = std::fs::read_to_string(&path).unwrap();
                assert!(!text.contains(concat!("#", "![cfg")), "{path:?}");
                assert!(!text.contains(concat!("#", "[path")), "{path:?}");
                assert!(
                    text.matches("\n#[cfg(test)]").count() <= 1,
                    "{path:?}: at most one #[cfg(test)] attribute per file"
                );
                let prod = match text.rfind("\n#[cfg(test)]") {
                    Some(pos) => {
                        let end = pos
                            + text[pos..]
                                .find("\n}")
                                .map(|e| e + 2)
                                .unwrap_or(text.len() - pos);
                        format!("{}{}", &text[..pos], &text[end.min(text.len())..])
                    }
                    None => text.clone(),
                };
                assert!(!prod.contains("tests::"), "{path:?}");
                marks += prod.matches(concat!("mark", "_provisioned")).count();
                calls += prod.matches("mark_provisioned(").count();
                writes += prod.matches("write_marker").count();
                // F-118: the token mint bans and the verdict's
                // name-space pin hold over EVERY prod file, not a
                // hand-kept table — a new file is scanned the day it
                // lands. `_sealed` is allowed only in gateprobe.rs
                // (its decl + the one Ok-arm mint are pinned there).
                let rel = path
                    .strip_prefix(&root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                let is_gateprobe = rel == "gateprobe.rs";
                for needle in [
                    "transmute",
                    "MaybeUninit",
                    "assume_init",
                    "ptr::read",
                    "NonNull",
                    "dangling()",
                ] {
                    assert!(!prod.contains(needle), "{rel}: mint primitive {needle}");
                }
                if !is_gateprobe {
                    assert!(!prod.contains("_sealed"), "{rel}: direct field mint");
                }
                // `unsafe`/`zeroed` exist legitimately (libc statfs/
                // getuid — unsafe_code is `deny`, not `forbid`), so
                // their counts are pinned PER FILE: a new block or a
                // zeroed-mint added anywhere changes the count.
                let (u, z) = match rel.as_str() {
                    "host.rs" => (6, 2),
                    "pidfile.rs" => (5, 0),
                    // libc::getuid ×2 (owner binding) + the allow line.
                    "private.rs" => (3, 0),
                    "qemu/mod.rs" => (4, 0),
                    "qemu/runner.rs" => (3, 0),
                    "running.rs" => (2, 0),
                    "tunnel.rs" => (2, 0),
                    "vm.rs" => (2, 0),
                    // AF_VSOCK socket/OwnedFd/connect/poll/getsockopt/fcntl
                    // and write-half shutdown, plus the module-level allow line.
                    "vsockctl.rs" => (9, 0),
                    // The host-side pseudo-terminal: posix_openpt, the
                    // OwnedFd takeovers ×2, fcntl, grantpt, unlockpt,
                    // ptsname, CStr::from_ptr, open ×2, ioctl ×2, kill,
                    // tcgetattr, the two speed calls, tcsetattr, close, and
                    // the module-level allow line; one `zeroed` for the
                    // termios the settings are read into.
                    "pty.rs" => (19, 1),
                    _ => (0, 0),
                };
                assert_eq!(prod.matches("unsafe").count(), u, "{rel}: new unsafe block");
                assert_eq!(prod.matches("zeroed").count(), z, "{rel}: zeroed mint");
                // The verdict is named only in comments/docs, its def,
                // and the single `egress_verdict(&out)` call — a
                // `const V: fn(..) = egress_verdict` fn-pointer export
                // mints with zero unsafe and adds no `pub` to the fn
                // line (NC-VISfnptr).
                for l in prod.lines() {
                    if l.contains("egress_verdict") {
                        let t = l.trim();
                        assert!(
                            t.starts_with("//")
                                || (is_gateprobe
                                    && (t.contains("fn egress_verdict(")
                                        || t.contains("egress_verdict(&out)"))),
                            "{rel}: egress_verdict referenced as a value: {l}"
                        );
                    }
                }
            }
        }
        assert_eq!(
            (marks, calls, writes),
            (6, 4, 2),
            "mark_provisioned/write_marker totals across the whole creance-vm crate"
        );
        // F-097/F-099: a compile- or path-gate inside the marker write
        // path is invisible to every behavioural test — cfg-macro
        // calls, cfg-attributes, and ANY `.contains(` on the dir path
        // (NC-MPcfg/MPattr/MPhome/MPhome2) are banned in BOTH
        // write_marker and the vm.rs dispatch body. Needles are
        // concat-built so these comments can't self-match.
        let mod_src = include_str!("mod.rs");
        let def = mod_src.find("fn write_marker").unwrap();
        let body_end = def + mod_src[def..].find("\n}").unwrap();
        let body = &mod_src[def..body_end];
        assert!(
            !body.contains(concat!("cfg", "!")),
            "write_marker must not compile-gate"
        );
        assert!(
            !body.contains(concat!("#", "[cfg")),
            "write_marker must not attr-gate"
        );
        assert!(
            !body.contains(".contains("),
            "write_marker must not path-gate its write"
        );
        let vm_src = include_str!("../vm.rs");
        let def = vm_src.find("fn mark_provisioned").unwrap();
        let body_end = def + vm_src[def..].find("\n}").unwrap();
        let body = &vm_src[def..body_end];
        // The dispatch legitimately carries target-cfg BLOCKS; banned
        // are gates on the WRITE decision itself — cfg-macro calls,
        // a test-cfg attribute, and `.contains(` path checks. F-105:
        // the sealed-token signature itself is pinned literally — a
        // `&Result<…>` or `Option<&…>` downgrade would arm before the
        // verdict is judged. F-106: BOTH cfg arms pinned by name —
        // swapping "macos"→"linux" makes the Linux arm a silent noop.
        assert!(body.contains("_proof: &crate::gateprobe::EgressVerified"));
        assert!(
            body.contains("#[cfg(target_os = \"macos\")]")
                && body.contains("#[cfg(not(target_os = \"macos\"))]"),
            "dispatch arms must keep their target names"
        );
        assert!(
            !body.contains(concat!("cfg", "!")),
            "dispatch must not compile-gate"
        );
        assert!(
            !body.contains(concat!("#", "[cfg(test")),
            "dispatch must not test-gate"
        );
        assert!(
            !body.contains(".contains("),
            "dispatch must not path-gate the marker write"
        );
        // Position: vm.rs's call must be inside the dispatch fn body —
        // between `mark_provisioned`'s fn line and its closing
        // brace at column 0.
        let vm = include_str!("../vm.rs");
        let prod = &vm[..vm.rfind("\n#[cfg(test)]").unwrap_or(vm.len())];
        let def = prod.find("fn mark_provisioned").unwrap();
        let body_end = def + prod[def..].find("\n}").unwrap();
        let call = prod.rfind("mark_provisioned(").unwrap();
        assert!(
            def < call && call < body_end,
            "vm.rs 的 dispatch 调用必须在 mark_provisioned 本体内"
        );
    }

    #[test]
    fn provision_generation_defaults_to_legacy_zero() {
        let dir = std::env::temp_dir()
            .join(format!("cage-gen-{}", crate::token()[..12].to_owned()))
            .to_string_lossy()
            .into_owned();
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(provision_generation(&dir), 0);
        std::fs::write(paths::join(&dir, "provision-gen"), b"2\n").unwrap();
        assert_eq!(provision_generation(&dir), 2);
        std::fs::write(paths::join(&dir, "provision-gen"), b"bad\n").unwrap();
        assert_eq!(provision_generation(&dir), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
