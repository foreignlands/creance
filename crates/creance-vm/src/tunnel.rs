//! The guest's single route out: an ssh reverse tunnel carrying the guest's
//! loopback proxy port to the host-side managed core.
//!
//! The host must reach the guest's sshd (Lima's usernet forward on macOS,
//! the hostfwd carve-out on QEMU), and the wire back is a plain `ssh -R`
//! from the host: the guest dials `127.0.0.1:<port>` and lands on the
//! core's loopback listener. Everything else in the guest is firewalled
//! off (see the provision script), making this tunnel the only wire out.

#![allow(unsafe_code)] // libc::kill orphan reaping — audited, pgrep-matched pids

use crate::pidfile;
use crate::vm;
use std::process::{Command, Stdio};

/// Brings the tunnel up for a running instance (idempotent): a pid file
/// proving a live ssh (start time included, FINDING-021) → reuse; otherwise
/// spawn a fresh `ssh -R`.
pub fn ensure(profile: &str, instance: &str, guest_port: u16) -> Result<(), String> {
    ensure_named(profile, instance, guest_port, "tunnel")
}

/// Same forward, its own pid file — the guest gate bridge (plugin calls)
/// shares the ssh -R discipline but must be tracked beside the proxy
/// wire, not under it.
pub fn ensure_named(
    profile: &str,
    instance: &str,
    guest_port: u16,
    tag: &str,
) -> Result<(), String> {
    let pid_file = pidfile::proxy_pid_file(profile, &format!("{tag}.pid"));
    if pidfile::alive(&pid_file) {
        return Ok(());
    }
    // F-022: ssh in as the generated guest identity, never the host user
    // name a backend would mirror by default. The ssh coordinates (port,
    // key, pinned host key, user) come from the backend.
    let target = vm::ssh_target(profile, instance)?;
    let mut cmd = Command::new("ssh");
    vm::apply_ssh_options(&mut cmd, &target)?;
    let child = cmd
        .arg("-o")
        .arg("StrictHostKeyChecking=yes")
        .arg("-o")
        .arg("ExitOnForwardFailure=yes")
        .arg("-N")
        .arg("-R")
        .arg(format!("{guest_port}:127.0.0.1:{guest_port}"))
        .arg("127.0.0.1")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("cannot spawn ssh tunnel: {e}"))?;
    pidfile::write(&pid_file, child.id() as i32)?;
    // Give the forward a moment to bind before callers probe it.
    std::thread::sleep(std::time::Duration::from_millis(500));
    // F-027: an ssh that died inside the settle window (ExitOnForward-
    // Failure against a still-bound forward, a failed auth) must not read
    // as established — the zombie-aware liveness check makes the next
    // watchdog tick respawn instead of short-circuiting on a corpse.
    if !pidfile::alive(&pid_file) {
        return Err("tunnel ssh exited immediately".to_owned());
    }
    Ok(())
}

/// Tears the tunnel down (VM stop companion). Never signals a process the
/// pid file cannot prove is ours (start time included, FINDING-021).
pub fn stop(profile: &str) -> Result<(), String> {
    stop_named(profile, "tunnel")
}

/// Stops the wire's tunnel outright, for the wire's own repair (F-159):
/// the process the pid file proves is ours is SIGKILLed and the file
/// goes, so the tunnel is gone before the watchdog's next tick raises
/// it again — a new `ssh -R` cannot bind the guest's port while the old
/// tunnel is still there to hold it, and a tunnel that is wedged enough
/// to need this repair may not be in a state to honour a SIGTERM.
/// Nothing is waited on here: on the real machine (2026-12-15) a tunnel
/// killed this way was released by the guest at once and raised again
/// within three seconds. It is reaped all the same, on a thread of its
/// own — this daemon spawned it and holds no handle, so nobody else would
/// (F-169). As with [`stop`], a stale or forged file never signals a
/// victim (FINDING-021).
pub fn stop_now(profile: &str) {
    let pid_file = pidfile::proxy_pid_file(profile, "tunnel.pid");
    if let Some(entry) = pidfile::signal(&pid_file, libc::SIGKILL) {
        pidfile::reap_later(entry);
    }
    let _ = std::fs::remove_file(pid_file);
}

