//! The QEMU process itself: argument vector, spawn discipline, ssh wait,
//! and the QMP-driven stop ladder.

#![allow(unsafe_code)] // libc::kill on pids proven ours by start token — audited

use super::Instance;
use crate::paths;
use crate::pidfile;
use crate::vm::{self, SshTarget};
use std::io::{BufRead, BufReader, Write};
use std::net::{Ipv4Addr, TcpListener};
use std::os::unix::process::CommandExt as _;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

/// Poll cadence for boot waits; first boots take minutes (cloud-init).
const SSH_POLL: Duration = Duration::from_secs(3);
/// Grace window for an ACPI powerdown before escalation.
const POWERDOWN_BUDGET: Duration = Duration::from_secs(60);
const TERM_BUDGET: Duration = Duration::from_secs(10);

pub fn qemu_binary() -> &'static str {
    "qemu-system-x86_64"
}

/// The host tools the backend drives. Missing ones are setup-time fatals,
/// not runtime surprises.
pub fn require_tools() -> Result<(), String> {
    // pgrep too: the tunnel's orphan sweep (F-026) silently no-ops without
    // it, so its absence must be a setup-time fatal, not a live surprise.
    for tool in [
        qemu_binary(),
        "qemu-img",
        "ssh",
        "ssh-keygen",
        "curl",
        "pgrep",
    ] {
        let found = std::env::var_os("PATH")
            .map(|paths| std::env::split_paths(&paths).any(|dir| dir.join(tool).is_file()))
            .unwrap_or(false);
        if !found {
            return Err(format!(
                "缺少 {tool}（Ubuntu: sudo apt install qemu-system-x86 qemu-utils openssh-client procps curl）"
            ));
        }
    }
    Ok(())
}

/// KVM or no VM: TCG's 8–12× slowdown would make the sandbox unusable and
/// its silent enablement a support trap — refuse instead (quickemu's rule).
pub fn kvm_available() -> Result<(), String> {
    match std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open("/dev/kvm")
    {
        Ok(_) => Ok(()),
        Err(e) => Err(format!(
            "/dev/kvm 不可用（{e}）：请在 BIOS 打开虚拟化并确认当前用户在 kvm 组（`sudo usermod -aG kvm $USER` 后重新登录）"
        )),
    }
}

/// A free loopback port, reserved by binding and immediately released —
/// the same race Lima accepts.
pub fn free_localhost_port() -> Result<u16, String> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(|e| e.to_string())?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    drop(listener);
    Ok(port)
}

