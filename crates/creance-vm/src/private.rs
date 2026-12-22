//! Private host storage: directories and files only the current user may read.
#![allow(unsafe_code)] // libc::getuid for the owner-binding record — audited

use std::fs;
use std::io;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

/// Creates host-only storage and removes inherited access.
pub fn ensure_private_dir(path: &str) -> io::Result<()> {
    fs::create_dir_all(path)?;
    let info = symlink_metadata(path)?;
    if !info.is_dir() {
        return Err(io::Error::other("private storage must be a real directory"));
    }
    set_mode(path, 0o700)
}

/// The owner-binding record name inside a profile directory.
pub const OWNER_FILE: &str = ".owner";

/// Two-layer access control, anti-escalation half: the profile records
/// which uid created it. Written once at init/setup; never overwritten
/// (a rotation must go through the explicit bundle/persona paths).
pub fn record_owner(profile_dir: &str) -> std::io::Result<()> {
    let path = crate::paths::join(profile_dir, OWNER_FILE);
    if Path::new(&path).exists() {
        return Ok(());
    }
    let uid = unsafe { libc::getuid() };
    crate::write_private_atomic(&path, uid.to_string().as_bytes()).map_err(std::io::Error::other)
}

/// The uid the profile is bound to; `None` when no binding exists yet.
pub fn owner_uid(profile_dir: &str) -> Option<u32> {
    let path = crate::paths::join(profile_dir, OWNER_FILE);
    std::fs::read_to_string(&path)
        .ok()
        .and_then(|s| s.trim().parse::<u32>().ok())
}

/// The uid currently running this process.
pub fn current_uid() -> u32 {
    unsafe { libc::getuid() }
}

/// Restricts an existing file or local socket to the current user.
pub fn protect_file(path: &str) -> io::Result<()> {
    set_mode(path, 0o600)
}

/// Rejects non-regular files and access by other local users.
pub fn check_private_file(path: &str) -> io::Result<()> {
    let info = symlink_metadata(path)?;
    if !info.is_file() {
        return Err(io::Error::other("private record must be a regular file"));
    }
    if info.permissions().mode() & 0o077 != 0 {
        return Err(io::Error::other(
            "private record is accessible to other users",
        ));
    }
    Ok(())
}

