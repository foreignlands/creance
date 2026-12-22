//! Base image acquisition and per-instance overlay disks.
//!
//! The Ubuntu LTS cloud image (qcow2) is downloaded once per profile into
//! `state/images/`, verified against cloud-images.ubuntu.com's SHA256SUMS,
//! and every instance boots a thin qcow2 overlay of it — reset = rebuild
//! the overlay, the cache stays.

use crate::provision::UBUNTU_RELEASE;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

/// `https://cloud-images.ubuntu.com/releases/<rel>/release/` — the same
/// source the Lima build points at.
fn release_dir() -> String {
    format!("https://cloud-images.ubuntu.com/releases/{UBUNTU_RELEASE}/release")
}

fn image_name(arch: &str) -> String {
    format!("ubuntu-{UBUNTU_RELEASE}-server-cloudimg-{arch}.img")
}

pub fn base_image_path(state: &str, arch: &str) -> String {
    paths_join(state, &format!("images/{}", image_name(arch)))
}

pub fn overlay_path(instance_dir: &str) -> String {
    paths_join(instance_dir, "disk.qcow2")
}

fn paths_join(a: &str, b: &str) -> String {
    Path::new(a).join(b).to_string_lossy().into_owned()
}

/// The cached base image, downloaded and hash-verified on first use.
pub fn ensure_base_image(state: &str) -> Result<PathBuf, String> {
    let arch = super::ARCH;
    let final_path = PathBuf::from(base_image_path(state, arch));
    if final_path.is_file() {
        return Ok(final_path);
    }
    let dir = state_images_dir(state);
    std::fs::create_dir_all(&dir).map_err(|e| format!("cannot create image cache: {e}"))?;

    let name = image_name(arch);
    let base_url = release_dir();
    println!("downloading {name} (first setup only, ~600 MB)…");
    let tmp = dir.join(format!("{name}.part"));
    fetch(&format!("{base_url}/{name}"), &tmp)?;

    // Verify the bytes against the release's checksum file before they
    // may become a boot disk. Honest scope (F-061): SHA256SUMS rides the
    // SAME TLS channel as the image and carries no signature — this
    // catches corruption and stale mirrors, not a network attacker who
    // controls both files. It is not "signed by construction"; raising
    // the trust root to Ubuntu's release GPG key is the Ubuntu-side
    // follow-up (see harness/state/STATE-r13.md, F-061).
    let sums_tmp = dir.join("SHA256SUMS.part");
    fetch(&format!("{base_url}/SHA256SUMS"), &sums_tmp)?;
    let sums = std::fs::read_to_string(&sums_tmp).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(&sums_tmp);
    let expected = parse_sum(&sums, &name)
        .ok_or_else(|| format!("{name} missing from SHA256SUMS — refusing unverified image"))?;
    let got = sha256_file(&tmp)?;
    if got != expected {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!(
            "镜像校验失败（期望 {expected}，得到 {got}）；已丢弃下载，请重试"
        ));
    }
    let final_tmp = dir.join(format!("{name}.final"));
    std::fs::rename(&tmp, &final_tmp).map_err(|e| e.to_string())?;
    std::fs::rename(&final_tmp, &final_path).map_err(|e| e.to_string())?;
    Ok(final_path)
}

fn state_images_dir(state: &str) -> PathBuf {
    Path::new(state).join("images")
}

fn parse_sum(sums: &str, name: &str) -> Option<String> {
    for line in sums.lines() {
        let mut fields = line.split_whitespace();
        let hash = fields.next()?;
        // cloud-images sums use GNU binary-mode spelling: `<hash> *<file>`.
        let file = fields.next()?.trim_start_matches('*');
        if file == name {
            return Some(hash.to_lowercase());
        }
    }
    None
}