/// The per-instance ed25519 keypair (id_ed25519[.pub] in the instance
/// directory); generated once at setup, private half never leaves the host.
pub fn ensure_keypair(dir: &str) -> Result<String, String> {
    let key = paths::join(dir, "id_ed25519");
    let pub_key = format!("{key}.pub");
    if Path::new(&key).is_file() && Path::new(&pub_key).is_file() {
        return std::fs::read_to_string(&pub_key).map_err(|e| e.to_string());
    }
    let out = Command::new("ssh-keygen")
        .args(["-t", "ed25519", "-N", "", "-C", "creance", "-f"])
        .arg(&key)
        .output()
        .map_err(|e| format!("cannot run ssh-keygen: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "ssh-keygen failed: {}",
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    std::fs::read_to_string(&pub_key).map_err(|e| e.to_string())
}

pub const QEMU_RUNTIME_NETWORK_ENV: &str = crate::runtime::RUNTIME_NETWORK_ENV;

fn effective_boot_shape(
    requested_network: crate::runtime::RuntimeNetworkMode,
    requested_control: crate::control::ControlTransport,
    provisioned: bool,
) -> (
    crate::runtime::RuntimeNetworkMode,
    crate::control::ControlTransport,
) {
    if requested_network == crate::runtime::RuntimeNetworkMode::None && !provisioned {
        // The seal/reboot contract: the provisioning boot must use NAT+IP
        // regardless of the sealed runtime target, because sshwire itself is
        // installed by that provisioning boot. The final boot contract is
        // recorded again after the reboot, so this never misreports a sealed
        // VM as NAT.
        return (
            crate::runtime::RuntimeNetworkMode::Nat,
            crate::control::ControlTransport::Ip,
        );
    }
    (requested_network, requested_control)
}

/// The full QEMU argument vector for one already-resolved boot intent.
/// Unit tests lock the production shape here; `start` uses the same helper
/// so argv and the persisted boot contract cannot diverge.
fn build_args(
    inst: &Instance,
    dir: &str,
    state: &str,
    intent: &crate::runtime::BootRuntimeIntent,
) -> Result<Vec<String>, String> {
    build_args_inner(inst, dir, state, intent.network, intent.control)
}

fn build_args_inner(
    inst: &Instance,
    dir: &str,
    state: &str,
    network: crate::runtime::RuntimeNetworkMode,
    control: crate::control::ControlTransport,
) -> Result<Vec<String>, String> {
    if super::ARCH == "unsupported" {
        return Err("QEMU 后端当前仅支持 x86_64 Linux 主机".to_owned());
    }
    let workspace = super::checked_workspace(&inst.workspace)?;
    let machine = "q35,accel=kvm";
    // Anti-fingerprint (qemu/hwid.rs): the CPUID hypervisor bit and KVM
    // signature leaf are hidden, and DMI/NIC get a seeded OEM identity.
    // virtio-blk/rng/9p stay — functional pieces the guest cannot boot
    // without; their visibility is the documented edge of the layer.
    let cpu = super::hwid::cpu_model();
    let hw = super::hwid::signature(&inst.instance_id);
    let ata = super::hwid::ata(&inst.instance_id);
    // Scrub/dataplane record lives beside instance.json (hw.json);
    // absent = pre-scrub legacy record → virtio disks, no vsock.
    let hw_rec = super::load_hw_dir(dir);
    let base = super::image::base_image_path(state, &inst.arch);
    let disk = super::image::overlay_path(dir);
    let seed = paths::join(dir, "seed.img");
    let serial = paths::join(dir, "serial.log");
    let qmp = paths::join(dir, "qmp.sock");
    for required in [&base, &disk, &seed] {
        if !Path::new(required).is_file() {
            return Err(format!("缺少实例文件 {required}；请重新 creance setup"));
        }
    }
    let provisioned = Path::new(&paths::join(dir, "provisioned")).is_file();
    if network == crate::runtime::RuntimeNetworkMode::None
        && control != crate::control::ControlTransport::Vsock
    {
        return Err(
            "runtime_network=none 要求 control_transport=vsock；否则 seal 后 ssh 控制面会随 NIC 一起消失"
                .to_owned(),
        );
    }
    let (network, _control) = effective_boot_shape(network, control, provisioned);
    let no_nic = match network {
        crate::runtime::RuntimeNetworkMode::Nat => false,
        crate::runtime::RuntimeNetworkMode::None => {
            if super::provision_generation(dir) < super::PROVISION_GENERATION_VSOCK {
                return Err(
                    "runtime_network=none 要求 generation>=2 的 provisioning；请重建环境以安装 boot-time creance-sshwire"
                        .to_owned(),
                );
            }
            if hw_rec.cid == 0 {
                return Err(
                    "runtime_network=none 要求实例硬件记录携带 virtio-vsock CID；请重建环境"
                        .to_owned(),
                );
            }
            true
        }
    };
    if provisioned && !Path::new(&paths::join(dir, "provision-gen")).is_file() {
        eprintln!(
            "注意：此环境由 vsock 数据面之前的 provisioning 创建，guest 内缺少 wire/gatewire \
             单元，出口可能不通。若 escape-test 报 proxy-path ESCAPE，请先保留原盘，\
             停机后另行备份磁盘与工作区，再在独立环境中验证。"
        );
    }
    let mut args: Vec<String> = vec![
        "-machine".into(),
        machine.into(),
        "-cpu".into(),
        cpu.into(),
        "-smp".into(),
        inst.cpus.to_string(),
        "-m".into(),
        format!("{}G", inst.memory_gib),
        // The boot disk: the instance's overlay of the verified base image.
        "-drive".into(),
        format!("file={disk},if=none,id=boot,format=qcow2,discard=on"),
        "-fsdev".into(),
        format!("local,id=host0,path={workspace},security_model=mapped-xattr"),
        "-device".into(),
        "virtio-9p-pci,fsdev=host0,mount_tag=creance".into(),
        // Headless: serial console to a log, no monitor, QMP for control.
        "-display".into(),
        "none".into(),
        "-serial".into(),
        format!("file:{serial}"),
        "-monitor".into(),
        "none".into(),
        "-qmp".into(),
        format!("unix:{qmp},server,nowait"),
        "-name".into(),
        format!("creance-{}", inst.name),
        "-smbios".into(),
        hw.smbios_type0,
        "-smbios".into(),
        hw.smbios_type1,
        "-smbios".into(),
        hw.smbios_type2,
        "-smbios".into(),
        hw.smbios_type3,
    ];
    if no_nic {
        // QEMU creates a default user-mode NIC when no network option is
        // present at all; no-NIC must be explicit or the topology claim is
        // false (verified live: enp0s2 otherwise appears DOWN but present).
        args.extend(["-nic".into(), "none".into()]);
    } else {
        // slirp user networking: unprivileged NAT, same posture as the
        // macOS backend's usernet — the in-guest OUTPUT DROP firewall
        // (provision script) is the enforcement plane, so first-boot
        // provisioning (apt, node) still has a network until the lockdown
        // lands. Once the instance is provisioned, `restrict=on` is the
        // second line of defense. restrict cannot be toggled live.
        args.extend([
            "-netdev".into(),
            format!(
                "user,id=net0,{}hostfwd=tcp:127.0.0.1:{}-:22",
                if provisioned { "restrict=on," } else { "" },
                inst.ssh_local_port
            ),
            "-device".into(),
            format!("virtio-net-pci,netdev=net0,mac={}", inst.hw_mac),
        ]);
    }
    // Disks: legacy records keep virtio-blk (their first boot rendered
    // for it); new instances get an ICH9 AHCI controller + OEM ATA
    // identify strings — a real laptop's storage topology, no Red Hat
    // strings. virtio-rng is gone for everyone: -cpu host gives the
    // guest RDRAND, the device only ever advertised itself.
    if hw_rec.disks == "sata" {
        // The seed rides the AHCI bus as a plain ATA disk, not ATAPI:
        // ds-identify runs before the cdrom driver probes, so a seed on
        // sr0 is missed and cloud-init falls back to DataSourceNone
        // (verified live — the guest user was never created). ide-hd
        // rejects read-only drives, so the backing loses readonly=on;
        // NoCloud never writes it anyway.
        args.extend([
            "-drive".into(),
            format!("file={seed},if=none,id=seed,format=raw"),
            "-device".into(),
            "ich9-ahci,id=ahci".into(),
            "-device".into(),
            format!(
                "ide-hd,drive=boot,bus=ahci.0,bootindex=1,model={},serial={}",
                ata.model, ata.serial
            ),
            "-device".into(),
            format!(
                "ide-hd,drive=seed,bus=ahci.1,model={},serial={}",
                ata.model, ata.serial
            ),
        ]);
    } else {
        // The NoCloud seed on its own read-only disk.
        args.extend([
            "-drive".into(),
            format!("file={seed},if=none,id=seed,format=raw,readonly=on"),
            "-device".into(),
            "virtio-blk-pci,drive=boot,bootindex=1".into(),
            "-device".into(),
            "virtio-blk-pci,drive=seed".into(),
        ]);
    }
    // Own-wire dataplane: the gate daemon bridges this AF_VSOCK
    // listener to the managed core's loopback port, replacing the
    // ssh -R encryption layer on the hot path. hw_cid 0 = legacy
    // record — no device, the ssh -R wire keeps serving it.
    if hw_rec.cid > 0 {
        args.extend([
            "-device".into(),
            format!("vhost-vsock-pci,guest-cid={}", hw_rec.cid),
        ]);
    }
    Ok(args)
}

/// Spawns the instance's qemu, detached in its own process group and pinned
/// by a start-token-bound pid file. Nothing is waited for here.
pub fn start(
    inst: &Instance,
    dir: &str,
    state: &str,
    intent: &crate::runtime::BootRuntimeIntent,
) -> Result<(), String> {
    kvm_available()?;
    // Resolve the boot contract once and use the same values for both the
    // qemu argv and the persisted evidence. Re-reading env after spawn could
    // record a different truth from the process actually started.
    let network = intent.network;
    let control = intent.control;
    let args = build_args(inst, dir, state, intent)?;
    let mut cmd = Command::new(qemu_binary());
    vm::strip_env(&mut cmd);
    cmd.args(&args)
        .process_group(0)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    let child = cmd.spawn().map_err(|e| format!("cannot start qemu: {e}"))?;
    let pid_file = paths::join(dir, "qemu.pid");
    if let Err(e) = pidfile::write(&pid_file, child.id() as i32) {
        unsafe {
            libc::kill(child.id() as i32, libc::SIGKILL);
        }
        let mut child = child;
        let _ = child.wait();
        return Err(format!("cannot pin the qemu process: {e}"));
    }
    let recorded_at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let Some(pid_entry) = pidfile::load(&pid_file) else {
        let _ = stop(dir);
        return Err("cannot reload the qemu pid record for the boot contract".to_owned());
    };
    let provisioned = Path::new(&paths::join(dir, "provisioned")).is_file();
    let (boot_network, boot_control) = effective_boot_shape(network, control, provisioned);
    let contract = crate::runtime::BootContract {
        version: 1,
        backend: crate::runtime::BackendKind::QemuKvm.as_str().to_owned(),
        network_mode: boot_network.as_str().to_owned(),
        control_transport: boot_control.as_str().to_owned(),
        pid: pid_entry.pid,
        started: pid_entry.started,
        recorded_at,
    };
    if let Err(e) = crate::runtime::write_boot_contract(dir, &contract) {
        let _ = stop(dir);
        return Err(format!("cannot persist the qemu boot contract: {e}"));
    }
    std::mem::forget(child);
    Ok(())
}

/// Polls until an ssh `true` lands (or the budget dies). The first
/// successful connect pins the guest host key into the instance's
/// known_hosts — every later consumer uses StrictHostKeyChecking=yes.
/// A qemu that dies at any point aborts the wait immediately — a
/// hostfwd bind race kills the process at spawn, and nobody should
/// poll a corpse for ten minutes.
pub fn wait_ssh(target: &SshTarget, pid_file: &str, budget: Duration) -> Result<(), String> {
    let deadline = Instant::now() + budget;
    let mut last: String;
    loop {
        if !pidfile::alive(pid_file) {
            return Err(
                "qemu 进程已退出（hostfwd 端口被占用或启动即败）；请查看实例目录 serial.log"
                    .to_owned(),
            );
        }
        let mut cmd = Command::new("ssh");
        vm::apply_ssh_options(&mut cmd, target)?;
        cmd.arg("-o")
            .arg("StrictHostKeyChecking=accept-new")
            .arg("127.0.0.1")
            .arg("true");
        if let Ok(out) = cmd.output() {
            if out.status.success() {
                return Ok(());
            }
            last = String::from_utf8_lossy(&out.stderr).trim().to_owned();
        } else {
            last = "cannot spawn ssh".to_owned();
        }
        if Instant::now() >= deadline {
            return Err(format!(
                "guest ssh 未在预算内就绪（{last}）；请查看实例目录 serial.log"
            ));
        }
        std::thread::sleep(SSH_POLL);
    }
}

/// The stop ladder: QMP powerdown (guest acpid) → SIGTERM (token-proven) →
/// SIGKILL (token-proven). A dead instance is a no-op. Waits judge the
/// PROCESS (kill(pid,0)), never the pid file — pidfile::stop removes the
/// file, so a file-based wait would vacuously succeed on the first tick
/// and let delete() unlink a live instance directory.
pub fn stop(dir: &str) -> Result<(), String> {
    let pid_file = paths::join(dir, "qemu.pid");
    let entry = pidfile::load(&pid_file);
    let Some(entry) = entry else {
        crate::runtime::remove_boot_contract(dir);
        return Ok(());
    };
    // entry_alive first reaps a zombie child. seal/reboot is the first
    // flow where the same process that spawned qemu also stops it; plain
    // kill(pid,0) keeps answering for that zombie long after qemu exits.
    let alive = || pidfile::entry_alive(&entry);
    if !alive() {
        let _ = std::fs::remove_file(&pid_file);
        crate::runtime::remove_boot_contract(dir);
        return Ok(());
    }
    let qmp = paths::join(dir, "qmp.sock");
    let _ = qmp_powerdown(&qmp);
    if wait_until(|| !alive(), POWERDOWN_BUDGET, SSH_POLL) {
        let _ = std::fs::remove_file(&pid_file);
        crate::runtime::remove_boot_contract(dir);
        return Ok(());
    }
    pidfile::stop(&pid_file);
    if wait_until(|| !alive(), TERM_BUDGET, SSH_POLL) {
        let _ = std::fs::remove_file(&pid_file);
        crate::runtime::remove_boot_contract(dir);
        return Ok(());
    }
    if !entry.started.is_empty() && pidfile::process_start_token(entry.pid) == entry.started {
        unsafe {
            libc::kill(entry.pid, libc::SIGKILL);
        }
        if wait_until(|| !alive(), TERM_BUDGET, SSH_POLL) {
            let _ = std::fs::remove_file(&pid_file);
            crate::runtime::remove_boot_contract(dir);
            return Ok(());
        }
        return Err("qemu 拒绝退出（SIGKILL 后仍存活）".to_owned());
    }
    Err("qemu 无法被安全停止（pid 复用防护拒绝发信号）".to_owned())
}

fn wait_until(mut cond: impl FnMut() -> bool, budget: Duration, step: Duration) -> bool {
    let deadline = Instant::now() + budget;
    while Instant::now() < deadline {
        if cond() {
            return true;
        }
        std::thread::sleep(step);
    }
    cond()
}

/// One QMP command exchange: greeting → capabilities → system_powerdown.
fn qmp_powerdown(sock: &str) -> Result<(), String> {
    let mut stream = std::os::unix::net::UnixStream::connect(sock)
        .map_err(|e| format!("qmp unreachable: {e}"))?;
    // A hung qemu must not wedge stop()/delete() here: the socket stays on
    // a short I/O deadline regardless of the outer powerdown budget.
    stream
        .set_read_timeout(Some(std::time::Duration::from_secs(10)))
        .map_err(|e| e.to_string())?;
    stream
        .set_write_timeout(Some(std::time::Duration::from_secs(10)))
        .map_err(|e| e.to_string())?;
    let mut reader = BufReader::new(stream.try_clone().map_err(|e| e.to_string())?);
    let mut line = String::new();
    reader
        .read_line(&mut line)
        .map_err(|e| format!("qmp greeting: {e}"))?;
    for command in ["qmp_capabilities", "system_powerdown"] {
        let msg = format!("{{\"execute\":\"{command}\"}}\n");
        stream
            .write_all(msg.as_bytes())
            .map_err(|e| format!("qmp {command}: {e}"))?;
        stream.flush().map_err(|e| e.to_string())?;
        let mut reply = String::new();
        reader
            .read_line(&mut reply)
            .map_err(|e| format!("qmp {command} reply: {e}"))?;
        if reply.contains("\"error\"") {
            return Err(format!("qmp {command} refused: {reply}"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inst() -> Instance {
        Instance {
            version: 1,
            name: "ws-0123abcd".to_owned(),
            instance_id: "creance-ws-0123abcd-0123456789ab".to_owned(),
            hw_mac: "00:14:22:11:22:33".to_owned(),
            ssh_local_port: 40022,
            memory_gib: 8,
            cpus: 4,
            disk_gib: 24,
            arch: "amd64".to_owned(),
            workspace: "/home/me/ws".to_owned(),
            created: "2026-11-21T00:00:00Z".to_owned(),
        }
    }

    fn dir_with_files() -> String {
        let dir = std::env::temp_dir()
            .join(format!("creance-runner-{}", crate::token()[..8].to_owned()))
            .to_string_lossy()
            .into_owned();
        std::fs::create_dir_all(&dir).unwrap();
        for name in ["seed.img", "disk.qcow2"] {
            std::fs::write(Path::new(&dir).join(name), b"x").unwrap();
        }
        dir
    }

    fn state_with_base() -> String {
        let state = dir_with_files();
        let base = super::super::image::base_image_path(&state, "amd64");
        std::fs::create_dir_all(Path::new(&base).parent().unwrap()).unwrap();
        std::fs::write(&base, b"x").unwrap();
        state
    }

    // Check whole argv pairs. A substring check could also pass for
    // a different directory sharing a prefix or a second host share.
    fn assert_workspace_share(args: &[String], workspace: &str) {
        let mut exports = Vec::new();
        let mut mounts = Vec::new();
        let (pairs, rest) = args.as_chunks::<2>();
        assert!(rest.is_empty());
        for pair in pairs {
            let value = pair[1].as_str();
            match pair[0].trim_start_matches('-') {
                "fsdev" => exports.push(value),
                "device" if value.starts_with("virtio-9p") || value.contains(",fsdev=") => {
                    mounts.push(value);
                }
                "virtfs" | "virtfs_synth" | "smb" => panic!("unexpected share {pair:?}"),
                "device" if value.starts_with("vhost-user-fs") => panic!("unexpected virtiofs"),
                "netdev" | "net" | "nic" => assert!(!value.contains(",smb=")),
                _ => {}
            }
        }
        assert_eq!(
            exports,
            [format!(
                "local,id=host0,path={workspace},security_model=mapped-xattr"
            )]
        );
        assert_eq!(mounts, ["virtio-9p-pci,fsdev=host0,mount_tag=creance"]);
    }

    #[cfg(target_arch = "x86_64")]
    #[test]
    fn workspace_share_rejects_commas_in_a_saved_record() {
        let dir = dir_with_files();
        let state = state_with_base();
        let mut instance = inst();
        instance.workspace = "/projects/research,2026".into();
        let result = build_args(
            &instance,
            &dir,
            &state,
            &crate::runtime::BootRuntimeIntent::production(),
        );
        std::fs::remove_dir_all(&dir).unwrap();
        std::fs::remove_dir_all(&state).unwrap();
        assert!(result.is_err_and(|err| err.contains("逗号")));
    }

    #[test]
    fn args_lock_the_topology_contract() {
        let dir = dir_with_files();
        let state = dir_with_files();
        let base = super::super::image::base_image_path(&state, "amd64");
        std::fs::create_dir_all(Path::new(&base).parent().unwrap()).unwrap();
        std::fs::write(&base, b"x").unwrap();
        let mut instance = inst();
        instance.workspace = "/projects/研究 workspace".into();
        let args = build_args(
            &instance,
            &dir,
            &state,
            &crate::runtime::BootRuntimeIntent::production(),
        )
        .unwrap();
        let joined = args.join(" ");
        // KVM hard-required, never silent TCG.
        assert!(joined.contains("accel=kvm"), "{joined}");
        // slirp NAT: restrict=on lands only after provisioning (the
        // `provisioned` marker). Exactly one netdev, one hostfwd: ssh to
        // the guest, nothing else.
        assert!(!joined.contains("restrict=on"), "{joined}");
        assert_eq!(joined.matches("hostfwd=").count(), 1);
        assert_eq!(joined.matches("-netdev").count(), 1);
        assert!(joined.contains("hostfwd=tcp:127.0.0.1:40022-:22"));
        assert_workspace_share(&args, &instance.workspace);
        // Boot from the instance overlay of the verified base.
        assert!(joined.contains("file="));
        // Headless, serial logged, QMP present.
        assert!(joined.contains("-display none"));
        assert!(joined.contains("serial"));
        assert!(joined.contains("qmp.sock"));
        std::fs::remove_dir_all(&dir).unwrap();
        std::fs::remove_dir_all(&state).unwrap();
    }

    #[test]
    fn sata_hw_record_emits_ahci_and_vsock() {
        let dir = dir_with_files();
        let state = dir_with_files();
        let base = super::super::image::base_image_path(&state, "amd64");
        std::fs::create_dir_all(Path::new(&base).parent().unwrap()).unwrap();
        std::fs::write(&base, b"x").unwrap();
        std::fs::write(
            Path::new(&dir).join("hw.json"),
            r#"{"version":1,"disks":"sata","cid":40001}"#,
        )
        .unwrap();
        let args = build_args(
            &inst(),
            &dir,
            &state,
            &crate::runtime::BootRuntimeIntent::production(),
        )
        .unwrap();
        let joined = args.join(" ");
        // AHCI disks carry OEM ATA strings — no virtio-blk, no Red Hat.
        assert!(joined.contains("ich9-ahci"), "{joined}");
        assert!(joined.contains("ide-hd,drive=boot,bus=ahci.0"), "{joined}");
        assert!(joined.contains("ide-hd,drive=seed,bus=ahci.1"), "{joined}");
        assert!(!joined.contains("virtio-blk"), "{joined}");
        assert!(!joined.contains("readonly=on"), "{joined}");
        // Own-wire dataplane: the vsock device rides the record's CID.
        assert!(
            joined.contains("vhost-vsock-pci,guest-cid=40001"),
            "{joined}"
        );
        // The seed is a writable drive — ide-hd refuses read-only
        // backends (live-verified; ATAPI seeds go DataSourceNone).
        assert!(
            joined.contains("file=") && joined.contains("id=seed"),
            "{joined}"
        );
        std::fs::remove_dir_all(&dir).unwrap();
        std::fs::remove_dir_all(&state).unwrap();
    }

    #[test]
    fn stop_liveness_reaps_same_process_zombies() {
        // seal/reboot stops a qemu that this same process spawned. A raw
        // kill(pid,0) probe reads that zombie as alive until pidfile::stop
        // happens to reap it; entry_alive makes the powerdown wait correct
        // liveness test here (and it reaps the child for the next boot).
        let src = include_str!("runner.rs");
        let start = src.find("pub fn stop(dir: &str)").unwrap();
        let end = src[start..].find("fn wait_until").unwrap() + start;
        let stop = &src[start..end];
        assert!(
            stop.contains("pidfile::entry_alive(&entry)"),
            "qemu stop must use zombie-aware liveness"
        );
        assert!(
            !stop.contains("pidfile::process_alive(entry.pid)"),
            "kill(pid,0) alone keeps a same-process zombie alive"
        );
    }

    #[test]
    fn missing_instance_files_refuse_to_boot() {
        let state = dir_with_files();
        let empty = std::env::temp_dir()
            .join(format!(
                "creance-runner-empty-{}",
                crate::token()[..8].to_owned()
            ))
            .to_string_lossy()
            .into_owned();
        std::fs::create_dir_all(&empty).unwrap();
        let err = build_args(
            &inst(),
            &empty,
            &state,
            &crate::runtime::BootRuntimeIntent::production(),
        )
        .unwrap_err();
        assert!(err.contains("缺少实例文件"), "{err}");
        std::fs::remove_dir_all(&empty).unwrap();
        std::fs::remove_dir_all(&state).unwrap();
    }

    #[test]
    fn runtime_network_mode_is_explicit() {
        assert_eq!(
            crate::runtime::parse_network_mode(None, QEMU_RUNTIME_NETWORK_ENV).unwrap(),
            crate::runtime::RuntimeNetworkMode::Nat
        );
        assert_eq!(
            crate::runtime::parse_network_mode(Some("nat"), QEMU_RUNTIME_NETWORK_ENV).unwrap(),
            crate::runtime::RuntimeNetworkMode::Nat
        );
        assert_eq!(
            crate::runtime::parse_network_mode(Some("none"), QEMU_RUNTIME_NETWORK_ENV).unwrap(),
            crate::runtime::RuntimeNetworkMode::None
        );
        assert!(crate::runtime::parse_network_mode(Some("off"), QEMU_RUNTIME_NETWORK_ENV).is_err());
    }

    #[test]
    fn no_nic_runtime_removes_the_upstream_device() {
        let dir = dir_with_files();
        let state = state_with_base();
        std::fs::write(
            Path::new(&dir).join("provisioned"),
            b"ok
",
        )
        .unwrap();
        std::fs::write(
            Path::new(&dir).join("provision-gen"),
            b"2
",
        )
        .unwrap();
        std::fs::write(
            Path::new(&dir).join("hw.json"),
            r#"{"version":1,"disks":"sata","cid":40001}"#,
        )
        .unwrap();
        let args = build_args_inner(
            &inst(),
            &dir,
            &state,
            crate::runtime::RuntimeNetworkMode::None,
            crate::control::ControlTransport::Vsock,
        )
        .unwrap();
        assert_workspace_share(&args, &inst().workspace);
        let args = args.join(" ");
        assert!(!args.contains("-netdev"), "{args}");
        assert!(!args.contains("virtio-net"), "{args}");
        assert!(!args.contains("hostfwd="), "{args}");
        assert!(args.contains("-nic none"), "{args}");
        assert!(args.contains("vhost-vsock-pci,guest-cid=40001"), "{args}");
        std::fs::remove_dir_all(&dir).unwrap();
        std::fs::remove_dir_all(&state).unwrap();
    }

    #[test]
    fn no_nic_runtime_provisions_over_nat_then_requires_vsock_control() {
        let dir = dir_with_files();
        let state = state_with_base();
        let args = build_args_inner(
            &inst(),
            &dir,
            &state,
            crate::runtime::RuntimeNetworkMode::None,
            crate::control::ControlTransport::Vsock,
        )
        .unwrap()
        .join(" ");
        assert!(args.contains("-netdev"), "{args}");
        assert!(args.contains("hostfwd="), "{args}");
        assert!(!args.contains("-nic none"), "{args}");
        std::fs::write(
            Path::new(&dir).join("provisioned"),
            b"ok
",
        )
        .unwrap();
        let err = build_args_inner(
            &inst(),
            &dir,
            &state,
            crate::runtime::RuntimeNetworkMode::None,
            crate::control::ControlTransport::Ip,
        )
        .unwrap_err();
        assert!(err.contains("=vsock"), "{err}");
        let err = build_args_inner(
            &inst(),
            &dir,
            &state,
            crate::runtime::RuntimeNetworkMode::None,
            crate::control::ControlTransport::Vsock,
        )
        .unwrap_err();
        assert!(err.contains("generation>=2"), "{err}");
        std::fs::write(
            Path::new(&dir).join("provision-gen"),
            b"2
",
        )
        .unwrap();
        let err = build_args_inner(
            &inst(),
            &dir,
            &state,
            crate::runtime::RuntimeNetworkMode::None,
            crate::control::ControlTransport::Vsock,
        )
        .unwrap_err();
        assert!(err.contains("virtio-vsock CID"), "{err}");
        std::fs::remove_dir_all(&dir).unwrap();
        std::fs::remove_dir_all(&state).unwrap();
    }

    #[test]
    fn restrict_lands_only_after_provisioning() {
        // F-076/F-077: the marker alone decides the second line of
        // defense — same dir, one flag flip, restrict toggles.
        let dir = dir_with_files();
        let state = dir_with_files();
        let base = super::super::image::base_image_path(&state, "amd64");
        std::fs::create_dir_all(Path::new(&base).parent().unwrap()).unwrap();
        std::fs::write(&base, b"x").unwrap();
        std::fs::write(Path::new(&dir).join("provisioned"), b"ok\n").unwrap();
        let args = build_args(
            &inst(),
            &dir,
            &state,
            &crate::runtime::BootRuntimeIntent::production(),
        )
        .unwrap();
        assert_workspace_share(&args, &inst().workspace);
        let args = args.join(" ");
        assert!(args.contains("user,id=net0,restrict=on,hostfwd="), "{args}");
        std::fs::remove_dir_all(&dir).unwrap();
        std::fs::remove_dir_all(&state).unwrap();
    }

    #[test]
    fn effective_boot_shape_separates_provision_boot_from_sealed_boot() {
        assert_eq!(
            effective_boot_shape(
                crate::runtime::RuntimeNetworkMode::None,
                crate::control::ControlTransport::Vsock,
                false,
            ),
            (
                crate::runtime::RuntimeNetworkMode::Nat,
                crate::control::ControlTransport::Ip
            )
        );
        assert_eq!(
            effective_boot_shape(
                crate::runtime::RuntimeNetworkMode::None,
                crate::control::ControlTransport::Vsock,
                true,
            ),
            (
                crate::runtime::RuntimeNetworkMode::None,
                crate::control::ControlTransport::Vsock
            )
        );
    }
}
