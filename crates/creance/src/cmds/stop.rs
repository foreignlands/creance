//! Stop a single resolved environment under the caller's lifecycle lock.
use crate::lifecycle::{Category, Failure, Stage, Target};
use creance_gate::gate;
use creance_vm::{paths, pidfile, vm};
use std::panic::{AssertUnwindSafe, catch_unwind};

pub(super) fn execute(target: &Target, keep_proxy: bool) -> Result<(), Failure> {
    execute_with(
        target,
        keep_proxy,
        vm::stop_vm,
        retire_gate,
        gate::close_gates,
        stop_proxy,
    )
}

// These helpers remove records on a best-effort basis. A missing record
// is normal on repeated stops. An unreadable or surviving one is not.
fn require_removed(path: &str) -> Result<(), String> {
    match std::fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        _ => Err("无法确认停止记录已清理。".into()),
    }
}

fn retire_gate(profile: &str, instance: &str) -> Result<(), String> {
    let dir = paths::join(&vm::instances_root(profile), instance);
    gate::close_and_remove(profile, &dir, super::proxy_store_port(profile))?;
    require_removed(&paths::join(&dir, "cage-gate.json"))?;
    require_removed(&pidfile::proxy_pid_file(profile, "tunnel.pid"))
}

fn stop_proxy(profile: &str) -> Result<(), String> {
    creance_proxy::service::stop(profile)?;
    #[cfg(target_os = "linux")]
    {
        require_removed(&pidfile::proxy_pid_file(profile, "core.pid"))?;
        require_removed(&creance_proxy::socket(profile))?;
    }
    Ok(())
}

fn attempt<T>(stage: Stage, action: impl FnOnce() -> T) -> Result<T, Failure> {
    catch_unwind(AssertUnwindSafe(action))
        .map_err(|_| Failure::new(stage, Category::Internal, "停止环境时发生异常。"))
}

fn cleanup(stage: Stage, action: impl FnOnce() -> Result<(), String>) -> Result<(), Failure> {
    attempt(stage, action)?.map_err(|detail| Failure::new(stage, Category::Cleanup, detail))
}

// runner::stop treats a failed pid read as an absent VM and removes the
// boot contract. Preserve evidence until we can identify the process.
#[cfg(target_os = "linux")]
fn needs_backend_stop(profile: &str, instance: &str) -> Result<bool, Failure> {
    let dir = paths::join(&vm::instances_root(profile), instance);
    let path = paths::join(&dir, "qemu.pid");
    let known = match std::fs::symlink_metadata(&path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            // Use the same evidence as status (including stale unbound
            // QMP sockets). An uncreated target has no records to check.
            vm::instance_stopped(profile, instance)
                || [
                    vm::instance_marker(profile, instance),
                    creance_vm::runtime::boot_contract_path(&dir),
                    paths::join(&dir, "qmp.sock"),
                    paths::join(&dir, ".up.lock"),
                ]
                .iter()
                .all(|p| require_removed(p).is_ok())
        }
        // A bound PID still allows an emergency stop when other files
        // are damaged, even if a full status query cannot be answered.
        Ok(m) if m.is_file() => pidfile::load(&path).is_some_and(|entry| {
            entry.pid > 0
                && !entry.started.is_empty()
                && pidfile::process_start_token(entry.pid) == entry.started
        }),
        _ => false,
    };
    if known {
        Ok(true)
    } else if creance_vm::qemu::retire_interrupted_boot(profile, instance) {
        // Never invoke the signalling path for a dead PID, even on PID reuse.
        Ok(false)
    } else {
        Err(Failure::new(
            Stage::Stop,
            Category::Backend,
            "无法核实虚拟机进程记录。已保留启动记录和代理，请核对运行状态。",
        ))
    }
}

