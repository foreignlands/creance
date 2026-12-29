//! The cloud-init NoCloud seed: a vFAT volume labelled `CIDATA` carrying
//! `user-data` and `meta-data`.
//!
//! NoCloud accepts a FAT or iso9660 volume by label on any block device
//! (`DataSourceNoCloud`), so the seed ships as a small raw disk on virtio-blk
//! — built entirely in Rust, no genisoimage/xorriso on the host.

use std::fs::{File, OpenOptions};
use std::io::{Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

/// The volume label cloud-init looks for (11 bytes, space padded).
const LABEL: &[u8; 11] = b"CIDATA     ";

/// Space for the two documents and file system metadata, excluding archives.
const SEED_BYTES: u64 = 8 << 20;

/// Only the three compiled-in objects may cross from the host. Keep the same
/// open file for copying and verify the copied bytes again before guest use.
fn verified(path: &Path, pin: &str) -> Result<Option<File>, String> {
    use sha2::{Digest, Sha256};
    use std::os::unix::fs::OpenOptionsExt;
    let mut file = match OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
    {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("无法读取首启组件 {}: {e}", path.display())),
        Ok(f) => f,
    };
    let meta = file.metadata().map_err(|e| e.to_string())?;
    if !meta.is_file() || meta.len() > 256 << 20 {
        return Err("首启组件须为不超过 256 MiB 的普通文件".into());
    }
    let mut digest = Sha256::new();
    std::io::copy(&mut file, &mut digest).map_err(|e| e.to_string())?;
    if hex::encode(digest.finalize()) != pin {
        return Err(format!(
            "首启组件摘要不符，已保留原文件，请核对 {}",
            path.display()
        ));
    }
    file.rewind().map_err(|e| e.to_string())?;
    Ok(Some(file))
}

pub(super) fn components(images: &Path) -> Result<Vec<(&'static str, File)>, String> {
    use crate::provision::{CHROME_X64, CORE_X64, MIHOMO_X64, NODE_X64};
    let mut files = Vec::new();
    for pin in [NODE_X64, CHROME_X64, MIHOMO_X64] {
        if let Some(file) = verified(&images.join(pin), pin)? {
            files.push((pin, file));
        }
    }
    // Ubuntu packages ship the very same upstream Linux binary. A custom
    // or differently versioned host executable must never enter the guest.
    if !files.iter().any(|(pin, _)| *pin == MIHOMO_X64)
        && let Ok(exe) = std::env::current_exe()
        && let Ok(Some(core)) = verified(&exe.with_file_name("mihomo"), CORE_X64)
    {
        files.push((CORE_X64, core));
    }
    Ok(files)
}

/// Builds `<dir>/seed.img` holding the given documents. The file is created
/// fresh every call — a seed is per-instance, per-setup.
pub(super) fn build(
    dir: &Path,
    user_data: &str,
    meta_data: &str,
    files: &mut [(&str, File)],
) -> Result<PathBuf, String> {
    let mut size = SEED_BYTES;
    for (_, file) in files.iter() {
        size += file
            .metadata()
            .map_err(|e| e.to_string())?
            .len()
            .next_multiple_of(1 << 20);
    }
    let path = dir.join("seed.img");
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .open(&path)
        .map_err(|e| format!("cannot create seed image: {e}"))?;

    file.set_len(size)
        .map_err(|e| format!("cannot size seed image: {e}"))?;
    file.seek(SeekFrom::Start(0))
        .map_err(|e| format!("cannot rewind seed image: {e}"))?;
    // fatfs' format_volume only lays the filesystem down; the volume is
    // then reopened to place the documents.
    fatfs::format_volume(
        file.try_clone().map_err(|e| e.to_string())?,
        fatfs::FormatVolumeOptions::new().volume_label(*LABEL),
    )
    .map_err(|e| format!("cannot format seed volume: {e}"))?;
    file.seek(SeekFrom::Start(0))
        .map_err(|e| format!("cannot rewind seed image: {e}"))?;
    let fs = fatfs::FileSystem::new(
        file.try_clone().map_err(|e| e.to_string())?,
        fatfs::FsOptions::new(),
    )
    .map_err(|e| format!("cannot reopen seed volume: {e}"))?;
    {
        let root = fs.root_dir();
        let mut ud = root
            .create_file("user-data")
            .map_err(|e| format!("cannot add user-data to the seed: {e}"))?;
        ud.write_all(user_data.as_bytes())
            .map_err(|e| format!("cannot write user-data into the seed: {e}"))?;
        let mut md = root
            .create_file("meta-data")
            .map_err(|e| format!("cannot add meta-data to the seed: {e}"))?;
        md.write_all(meta_data.as_bytes())
            .map_err(|e| format!("cannot write meta-data into the seed: {e}"))?;
        for (pin, file) in files {
            let mut object = root.create_file(pin).map_err(|e| e.to_string())?;
            std::io::copy(file, &mut object).map_err(|e| format!("写入引导盘失败: {e}"))?;
            object.flush().map_err(|e| e.to_string())?;
        }
    }
    fs.unmount().map_err(|e| e.to_string())?;
    file.flush().map_err(|e| e.to_string())?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seed_carries_both_documents_with_the_cidata_label() {
        let dir =
            std::env::temp_dir().join(format!("creance-seed-{}", crate::token()[..8].to_owned()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = build(
            &dir,
            "#cloud-config\nruncmd: []\n",
            "instance-id: t1\n",
            &mut [],
        )
        .unwrap();
        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(bytes.len() as u64, SEED_BYTES);
        // At this size the volume is FAT12/16 — the boot-sector label sits
        // at 0x2B. (A FAT32 volume would carry it at 0x47.)
        assert_eq!(&bytes[0x2b..0x36], b"CIDATA     ");
        // Both documents are in the data region, in creation order.
        let hay = String::from_utf8_lossy(&bytes);
        let ud = hay.find("#cloud-config").expect("user-data present");
        let md = hay.find("instance-id: t1").expect("meta-data present");
        assert!(ud < md, "user-data is written first");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn cache_is_bounded_to_regular_pinned_objects_and_survives_seed_reload() {
        use sha2::{Digest, Sha256};
        let dir = std::env::temp_dir().join(format!("creance-seed-{}", crate::token()));
        std::fs::create_dir(&dir).unwrap();
        let bytes = b"pinned test archive";
        let pin = hex::encode(Sha256::digest(bytes));
        let source = dir.join(&pin);
        std::fs::write(&source, b"corrupted file").unwrap();
        assert!(verified(&source, &pin).is_err());
        std::fs::write(&source, bytes).unwrap();
        let link = dir.join("link");
        std::os::unix::fs::symlink(&source, &link).unwrap();
        assert!(verified(&link, &pin).is_err());
        assert!(verified(&dir.join("missing"), &pin).unwrap().is_none());
        let file = verified(&source, &pin).unwrap().unwrap();
        let img = build(&dir, "user", "meta", &mut [(&pin, file)]).unwrap();
        let fs = fatfs::FileSystem::new(std::fs::File::open(img).unwrap(), fatfs::FsOptions::new())
            .unwrap();
        let mut got = Vec::new();
        std::io::Read::read_to_end(&mut fs.root_dir().open_file(&pin).unwrap(), &mut got).unwrap();
        assert_eq!(got, bytes);
        drop(fs);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
