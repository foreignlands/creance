//! Local approval records shared by sensitive CLI operations and plugins.
//! Keep the existing action key and decimal Unix expiry. A lookup only
//! inspects its own record. Expiry never authorizes a directory sweep.

use rustix::fs::{self, AtFlags, Mode, OFlags, RenameFlags};
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{self, Read, Write};
use std::os::unix::fs::MetadataExt;
use std::time::{SystemTime, UNIX_EPOCH};

const TTL: u64 = 600;
const DIRECTORY: &str = ".approvals";

fn key(action: &str) -> String {
    hex::encode(&Sha256::digest(action.as_bytes())[..8])
}

fn now() -> io::Result<u64> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .map_err(io::Error::other)
}

fn invalid() -> io::Error {
    io::Error::other("无法核实审批目录或批条，请保留原件并检查文件、权限和系统时间。")
}

fn directory(profile: &str, create: bool) -> io::Result<File> {
    let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let root = File::from(fs::open(profile, flags, Mode::empty())?);
    let meta = root.metadata()?;
    if meta.uid() != crate::private::current_uid() || meta.mode() & 0o022 != 0 {
        return Err(invalid());
    }
    if create {
        match fs::mkdirat(&root, DIRECTORY, Mode::RWXU) {
            Ok(()) | Err(rustix::io::Errno::EXIST) => {}
            Err(e) => return Err(e.into()),
        }
    }
    let dir = File::from(fs::openat(&root, DIRECTORY, flags, Mode::empty())?);
    let meta = dir.metadata()?;
    if meta.uid() != crate::private::current_uid() || meta.mode() & 0o7777 != 0o700 {
        return Err(invalid());
    }
    Ok(dir)
}

/// Check that the path still points to the private file held by this reader.
fn same_record(dir: &File, name: &str, file: &File) -> io::Result<bool> {
    let opened = fs::fstat(file)?;
    let named = fs::statat(dir, name, AtFlags::SYMLINK_NOFOLLOW)?;
    Ok(named.st_dev == opened.st_dev
        && named.st_ino == opened.st_ino
        && named.st_uid == crate::private::current_uid()
        && named.st_nlink == 1
        && named.st_mode & 0o7777 == 0o600)
}

fn expiry(dir: &File, name: &str) -> io::Result<u64> {
    let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
    let file = File::from(fs::openat(dir, name, flags, Mode::empty())?);
    let meta = file.metadata()?;
    if !meta.is_file() || !same_record(dir, name, &file)? {
        return Err(invalid());
    }
    // u64 decimal is at most 20 bytes. Reject extra characters, including
    // whitespace, signs and leading zeroes absent from the historical writer.
    let mut bytes = Vec::new();
    (&file).take(21).read_to_end(&mut bytes)?;
    let text = std::str::from_utf8(&bytes).map_err(|_| invalid())?;
    let end = text.parse::<u64>().map_err(|_| invalid())?;
    // An overlong record must not become valid by simply waiting. Allow a
    // second for filesystem timestamp rounding only on the mtime bound.
    let written = u64::try_from(meta.mtime()).map_err(|_| invalid())?;
    if end.to_string() != text
        || end < TTL
        || end > now()?.saturating_add(TTL)
        || end > written.saturating_add(TTL + 1)
        || !same_record(dir, name, &file)?
    {
        return Err(invalid());
    }
    Ok(end)
}

/// Check only this profile and action. The caller enforces channel policy.
pub fn valid(profile: &str, action: &str) -> bool {
    directory(profile, false)
        .and_then(|dir| expiry(&dir, &key(action)))
        .is_ok_and(|end| now().is_ok_and(|t| t < end))
}

/// Called only after the user has approved this action. Replace a known
/// record atomically or publish exclusively when no grant exists.
pub fn issue(profile: &str, action: &str) -> io::Result<()> {
    let dir = directory(profile, true)?;
    let name = key(action);
    let end = now()?.checked_add(TTL).ok_or_else(invalid)?;
    let temp = format!(".grant-{}", crate::token());
    let mut file = File::from(fs::openat(
        &dir,
        &temp,
        OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::CLOEXEC,
        Mode::RUSR | Mode::WUSR,
    )?);
    let mut publish = || -> io::Result<()> {
        file.write_all(end.to_string().as_bytes())?;
        file.sync_all()?;
        if !same_record(&dir, &temp, &file)? {
            return Err(invalid());
        }
        match expiry(&dir, &name) {
            Ok(_) => fs::renameat(&dir, &temp, &dir, &name)?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                fs::renameat_with(&dir, &temp, &dir, &name, RenameFlags::NOREPLACE)?;
            }
            Err(e) => return Err(e),
        }
        Ok(())
    };
    let result = publish();
    if result.is_err() && same_record(&dir, &temp, &file).unwrap_or(false) {
        let _ = fs::unlinkat(&dir, &temp, AtFlags::empty());
    }
    result
}