fn execute_with(
    target: &Target,
    keep_proxy: bool,
    stop_vm: impl FnOnce(&str, &str) -> i32,
    retire_gate: impl FnOnce(&str, &str) -> Result<(), String>,
    close_gates: impl FnOnce(&str) -> Result<(), String>,
    stop_proxy: impl FnOnce(&str) -> Result<(), String>,
) -> Result<(), Failure> {
    let profile = &target.profile;
    let instance = &target.instance;
    let stopped = attempt(Stage::Stop, || {
        #[cfg(target_os = "linux")]
        if !needs_backend_stop(profile, instance)? {
            return Ok(());
        }
        let code = stop_vm(profile, instance);
        if code == 0 {
            Ok(())
        } else {
            Err(Failure::new(Stage::Stop, Category::Backend, "虚拟机停止失败。").with_code(code))
        }
    })
    .and_then(|result| result);
    // F-019: always retire this instance's gate, even after a backend
    // failure. Keep the shared core if the VM might still need it.
    let retired = cleanup(Stage::GateCleanup, || retire_gate(profile, instance));
    if stopped.is_err() || keep_proxy {
        return stopped.and(retired);
    }
    retired.and(stop_core_with(profile, close_gates, stop_proxy))
}

// Explicit proxy-only shutdown also runs both cleanups, without touching
// the VM or its boot contract.
pub(super) fn stop_core(target: &Target) -> Result<(), Failure> {
    stop_core_with(&target.profile, gate::close_gates, stop_proxy)
}