/// Creates a file in `dir` that only the current user can read, returning its
/// path. The caller publishes it by rename.
pub fn create_private_temp(dir: &str, prefix: &str) -> io::Result<(fs::File, String)> {
    for attempt in 0.. {
        let name = Path::new(dir).join(format!(
            ".{prefix}-{}-{}",
            std::process::id(),
            hex_prefix(attempt as u64 ^ nanos())
        ));
        match fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(&name)
        {
            Ok(f) => return Ok((f, name.to_string_lossy().into_owned())),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    unreachable!()
}

/// Move an existing file or directory without replacing a concurrent entry.
/// In particular, do not fall back to copy/delete across mount points.
pub fn move_new(from: &Path, to: &Path) -> io::Result<()> {
    rustix::fs::renameat_with(
        rustix::fs::CWD,
        from,
        rustix::fs::CWD,
        to,
        rustix::fs::RenameFlags::NOREPLACE,
    )
    .map_err(io::Error::from)
}

/// Populate and verify a new private directory before it becomes visible
/// at `target`. Even an empty existing destination is never replaced.
pub fn publish_new_dir(
    target: &Path,
    populate: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<(), String> {
    let path = staging_path(target)?;
    fs::DirBuilder::new()
        .mode(0o700)
        .create(&path)
        .map_err(|e| e.to_string())?;
    let handle = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
        .open(&path)
        .map_err(|e| {
            let _ = fs::remove_dir(&path);
            e.to_string()
        })?;
    let stage = Stage::created(path, handle);
    populate(&stage.path)?;
    stage.publish(target)
}

/// Publish all bytes as a private file in an existing parent directory.
/// Unlike `write_private_atomic`, this never updates an existing file.
pub fn write_new_file(target: &Path, bytes: &[u8]) -> Result<(), String> {
    use std::io::Write;
    write_new_file_with(target, |file| file.write_all(bytes))
}

fn write_new_file_with(
    target: &Path,
    write: impl FnOnce(&mut fs::File) -> io::Result<()>,
) -> Result<(), String> {
    let path = staging_path(target)?;
    let file = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(&path)
        .map_err(|e| e.to_string())?;
    let mut stage = Stage::created(path, file);
    write(&mut stage.handle)
        .and_then(|()| stage.handle.sync_all())
        .map_err(|e| e.to_string())?;
    stage.publish(target)
}

fn staging_path(target: &Path) -> Result<PathBuf, String> {
    if target.file_name().is_none() {
        return Err("目标名称无效".into());
    }
    // This check only avoids needless staging. The rename must still be
    // exclusive, including when another writer finishes during populate.
    match fs::symlink_metadata(target) {
        Ok(_) => Err("目标已存在，拒绝覆盖".into()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            Ok(target.with_file_name(format!(".creance-{}", crate::token())))
        }
        Err(e) => Err(e.to_string()),
    }
}

struct Stage {
    path: PathBuf,
    // Holding the original inode also prevents immediate inode number reuse.
    handle: fs::File,
    published: bool,
}

impl Stage {
    // Arm cleanup only after exclusive creation succeeded.
    fn created(path: PathBuf, handle: fs::File) -> Self {
        Self {
            path,
            handle,
            published: false,
        }
    }

    fn original(&self) -> Option<fs::Metadata> {
        let owned = self.handle.metadata().ok()?;
        let current = fs::symlink_metadata(&self.path).ok()?;
        (current.dev() == owned.dev() && current.ino() == owned.ino()).then_some(owned)
    }

    fn publish(mut self, target: &Path) -> Result<(), String> {
        if self.original().is_none() {
            return Err("暂存内容已变更，已停止发布".into());
        }
        let parent = target
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let dir = fs::File::open(parent).map_err(|e| e.to_string())?;
        // Both names are relative to the same open parent. No fallback to
        // replacing rename on filesystems without exclusive publication.
        rustix::fs::renameat_with(
            &dir,
            self.path.file_name().ok_or("暂存名称无效")?,
            &dir,
            target.file_name().ok_or("目标名称无效")?,
            rustix::fs::RenameFlags::NOREPLACE,
        )
        .map_err(|e| format!("无法独占发布目标，拒绝覆盖（{e}）"))?;
        self.published = true;
        Ok(())
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        if !self.published
            && let Some(metadata) = self.original()
        {
            if metadata.is_dir() {
                let _ = fs::remove_dir_all(&self.path);
            } else {
                let _ = fs::remove_file(&self.path);
            }
        }
    }
}

fn set_mode(path: &str, mode: u32) -> io::Result<()> {
    fs::set_permissions(path, fs::Permissions::from_mode(mode))
}

fn symlink_metadata(path: &str) -> io::Result<fs::Metadata> {
    fs::symlink_metadata(path)
}

fn hex_prefix(v: u64) -> String {
    format!("{v:08x}")
}

fn nanos() -> u64 {
    // Test-temp names must be unique under parallel execution: subsec
    // nanos alone collide when two tests start in the same instant (an
    // intermittent AlreadyExists on macOS CI) — mix in a counter.
    static COUNT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos() as u64)
        .unwrap_or(0);
    nanos ^ n.rotate_left(20)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Scratch(std::path::PathBuf);

    impl Scratch {
        fn new() -> Self {
            let root = std::env::temp_dir().join(format!("creance-publish-{}", crate::token()));
            fs::create_dir(&root).unwrap();
            Self(root)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn export_never_replaces_an_existing_file() {
        let root = Scratch::new();
        let target = root.0.join("identity.crb");
        fs::write(&target, b"original").unwrap();
        let result = write_new_file(&target, b"replacement");
        assert_eq!(fs::read(&target).unwrap(), b"original");
        assert!(result.is_err());
    }

    #[test]
    fn a_verified_directory_appears_whole_without_changing_parent_mode() {
        let root = Scratch::new();
        fs::set_permissions(&root.0, fs::Permissions::from_mode(0o755)).unwrap();
        let target = root.0.join("profile");
        publish_new_dir(&target, |stage| {
            assert_eq!(stage.parent(), Some(root.0.as_path()));
            assert_eq!(
                stage.metadata().unwrap().permissions().mode() & 0o777,
                0o700
            );
            let file = stage.join("record");
            write_new_file(&file, b"verified")?;
            assert_eq!(fs::read(&file).unwrap(), b"verified");
            assert!(!target.exists());
            Ok(())
        })
        .unwrap();
        let file = target.join("record");
        assert_eq!(fs::read(&file).unwrap(), b"verified");
        assert_eq!(file.metadata().unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(
            root.0.metadata().unwrap().permissions().mode() & 0o777,
            0o755
        );
        assert_eq!(fs::read_dir(&root.0).unwrap().count(), 1);
    }

    #[test]
    fn failed_readback_and_partial_write_leave_no_target_or_temporary_item() {
        let root = Scratch::new();
        let target = root.0.join("profile");
        let result = publish_new_dir(&target, |stage| {
            write_new_file(&stage.join("record"), b"incomplete")?;
            Err("readback failed".into())
        });
        assert_eq!(result.unwrap_err(), "readback failed");
        let result = write_new_file_with(&root.0.join("bundle"), |file| {
            use std::io::Write;
            file.write_all(b"part")?;
            Err(io::Error::other("injected write failure"))
        });
        assert!(result.unwrap_err().contains("injected write failure"));
        assert_eq!(fs::read_dir(&root.0).unwrap().count(), 0);
    }

    #[test]
    fn a_competing_empty_directory_or_file_wins_during_staging() {
        let root = Scratch::new();
        let target = root.0.join("profile");
        let result = publish_new_dir(&target, |stage| {
            write_new_file(&stage.join("record"), b"staged")?;
            fs::create_dir(&target).unwrap();
            Ok(())
        });
        assert!(result.is_err());
        assert_eq!(fs::read_dir(&target).unwrap().count(), 0);
        let bundle = root.0.join("bundle");
        let result = write_new_file_with(&bundle, |file| {
            use std::io::Write;
            file.write_all(b"staged")?;
            fs::write(&bundle, b"winner")
        });
        assert!(result.is_err());
        assert_eq!(fs::read(&bundle).unwrap(), b"winner");
        assert_eq!(fs::read_dir(&root.0).unwrap().count(), 2);
    }

    #[test]
    fn a_dangling_target_or_missing_parent_is_rejected_before_populating() {
        let root = Scratch::new();
        let missing = root.0.join("missing");
        let link = root.0.join("link");
        std::os::unix::fs::symlink(&missing, &link).unwrap();
        for target in [&link, &missing.join("profile")] {
            assert!(publish_new_dir(target, |_| panic!("must not populate")).is_err());
            assert!(write_new_file(target, b"new").is_err());
        }
        assert_eq!(fs::read_link(link).unwrap(), missing);
        assert!(!missing.exists());
        assert_eq!(fs::read_dir(&root.0).unwrap().count(), 1);
    }

    #[test]
    fn a_reused_staging_name_is_neither_published_nor_cleaned_up() {
        let root = Scratch::new();
        let target = root.0.join("profile");
        let mut reused = None;
        let result = publish_new_dir(&target, |stage| {
            fs::remove_dir(stage).unwrap();
            fs::create_dir(stage).unwrap();
            fs::write(stage.join("other"), b"preserve").unwrap();
            reused = Some(stage.to_owned());
            Ok(())
        });
        assert!(result.is_err());
        assert!(!target.exists());
        assert_eq!(
            fs::read(reused.unwrap().join("other")).unwrap(),
            b"preserve"
        );
    }

    #[test]
    fn private_dir_and_file_roundtrip() {
        let dir = std::env::temp_dir().join(format!("cage-test-{}", nanos()));
        let dir_s = dir.to_string_lossy().into_owned();
        ensure_private_dir(&dir_s).unwrap();
        let (mut f, tmp) = create_private_temp(&dir_s, "probe").unwrap();
        use std::io::Write;
        f.write_all(b"x").unwrap();
        drop(f);
        protect_file(&tmp).unwrap();
        check_private_file(&tmp).unwrap();
        assert!(dir_s.starts_with("/tmp") || dir_s.contains("var/folders"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn check_rejects_group_readable() {
        let dir = std::env::temp_dir().join(format!("cage-test-{}", nanos()));
        std::fs::create_dir(&dir).unwrap();
        let file = dir.join("f");
        std::fs::write(&file, b"x").unwrap();
        set_mode(file.to_str().unwrap(), 0o644).unwrap();
        let err = check_private_file(file.to_str().unwrap()).unwrap_err();
        assert!(err.to_string().contains("accessible to other users"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
