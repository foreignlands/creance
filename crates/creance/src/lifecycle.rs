//! Cross-process lifecycle exclusion for setup/up/stop.
//!
//! serve already deduplicates in-flight jobs inside one process, but the CLI
//! and any number of serve processes can still act on the same profile at the
//! same time. The authoritative boundary therefore lives in the command layer
//! itself: every lifecycle mutation first takes the profile's OS file lock.
//! The lock is held for the whole command, including the minutes-long async
//! setup/up worker. It is released automatically if the process dies.

use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;

#[derive(Debug)]
pub struct LifecycleGuard {
    file: std::fs::File,
}

impl Drop for LifecycleGuard {
    fn drop(&mut self) {
        let _ = fs4::FileExt::unlock(&self.file);
    }
}

/// Acquires the exclusive lifecycle lock for `profile`. `operation` is only
/// diagnostic metadata; the OS lock itself is the synchronization primitive.
pub fn acquire(profile: &str, operation: &str) -> Result<LifecycleGuard, String> {
    let state = creance_vm::vm::state_dir(profile);
    creance_vm::private::ensure_private_dir(&state)
        .map_err(|e| format!("cannot create lifecycle state: {e}"))?;
    let path = creance_vm::paths::join(&state, "lifecycle.lock");
    let mut file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .mode(0o600)
        .truncate(false)
        .open(&path)
        .map_err(|e| format!("cannot open lifecycle lock {path}: {e}"))?;
    fs4::FileExt::try_lock(&file).map_err(|e| match e {
        fs4::TryLockError::WouldBlock => {
            format!("另一个 creance 进程正在创建、启动或停止这个环境；等待完成后再试（{path}）")
        }
        fs4::TryLockError::Error(e) => format!("cannot lock lifecycle state {path}: {e}"),
    })?;
    // Metadata is advisory only. Readers must never use it to decide whether
    // a stale lock is safe to break; flock/fcntl death semantics do that.
    let _ = file.set_len(0);
    let _ = writeln!(file, "pid={} operation={operation}", std::process::id());
    Ok(LifecycleGuard { file })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn second_open_file_description_cannot_take_held_lock() {
        let root = std::env::temp_dir().join(format!(
            "creance-lifecycle-test-{}-{}",
            std::process::id(),
            creance_vm::token()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let profile = root.to_string_lossy().into_owned();
        let first = acquire(&profile, "setup").unwrap();
        let err = acquire(&profile, "up").unwrap_err();
        assert!(err.contains("另一个 creance 进程"), "{err}");
        drop(first);
        acquire(&profile, "up").unwrap();
        std::fs::remove_dir_all(root).unwrap();
    }
}