fn stop_core_with(
    profile: &str,
    close_gates: impl FnOnce(&str) -> Result<(), String>,
    stop_proxy: impl FnOnce(&str) -> Result<(), String>,
) -> Result<(), Failure> {
    // Run both steps before returning the earliest error. A failure in
    // one cleanup must never skip the remaining requested cleanup.
    let closed = cleanup(Stage::GateCleanup, || close_gates(profile));
    let proxy = cleanup(Stage::ProxyCleanup, || stop_proxy(profile));
    closed.and(proxy)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    const ALL: [&str; 4] = ["vm", "gate", "gates", "proxy"];

    fn target() -> Target {
        let path = std::env::temp_dir()
            .join(format!("stop-test-{}", &creance_vm::token()[..12]))
            .join("config.json");
        crate::lifecycle::Environment::from_config(path.to_str().unwrap().to_owned())
            .lock("stop")
            .unwrap()
    }

    fn finish(target: Target) {
        let profile = target.profile.clone();
        drop(target);
        std::fs::remove_dir_all(profile).unwrap();
    }

    fn run(
        keep_proxy: bool,
        failures: &[&str],
        panic_at: Option<&str>,
    ) -> (Result<(), Failure>, Vec<&'static str>) {
        let target = target();
        let calls = RefCell::new(Vec::new());
        let call = |step: &'static str, profile: &str, instance: Option<&str>| {
            assert_eq!(profile, target.profile);
            assert!(!crate::lifecycle::idle(profile));
            if let Some(instance) = instance {
                assert_eq!(instance, target.instance);
            }
            calls.borrow_mut().push(step);
            assert_ne!(Some(step), panic_at, "synthetic failure");
            if failures.contains(&step) {
                Err("test failure".to_owned())
            } else {
                Ok(())
            }
        };
        let result = execute_with(
            &target,
            keep_proxy,
            |p, i| if call("vm", p, Some(i)).is_ok() { 0 } else { 7 },
            |p, i| call("gate", p, Some(i)),
            |p| call("gates", p, None),
            |p| call("proxy", p, None),
        );
        finish(target);
        (result, calls.into_inner())
    }

    #[test]
    fn each_request_stops_one_pinned_instance_and_honours_keep_proxy() {
        for keep in [false, true] {
            let (result, calls) = run(keep, &[], None);
            assert!(result.is_ok());
            assert_eq!(calls, if keep { &ALL[..2] } else { &ALL[..] });
        }
    }

    #[test]
    fn failed_vm_still_retires_the_gate_and_keeps_its_exit_code_and_proxy() {
        for keep in [false, true] {
            let (result, calls) = run(keep, &["vm", "gate"], None);
            let failure = result.unwrap_err();
            assert_eq!(calls, ALL[..2]);
            assert_eq!(failure.exit_code(), 7);
            assert_eq!(failure.public().stage, Stage::Stop);
            assert_eq!(failure.public().category, Category::Backend);
        }
    }

    #[test]
    fn cleanup_errors_do_not_abort_the_remaining_steps_or_report_success() {
        for (failed, expected, keep) in [
            ("gate", Stage::GateCleanup, true),
            ("gate", Stage::GateCleanup, false),
            ("gates", Stage::GateCleanup, false),
            ("proxy", Stage::ProxyCleanup, false),
        ] {
            let (result, calls) = run(keep, &[failed], None);
            let failure = result.unwrap_err();
            assert_eq!(calls, if keep { &ALL[..2] } else { &ALL[..] });
            assert_ne!(failure.exit_code(), 0);
            assert_eq!(failure.public().stage, expected);
            assert_eq!(failure.public().category, Category::Cleanup);
        }
    }

    #[test]
    fn panics_do_not_escape_or_skip_independent_cleanup() {
        for (step, stage) in [
            ("vm", Stage::Stop),
            ("gate", Stage::GateCleanup),
            ("gates", Stage::GateCleanup),
            ("proxy", Stage::ProxyCleanup),
        ] {
            let (result, calls) = run(false, &[], Some(step));
            let failure = result.unwrap_err();
            assert_eq!(calls, if step == "vm" { &ALL[..2] } else { &ALL[..] });
            assert_ne!(failure.exit_code(), 0);
            assert_eq!(failure.public().stage, stage);
            assert_eq!(failure.public().category, Category::Internal);
        }
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn unreadable_qemu_pid_preserves_boot_evidence_and_the_proxy() {
        use std::{cell::Cell, fs, path::PathBuf};
        let target = target();
        let dir = PathBuf::from(creance_vm::qemu::instance_dir(
            &target.profile,
            &target.instance,
        ));
        fs::create_dir_all(&dir).unwrap();
        let pid = dir.join("qemu.pid");
        let boot = dir.join("boot-contract.json");
        fs::write(&pid, b"not a pid").unwrap();
        fs::write(&boot, b"keep this boot record").unwrap();
        let gates = Cell::new(0);
        let shared = Cell::new(0);
        let backend = Cell::new(0);
        let stop = || {
            execute_with(
                &target,
                false,
                |profile, instance| {
                    backend.set(backend.get() + 1);
                    vm::stop_vm(profile, instance)
                },
                |_, _| {
                    gates.set(gates.get() + 1);
                    Ok(())
                },
                |_| {
                    shared.set(shared.get() + 1);
                    Ok(())
                },
                |_| {
                    shared.set(shared.get() + 1);
                    Ok(())
                },
            )
        };
        let result = stop();
        assert!(
            result.is_err() && boot.exists() && shared.get() == 0,
            "success={}, boot retained={}, shared cleanup calls={}",
            result.is_ok(),
            boot.exists(),
            shared.get()
        );
        let failure = result.unwrap_err();
        assert_eq!(failure.public().stage, Stage::Stop);
        assert_eq!(failure.public().category, Category::Backend);
        assert_eq!(backend.get(), 0);
        assert_eq!(gates.get(), 1);
        assert_eq!(fs::read(&pid).unwrap(), b"not a pid");
        assert_eq!(fs::read(&boot).unwrap(), b"keep this boot record");

        fs::remove_file(pid).unwrap();
        let orphan = stop();
        assert!(
            orphan.is_err() && boot.exists() && shared.get() == 0,
            "absent pid: success={}, boot retained={}, shared cleanup calls={}",
            orphan.is_ok(),
            boot.exists(),
            shared.get()
        );
        assert_eq!(fs::read(&boot).unwrap(), b"keep this boot record");
        fs::remove_file(boot).unwrap();
        let socket = dir.join("qmp.sock");
        fs::write(&socket, b"unexpected object").unwrap();
        assert!(stop().is_err());
        assert_eq!(backend.get(), 0);
        assert_eq!(shared.get(), 0);
        fs::remove_file(socket).unwrap();
        // An empty instance directory, then a complete, stopped instance.
        assert!(stop().is_ok());
        fs::write(
            dir.join("instance.json"),
            serde_json::json!({
                "version":1, "name":target.instance, "instance_id":"test", "ssh_local_port":1,
                "memory_gib":8, "cpus":4, "disk_gib":24, "arch":"amd64",
                "workspace":target.workspace, "created":"test"
            })
            .to_string(),
        )
        .unwrap();
        fs::write(dir.join("disk.qcow2"), b"guest").unwrap();
        assert!(vm::instance_stopped(&target.profile, &target.instance));
        assert!(stop().is_ok());
        assert_eq!(backend.get(), 2);
        assert_eq!(gates.get(), 5);
        assert_eq!(shared.get(), 4);
        finish(target);
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn explicit_stop_recovers_only_a_proven_interrupted_boot_without_signalling() {
        use std::{fs, os::unix::net::UnixListener, path::PathBuf};
        let target = target();
        let dir = PathBuf::from(creance_vm::qemu::instance_dir(
            &target.profile,
            &target.instance,
        ));
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("instance.json"),
            serde_json::json!({
                "version":1, "name":target.instance, "instance_id":"test", "ssh_local_port":1,
                "memory_gib":8, "cpus":4, "disk_gib":24, "arch":"amd64",
                "workspace":target.workspace, "created":"test"
            })
            .to_string(),
        )
        .unwrap();
        let disk = dir.join("disk.qcow2");
        fs::write(&disk, b"existing data").unwrap();
        let pid = dir.join("qemu.pid");
        let contract = dir.join("boot-contract.json");
        let records =
            |process: i32, token: &str| {
                fs::write(
                    &pid,
                    serde_json::json!({"pid":process,"started":"100"}).to_string(),
                )
                .unwrap();
                fs::write(&contract, serde_json::json!({
                "version":1,"backend":"qemu-kvm","network_mode":"nat","control_transport":"ip",
                "pid":process,"started":token,"recorded_at":1
            }).to_string()).unwrap();
            };
        let stop = || {
            execute_with(
                &target,
                true,
                |_, _| panic!("never stop another process"),
                |_, _| Ok(()),
                |_| panic!("shared gates"),
                |_| panic!("proxy"),
            )
        };
        records(i32::MAX, "100");
        assert!(stop().is_err(), "no startup lock evidence");
        fs::File::create(dir.join(".up.lock")).unwrap();
        records(std::process::id() as i32, "100");
        assert!(stop().is_err(), "reused pid");
        records(i32::MAX, "101");
        assert!(stop().is_err(), "unpaired contract");
        records(i32::MAX, "100");
        let socket = dir.join("qmp.sock");
        let _listener = UnixListener::bind(&socket).unwrap();
        assert!(stop().is_err(), "active QMP");
        assert!(pid.exists() && contract.exists());
        // Simulate a host reboot with no socket path. A concurrent fork may
        // keep a listener reference alive even after we close our own.
        fs::remove_file(socket).unwrap();
        assert_eq!(vm::instance_facts(&target.profile, &target.instance), None);
        assert!(stop().is_ok(), "dead pid, valid boot pair and inactive QMP");
        assert!(!pid.exists() && !contract.exists());
        assert_eq!(fs::read(&disk).unwrap(), b"existing data");
        assert!(vm::instance_stopped(&target.profile, &target.instance));
        finish(target);
    }

    #[test]
    fn repeated_cleanup_accepts_absence_but_never_a_surviving_record() {
        let target = target();
        let record = std::path::Path::new(&target.profile).join("cage-gate.json");
        let path = record.to_str().unwrap();
        let stop = || {
            execute_with(
                &target,
                false,
                |_, _| 0,
                |_, _| require_removed(path),
                |_| Ok(()),
                |_| Ok(()),
            )
        };
        std::fs::create_dir(&record).unwrap();
        assert_eq!(stop().unwrap_err().public().stage, Stage::GateCleanup);
        std::fs::remove_dir(&record).unwrap();
        std::os::unix::fs::symlink("missing", &record).unwrap();
        assert_eq!(stop().unwrap_err().public().stage, Stage::GateCleanup);
        std::fs::remove_file(&record).unwrap();
        assert!(stop().is_ok());
        assert!(stop().is_ok());
        finish(target);
    }
}