fn sha256_file(path: &Path) -> Result<String, String> {
    // Streamed in chunks: the base image is ~600 MB and a whole-file read
    // would copy it all into RAM just to hash it.
    use std::io::Read;
    let mut file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 8 << 20];
    loop {
        let n = file.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

/// One https fetch via curl, into `dst`, with the cage environment hygiene
/// (no inherited proxies: a fallback proxy is a fallback egress).
fn fetch(url: &str, dst: &Path) -> Result<(), String> {
    let mut cmd = std::process::Command::new("curl");
    crate::vm::strip_env(&mut cmd);
    let status = cmd
        .args([
            "-fsSL",
            "--retry",
            "3",
            "--connect-timeout",
            "20",
            "--max-time",
            "1800",
            "-o",
        ])
        .arg(dst)
        .arg(url)
        .status()
        .map_err(|e| format!("无法运行 curl（镜像下载需要它）：{e}"))?;
    if !status.success() {
        let _ = std::fs::remove_file(dst);
        return Err(format!("下载失败：{url}"));
    }
    Ok(())
}

/// A thin overlay of the verified base — the instance's own boot disk.
pub fn create_overlay(base: &str, dst: &str, disk_gib: u32) -> Result<(), String> {
    let disk = Path::new(dst);
    super::require_unused_path(disk)?;
    let dir = disk
        .parent()
        .and_then(Path::to_str)
        .ok_or("覆盖盘路径无效")?;
    // Only give qemu-img a private staging file. Unlike rename, hard_link
    // cannot replace a destination created while qemu-img was running.
    let (_file, staged) = crate::private::create_private_temp(dir, "qcow2")
        .map_err(|e| format!("无法创建覆盖盘临时文件：{e}"))?;
    let result = build_overlay(base, &staged, disk_gib).and_then(|()| {
        std::fs::hard_link(&staged, disk).map_err(|e| format!("无法保存覆盖盘：{e}"))
    });
    let _ = std::fs::remove_file(&staged);
    result
}

fn build_overlay(base: &str, staged: &str, disk_gib: u32) -> Result<(), String> {
    let out = std::process::Command::new("qemu-img")
        .args([
            "create",
            "-f",
            "qcow2",
            "-o",
            &format!("backing_file={base},backing_fmt=qcow2"),
            staged,
            &format!("{disk_gib}G"),
        ])
        .output()
        .map_err(|e| format!("无法运行 qemu-img：{e}"))?;
    if !out.status.success() {
        return Err(format!(
            "qcow2 覆盖盘创建失败：{}",
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    Ok(())
}

/// Both disks move between directories. A relative backing path (or a
/// foreign base) would no longer be trustworthy after the move.
pub fn verify_backing(disk: &Path, base: &Path) -> Result<u64, String> {
    let invalid = "无法核实覆盖盘格式和原基础镜像路径，拒绝切换。";
    let info = std::process::Command::new("qemu-img")
        .args(["info", "-f", "qcow2", "--output=json"])
        .arg(disk)
        .output()
        .map_err(|_| invalid)?;
    let value: serde_json::Value = serde_json::from_slice(&info.stdout).map_err(|_| invalid)?;
    if !info.status.success()
        || value["format"] != "qcow2"
        || value["backing-filename"].as_str().map(Path::new) != Some(base)
        || !base.is_absolute()
    {
        return Err(invalid.into());
    }
    value["virtual-size"].as_u64().ok_or_else(|| invalid.into())
}

/// Validate the inactive candidate before publishing it. No repair mode.
pub fn verify_overlay(disk: &Path, base: &Path, disk_gib: u32) -> Result<(), String> {
    if verify_backing(disk, base)? != u64::from(disk_gib) << 30 {
        return Err("新覆盖盘容量不符，拒绝切换。".into());
    }
    let checked = std::process::Command::new("qemu-img")
        .args(["check", "-q", "-f", "qcow2"])
        .arg(disk)
        .output()
        .map_err(|_| "无法检查新覆盖盘。")?;
    if !checked.status.success() {
        return Err("新覆盖盘一致性检查失败，拒绝切换。".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::qemu::tests::with_fake_tools;

    #[test]
    fn create_only_overlay_preserves_existing_files_and_links() {
        with_fake_tools(|root| {
            use std::fs;
            let disk = root.join("disk.qcow2");
            fs::write(&disk, b"existing").unwrap();
            assert!(create_overlay("base", disk.to_str().unwrap(), 24).is_err());
            assert_eq!(fs::read(&disk).unwrap(), b"existing");
            let link = root.join("dangling");
            std::os::unix::fs::symlink("absent", &link).unwrap();
            assert!(create_overlay("base", link.to_str().unwrap(), 24).is_err());
            assert_eq!(fs::read_link(link).unwrap(), Path::new("absent"));
        });
    }

    #[test]
    fn create_only_overlay_never_replaces_a_concurrent_disk() {
        with_fake_tools(|root| {
            let disk = root.join("disk.qcow2");
            // The stand-in creates the destination while writing the image.
            assert!(create_overlay("racing", disk.to_str().unwrap(), 24).is_err());
            assert_eq!(std::fs::read(disk).unwrap(), b"concurrent");
        });
    }

    #[test]
    fn create_only_overlay_publishes_only_completed_images() {
        with_fake_tools(|root| {
            let dir = root.join("empty");
            std::fs::create_dir(&dir).unwrap();
            let disk = dir.join("disk.qcow2");
            assert!(create_overlay("failed", disk.to_str().unwrap(), 24).is_err());
            assert_eq!(dir.read_dir().unwrap().count(), 0);
            create_overlay("base", disk.to_str().unwrap(), 24).unwrap();
            assert_eq!(std::fs::read(disk).unwrap(), b"new");
            assert_eq!(dir.read_dir().unwrap().count(), 1);
        });
    }

    #[test]
    fn sums_parse_the_release_spelling() {
        // The real file uses GNU binary mode: `<hash> *<name>` (captured
        // from cloud-images.ubuntu.com/releases/24.04/release/SHA256SUMS).
        let sums = "04e8f2461a16a44e78a370284471f29616cdd9baf1893df25807b71f985b6c94 *ubuntu-24.04-server-cloudimg-amd64.img\n\
                    1111111111111111111111111111111111111111111111111111111111111111 ubuntu-24.04-server-cloudimg-arm64.img\n";
        assert_eq!(
            parse_sum(sums, "ubuntu-24.04-server-cloudimg-amd64.img").as_deref(),
            Some("04e8f2461a16a44e78a370284471f29616cdd9baf1893df25807b71f985b6c94")
        );
        // Text-mode (no asterisk) entries parse too.
        assert_eq!(
            parse_sum(sums, "ubuntu-24.04-server-cloudimg-arm64.img").as_deref(),
            Some("1111111111111111111111111111111111111111111111111111111111111111")
        );
        assert_eq!(
            parse_sum(sums, "ubuntu-24.04-server-cloudimg-s390x.img"),
            None
        );
    }

    #[test]
    fn paths_live_under_the_qemu_layout() {
        assert!(
            base_image_path("/state", "amd64")
                .ends_with("state/images/ubuntu-24.04-server-cloudimg-amd64.img")
        );
        assert!(overlay_path("/root/ws-0123abcd").ends_with("ws-0123abcd/disk.qcow2"));
    }
}