/// Stops one named forward (e.g. the guest gate bridge) without touching the
/// proxy wire's pid file. The ssh is this process's own child with no handle
/// kept, so it is reaped here too (F-169).
pub fn stop_named(profile: &str, tag: &str) -> Result<(), String> {
    let pid_file = pidfile::proxy_pid_file(profile, &format!("{tag}.pid"));
    if let Some(entry) = pidfile::signal(&pid_file, libc::SIGTERM) {
        pidfile::reap_later(entry);
    }
    let _ = std::fs::remove_file(&pid_file);
    Ok(())
}

/// Kills `ssh -R` forwards for `instance` that no pid file owns (F-026:
/// "closed = wire down" must not depend on one file's survival — a pid
/// write that failed, or a deleted file, would leave an orphan serving the
/// guest forever). The match needs BOTH the instance's HostKeyAlias AND
/// the reverse-forward spec: the alias alone also appears in every
/// interactive `shell` ssh client (learned on the live machine — sessions
/// died mid-command until the sweep was narrowed), while `-R
/// <port>:127.0.0.1:<port>` is ours alone. The pid the file owns is spared.
pub fn reap_orphans(profile: &str, instance: &str, port: u16) {
    let alias = vm::host_key_alias(instance);
    let Ok(out) = Command::new("pgrep")
        .arg("-f")
        .arg(format!("HostKeyAlias={alias}.*-R {port}:127.0.0.1:{port}"))
        .output()
    else {
        return;
    };
    let pid_file = pidfile::proxy_pid_file(profile, "tunnel.pid");
    for pid in String::from_utf8_lossy(&out.stdout).split_whitespace() {
        if let Ok(pid) = pid.parse::<i32>() {
            // Re-read before every kill (F-027): an ensure() may have
            // claimed this pid between the pgrep snapshot and now, and the
            // snapshot's owned value would have us shoot our own fresh
            // tunnel in that race window.
            let owned = pidfile::load(&pid_file)
                .map(|entry| entry.pid)
                .unwrap_or(-1);
            if pid != owned && pid > 1 {
                unsafe { libc::kill(pid, libc::SIGTERM) };
                // Reaped if it turns out to be a child of ours (F-175): the
                // reaper stops at once for any process that is not.
                pidfile::reap_later(pidfile::Entry {
                    pid,
                    started: String::new(),
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// F-026 regression: an orphan carrying the instance signature dies, a
    /// process the pid file owns survives. `tail -f /dev/null <signature>`
    /// keeps the signature visible in its command line the way ssh -o
    /// args do, without needing a real forward.
    #[test]
    fn reap_kills_orphans_but_not_the_owned_tunnel() {
        let profile = std::env::temp_dir()
            .join(format!("creance-tun-{}", crate::token()[..10].to_owned()))
            .to_string_lossy()
            .into_owned();
        std::fs::create_dir_all(crate::proxy_dir(&profile)).unwrap();
        let instance = format!("test-inst-{}", crate::token()[..6].to_owned());
        let port: u16 = 18765;
        let alias = vm::host_key_alias(&instance);
        let signature = format!("HostKeyAlias={alias} -N -R {port}:127.0.0.1:{port}");

        let mut owned = KillOnDrop(Some(
            Command::new("tail")
                .args(["-f", "/dev/null", &signature])
                .spawn()
                .unwrap(),
        ));
        pidfile::write(
            &pidfile::proxy_pid_file(&profile, "tunnel.pid"),
            owned.0.as_ref().unwrap().id() as i32,
        )
        .unwrap();
        let mut orphan = Command::new("tail")
            .args(["-f", "/dev/null", &signature])
            .spawn()
            .unwrap();
        let orphan_pid = orphan.id() as i32;
        // The interactive-shell shape: alias without the reverse-forward
        // spec. It must never match the sweep.
        let mut shell_client = KillOnDrop(Some(
            Command::new("tail")
                .args(["-f", "/dev/null", &format!("HostKeyAlias={alias}")])
                .spawn()
                .unwrap(),
        ));

        reap_orphans(&profile, &instance, port);
        // The sweep reaps an orphan that turns out to be its own child
        // (F-175), so whichever of the two of us gets there first has the
        // status: the orphan's death is read off the pid, never off a handle.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        while pidfile::process_alive(orphan_pid) && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let orphan_dead = !pidfile::process_alive(orphan_pid);
        let owned_alive = owned.0.as_mut().unwrap().try_wait().unwrap().is_none();
        let shell_alive = shell_client
            .0
            .as_mut()
            .unwrap()
            .try_wait()
            .unwrap()
            .is_none();
        let _ = orphan.kill();
        let _ = orphan.wait();
        assert!(orphan_dead, "orphan must be reaped");
        assert!(owned_alive, "the owned tunnel must survive the sweep");
        assert!(shell_alive, "a shell-shaped client must never be reaped");
        std::fs::remove_dir_all(&profile).unwrap();
    }

    /// A process that is killed, come what may, when the test ends — a
    /// stand-in left alive by a failed assertion would outlive the test and
    /// keep the test runner's pipes open.
    struct KillOnDrop(Option<std::process::Child>);

    impl Drop for KillOnDrop {
        fn drop(&mut self) {
            if let Some(mut child) = self.0.take() {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
    }

    fn running(child: &mut KillOnDrop) -> bool {
        child
            .0
            .as_mut()
            .map(|c| c.try_wait().unwrap().is_none())
            .unwrap_or(false)
    }

    /// A stand-in nobody holds a handle to — the way `ensure` leaves the
    /// real tunnel. Nothing in this process can ever reap it except the
    /// reaper under test.
    fn unwatched(command: &str) -> i32 {
        let child = Command::new("sh")
            .args(["-c", command])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let pid = child.id() as i32;
        drop(child);
        std::thread::sleep(std::time::Duration::from_millis(200));
        pid
    }

    /// Waits until no process of that pid answers `kill(pid, 0)` any more.
    fn gone(pid: i32) -> bool {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while pidfile::process_alive(pid) && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        !pidfile::process_alive(pid)
    }

    #[test]
    fn stop_now_ends_even_a_tunnel_that_ignores_a_polite_signal() {
        // F-159: the wire's repair raises the tunnel again, and a new `ssh
        // -R` cannot bind while the old tunnel holds the guest's port. A
        // tunnel wedged enough to need the repair may not honour a SIGTERM
        // — the one here has it ignored, as an ignored disposition survives
        // exec — and is killed instead. Only the process the pid file
        // proves is ours.
        let profile = std::env::temp_dir()
            .join(format!("creance-tun-{}", crate::token()[..10].to_owned()))
            .to_string_lossy()
            .into_owned();
        std::fs::create_dir_all(crate::proxy_dir(&profile)).unwrap();
        let wedged = Command::new("sh")
            .args(["-c", "trap '' TERM; exec tail -f /dev/null"])
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let mut tunnel = KillOnDrop(Some(wedged));
        std::thread::sleep(std::time::Duration::from_millis(200));
        let pid = tunnel.0.as_ref().unwrap().id() as i32;
        let pid_file = pidfile::proxy_pid_file(&profile, "tunnel.pid");
        pidfile::write(&pid_file, pid).unwrap();
        // The polite stop leaves it standing.
        pidfile::stop(&pid_file);
        std::thread::sleep(std::time::Duration::from_millis(300));
        assert!(running(&mut tunnel), "the tunnel took the polite stop");

        // A file naming a process that is not the one it recorded gets
        // nothing killed.
        let mut bystander = KillOnDrop(Some(
            Command::new("tail")
                .args(["-f", "/dev/null"])
                .stdout(Stdio::null())
                .spawn()
                .unwrap(),
        ));
        let forged = pidfile::Entry {
            pid: bystander.0.as_ref().unwrap().id() as i32,
            started: pidfile::process_start_token(pid),
        };
        std::fs::write(&pid_file, serde_json::to_vec(&forged).unwrap()).unwrap();
        stop_now(&profile);
        std::thread::sleep(std::time::Duration::from_millis(200));
        assert!(running(&mut tunnel), "killed without a proof");
        assert!(
            running(&mut bystander),
            "a forged file got a bystander killed"
        );

        // The real record: gone, and the file with it. The handle is let
        // go first — nobody may compete with the reaper for the exit
        // status — so "gone" is read off the pid itself.
        pidfile::write(&pid_file, pid).unwrap();
        drop(tunnel.0.take());
        stop_now(&profile);
        assert!(
            gone(pid),
            "the tunnel outlived stop_now, or was left behind as a zombie"
        );
        assert!(
            !std::path::Path::new(&pid_file).exists(),
            "the pid file stayed behind"
        );
        // Nothing to stop any more: a second call is harmless.
        stop_now(&profile);
        assert!(running(&mut bystander));
        std::fs::remove_dir_all(&profile).unwrap();
    }

    #[test]
    fn a_tunnel_that_was_stopped_is_reaped_not_left_as_a_zombie() {
        // F-169: the gate daemon spawns the tunnel's ssh and keeps no
        // handle, so a tunnel it stops — outright for the wire's repair,
        // politely when the gate closes — stayed under it as a zombie
        // until the daemon left, and `kill -0` on that pid kept answering
        // (the real-machine log of 2026-12-15 has a line that fell for
        // it). What is watched here is the pid alone.
        let profile = std::env::temp_dir()
            .join(format!("creance-tun-{}", crate::token()[..10].to_owned()))
            .to_string_lossy()
            .into_owned();
        std::fs::create_dir_all(crate::proxy_dir(&profile)).unwrap();

        // First that the reading is honest: a child this process killed
        // and never waited for does keep answering `kill -0` — that is
        // what a zombie is — until something reaps it.
        let zombie = unwatched("exec tail -f /dev/null");
        unsafe {
            libc::kill(zombie, libc::SIGKILL);
        }
        std::thread::sleep(std::time::Duration::from_millis(300));
        assert!(
            pidfile::process_alive(zombie),
            "the test cannot see a zombie, so it could not miss one"
        );
        pidfile::reap_later(pidfile::Entry {
            pid: zombie,
            started: pidfile::process_start_token(zombie),
        });
        assert!(gone(zombie), "a reaped child still answers kill(pid, 0)");

        // Outright: the wire's own repair.
        let outright = unwatched("exec tail -f /dev/null");
        let pid_file = pidfile::proxy_pid_file(&profile, "tunnel.pid");
        pidfile::write(&pid_file, outright).unwrap();
        stop_now(&profile);
        assert!(gone(outright), "stop_now left a zombie behind");
        assert!(!std::path::Path::new(&pid_file).exists());

        // Politely: the stop that follows every gate close.
        let polite = unwatched("exec tail -f /dev/null");
        pidfile::write(&pid_file, polite).unwrap();
        stop_named(&profile, "tunnel").unwrap();
        assert!(gone(polite), "the polite stop left a zombie behind");
        assert!(!std::path::Path::new(&pid_file).exists());

        // A file that names a process already gone signals nothing and
        // reaps nothing that is not its own.
        pidfile::write(&pid_file, i32::MAX - 1).unwrap();
        stop_now(&profile);
        assert!(!std::path::Path::new(&pid_file).exists());
        std::fs::remove_dir_all(&profile).unwrap();
    }
}
