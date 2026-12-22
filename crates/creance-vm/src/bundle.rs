//! Identity bundle codec. CRB1 is the existing encrypted envelope.
//! The encrypted manifest is versioned independently. v1 used legacy file
//! names, v2 describes only the allowlisted components of each persona.

use argon2::Argon2;
use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use std::{collections::BTreeMap, fs, path::Path};

pub const MAGIC: &[u8; 4] = b"CRB1";
/// Legacy v1 file names. v2 uses logical components.
pub const FILES: &[&str] = &["guest-profile.json", "config.json", "sources.json"];

fn kdf(password: &str, salt: &[u8; 16]) -> Result<[u8; 32], String> {
    let mut key = [0u8; 32];
    // OWASP argon2id minimums (m=19MiB, t=2, p=1) — a bundle is at-rest
    // cold storage, the honest threat model is offline cracking.
    let params =
        argon2::Params::new(19 * 1024, 2, 1, Some(32)).map_err(|e| format!("kdf 参数异常：{e}"))?;
    Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, params)
        .hash_password_into(password.as_bytes(), salt, &mut key)
        .map_err(|e| format!("kdf 失败：{e}"))?;
    Ok(key)
}

/// Logical v2 components. The format never supplies an output path. Store
/// credentials require an explicit choice, including for every saved persona.
#[derive(Default, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Persona {
    pub config: Option<String>,
    pub guest: Option<String>,
    pub sources: Option<String>,
    pub sources_omitted: bool,
}

#[derive(Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Archive {
    format: String,
    pub version: u32,
    pub current: Persona,
    pub saved: BTreeMap<String, Persona>,
}

pub fn valid_persona_name(name: &str) -> bool {
    (1..=64).contains(&name.len())
        && name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
}

fn allowed_relpath(name: &str) -> bool {
    match name.split('/').collect::<Vec<_>>().as_slice() {
        [file] => FILES.contains(file),
        ["bundles", persona, file] => valid_persona_name(persona) && FILES.contains(file),
        _ => false,
    }
}

fn exists(path: &Path, directory: bool) -> Result<bool, String> {
    match path.symlink_metadata() {
        Ok(m) if (directory && m.is_dir()) || (!directory && m.is_file()) => Ok(true),
        Ok(_) => Err("身份资料包含链接或异常文件类型，已停止".into()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(format!("无法核对身份资料（{e}）")),
    }
}

fn read(path: &Path) -> Result<Option<String>, String> {
    if !exists(path, false)? {
        return Ok(None);
    }
    fs::read_to_string(path)
        .map(Some)
        .map_err(|e| format!("身份文件不可读（{e}）"))
}

fn check_config_name(name: &str) -> Result<(), String> {
    if Path::new(name).file_name().and_then(|s| s.to_str()) != Some(name)
        || matches!(
            name,
            "guest-profile.json"
                | "sources.json"
                | "bundles"
                | "proxy"
                | "state"
                | "environment.json"
                | "workbench.json"
                | ".owner"
        )
    {
        return Err("配置文件名无效或与保留路径冲突".into());
    }
    Ok(())
}

impl Persona {
    fn count(&self) -> usize {
        [&self.config, &self.guest, &self.sources]
            .iter()
            .filter(|v| v.is_some())
            .count()
    }

    fn capture(root: &Path, config_name: &str, include_sources: bool) -> Result<Self, String> {
        check_config_name(config_name)?;
        let proxy = root.join("proxy");
        let current = proxy.join("sources.json");
        let old = root.join("sources.json");
        let has_current = exists(&proxy, true)? && exists(&current, false)?;
        let has_old = exists(&old, false)?;
        let sources = if include_sources {
            let a = read(&current)?;
            let b = read(&old)?;
            if a.is_some() && b.is_some() && a != b {
                return Err(
                    "新旧节点库内容冲突。请先核对 proxy/sources.json 和 sources.json，已停止导出。"
                        .into(),
                );
            }
            a.or(b)
        } else {
            None
        };
        Ok(Self {
            config: read(&root.join(config_name))?,
            guest: read(&root.join(crate::guestprofile::FILENAME))?,
            sources,
            sources_omitted: !include_sources && (has_current || has_old),
        })
    }

    fn write_at(&self, root: &Path, config_name: &str) -> Result<(), String> {
        for (name, value) in [
            (config_name, &self.config),
            (crate::guestprofile::FILENAME, &self.guest),
            ("proxy/sources.json", &self.sources),
        ] {
            if let Some(text) = value {
                let path = root.join(name);
                let path = path.to_str().ok_or("恢复路径不是 UTF-8")?;
                crate::write_private_atomic(path, text.as_bytes())?;
                crate::private::check_private_file(path).map_err(|e| e.to_string())?;
                if fs::read(path).map_err(|e| e.to_string())? != text.as_bytes() {
                    return Err("暂存文件回读不一致".into());
                }
            }
        }
        Ok(())
    }
}

impl Archive {
    pub fn capture(
        root: &Path,
        config_name: &str,
        snapshots: bool,
        include_sources: bool,
    ) -> Result<Self, String> {
        if !exists(root, true)? {
            return Err("找不到配置目录".into());
        }
        let current = Persona::capture(root, config_name, include_sources)?;
        let mut saved = BTreeMap::new();
        let dir = root.join("bundles");
        if snapshots && exists(&dir, true)? {
            for entry in fs::read_dir(dir).map_err(|e| e.to_string())? {
                let entry = entry.map_err(|e| e.to_string())?;
                let kind = entry.file_type().map_err(|e| e.to_string())?;
                if kind.is_file() {
                    continue;
                }
                let name = entry
                    .file_name()
                    .into_string()
                    .map_err(|_| "身份快照名称无效")?;
                if !kind.is_dir() || !valid_persona_name(&name) {
                    return Err("身份快照目录异常，已停止导出".into());
                }
                saved.insert(
                    name,
                    Persona::capture(&entry.path(), "config.json", include_sources)?,
                );
            }
        }
        let result = Self {
            format: "creance-bundle-v2".into(),
            version: 2,
            current,
            saved,
        };
        result.validate()?;
        Ok(result)
    }

    fn validate(&self) -> Result<(), String> {
        if self.current.count() == 0 && self.saved.is_empty() {
            return Err("没有可导出的身份资料，请检查配置和节点库选择".into());
        }
        if self
            .saved
            .iter()
            .any(|(name, p)| !valid_persona_name(name) || p.count() == 0)
            || std::iter::once(&self.current)
                .chain(self.saved.values())
                .any(|p| p.sources_omitted && p.sources.is_some())
        {
            return Err("快照为空或清单不一致".into());
        }
        Ok(())
    }

    pub fn seal(&self, password: &str) -> Result<Vec<u8>, String> {
        self.validate()?;
        if self.version != 2 || self.format != "creance-bundle-v2" {
            return Err("只能写入 v2 清单".into());
        }
        seal(
            &serde_json::to_vec(self).map_err(|e| e.to_string())?,
            password,
        )
    }

    pub fn open(bytes: &[u8], password: &str) -> Result<Self, String> {
        let plain = unseal(bytes, password)?;
        let json: serde_json::Value = serde_json::from_slice(&plain).map_err(|_| "清单损坏")?;
        let result = match (json["format"].as_str(), json["version"].as_u64()) {
            (Some("creance-bundle-v2"), Some(2)) => {
                serde_json::from_slice(&plain).map_err(|_| "v2 清单损坏")?
            }
            (Some("creance-bundle"), Some(1)) => Self::legacy(&json)?,
            _ => return Err("不支持的身份包清单格式或版本".into()),
        };
        result.validate()?;
        Ok(result)
    }

    fn legacy(json: &serde_json::Value) -> Result<Self, String> {
        use base64::Engine;
        let mut result = Self {
            format: "creance-bundle".into(),
            version: 1,
            current: Persona::default(),
            saved: BTreeMap::new(),
        };
        for (name, encoded) in json["files"].as_object().ok_or("旧版清单缺 files")? {
            if !allowed_relpath(name) {
                return Err("旧包包含未支持的文件，请保留原包并核对".into());
            }
            let (scope, file) = if let Some(suffix) = name.strip_prefix("bundles/") {
                let (persona, file) = suffix.split_once('/').ok_or("旧版快照名称无效")?;
                (result.saved.entry(persona.to_owned()).or_default(), file)
            } else {
                (&mut result.current, name.as_str())
            };
            let text = encoded
                .as_str()
                .and_then(|s| base64::engine::general_purpose::STANDARD.decode(s).ok())
                .and_then(|v| String::from_utf8(v).ok())
                .ok_or("旧版身份文件损坏")?;
            match file {
                "config.json" => scope.config = Some(text),
                "guest-profile.json" => scope.guest = Some(text),
                "sources.json" => scope.sources = Some(text),
                _ => return Err("未知身份文件".into()),
            }
        }
        Ok(result)
    }

    /// Verify inside a private sibling directory. The destination is never
    /// opened for writing, even when it appeared after staging began.
    pub fn publish(
        &self,
        target: &Path,
        config_name: &str,
        verify: impl FnOnce(&Path) -> Result<(), String>,
    ) -> Result<(), String> {
        self.validate()?;
        check_config_name(config_name)?;
        crate::private::publish_new_dir(target, |stage| {
            self.current.write_at(stage, config_name)?;
            if !self.saved.is_empty() {
                let parent = stage.join("bundles");
                crate::private::ensure_private_dir(parent.to_str().ok_or("恢复路径无效")?)
                    .map_err(|e| e.to_string())?;
                for (name, files) in &self.saved {
                    let dir = parent.join(name);
                    use std::os::unix::fs::DirBuilderExt;
                    fs::DirBuilder::new()
                        .mode(0o700)
                        .create(&dir)
                        .map_err(|e| e.to_string())?;
                    files.write_at(&dir, "config.json")?;
                }
            }
            verify(stage)
        })
    }
}

/// Low-level wrappers retain their signatures. Callers with a store must
/// explicitly choose what to carry using Archive::capture.
pub fn export(profile_dir: &str, password: &str) -> Result<Vec<u8>, String> {
    export_with(profile_dir, password, false)
}

pub fn export_with(
    profile_dir: &str,
    password: &str,
    include_bundles: bool,
) -> Result<Vec<u8>, String> {
    let archive = Archive::capture(
        Path::new(profile_dir),
        "config.json",
        include_bundles,
        false,
    )?;
    if archive.current.sources_omitted || archive.saved.values().any(|p| p.sources_omitted) {
        return Err("存在节点库。请使用 Archive::capture 明确选择是否包含节点凭据。".into());
    }
    archive.seal(password)
}

/// Low-level extraction with private staging and byte verification. The
/// application additionally checks the contents with each owning module.
pub fn import(profile_dir: &str, password: &str, bytes: &[u8]) -> Result<usize, String> {
    let archive = Archive::open(bytes, password)?;
    archive.publish(Path::new(profile_dir), "config.json", |_| Ok(()))?;
    Ok(archive.current.count() + archive.saved.values().map(Persona::count).sum::<usize>())
}

fn seal(plain: &[u8], password: &str) -> Result<Vec<u8>, String> {
    if password.is_empty() {
        return Err("主密码不能为空".into());
    }
    let mut salt = [0u8; 16];
    let mut nonce_bytes = [0u8; 24];
    use rand::RngCore;
    rand::rng().fill_bytes(&mut salt);
    rand::rng().fill_bytes(&mut nonce_bytes);
    let key = kdf(password, &salt)?;
    let cipher =
        XChaCha20Poly1305::new_from_slice(&key).map_err(|e| format!("cipher 初始化失败：{e}"))?;
    let sealed = cipher
        .encrypt(&XNonce::from(nonce_bytes), plain)
        .map_err(|e| format!("封装失败：{e}"))?;
    let header = serde_json::to_vec(&serde_json::json!({
        "version": 1,
        "kdf": "argon2id",
        "salt": hex::encode(salt),
        "nonce": hex::encode(nonce_bytes),
    }))
    .map_err(|e| e.to_string())?;
    let mut out = Vec::with_capacity(8 + header.len() + sealed.len());
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&(header.len() as u32).to_le_bytes());
    out.extend_from_slice(&header);
    out.extend_from_slice(&sealed);
    Ok(out)
}

fn unseal(bytes: &[u8], password: &str) -> Result<Vec<u8>, String> {
    if bytes.len() < 8 || &bytes[..4] != MAGIC {
        return Err("不是有效的 creance bundle（魔数不符）".to_owned());
    }
    let hlen = u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize;
    if bytes.len() < 8 + hlen {
        return Err("bundle 头部截断".to_owned());
    }
    let header: serde_json::Value =
        serde_json::from_slice(&bytes[8..8 + hlen]).map_err(|_| "bundle 头部无效".to_owned())?;
    let salt_hex = header["salt"].as_str().ok_or("bundle 缺 salt")?;
    let nonce_hex = header["nonce"].as_str().ok_or("bundle 缺 nonce")?;
    let salt_vec = hex::decode(salt_hex).map_err(|_| "salt 无效")?;
    let nonce_vec = hex::decode(nonce_hex).map_err(|_| "nonce 无效")?;
    let salt: [u8; 16] = salt_vec.try_into().map_err(|_| "salt 长度无效")?;
    if nonce_vec.len() != 24 {
        return Err("nonce 长度无效".to_owned());
    }
    let key = kdf(password, &salt)?;
    let cipher =
        XChaCha20Poly1305::new_from_slice(&key).map_err(|e| format!("cipher 初始化失败：{e}"))?;
    cipher
        .decrypt(
            &XNonce::from(
                <[u8; 24]>::try_from(nonce_vec.as_slice()).map_err(|_| "nonce 长度无效")?,
            ),
            &bytes[8 + hlen..],
        )
        .map_err(|_| "解封失败——主密码错误或包已损坏".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_known_persona_files_belong_in_migration() {
        assert!(!allowed_relpath("bundles/work/notes.txt"));
        assert!(!allowed_relpath("bundles/./sources.json"));
    }

    #[test]
    fn a_preexisting_empty_target_is_still_owned_by_the_caller() {
        let root = std::env::temp_dir().join(format!("crb-existing-{}", crate::token()));
        std::fs::create_dir_all(root.join("empty")).unwrap();
        std::fs::write(root.join("config.json"), "{}").unwrap();
        let sealed = export(root.to_str().unwrap(), "pw").unwrap();
        let result = import(root.join("empty").to_str().unwrap(), "pw", &sealed);
        let remaining = std::fs::read_dir(root.join("empty")).unwrap().count();
        std::fs::remove_dir_all(root).unwrap();
        assert!(result.is_err());
        assert_eq!(remaining, 0);
    }

    #[test]
    fn roundtrip_seals_and_lands_the_persona() {
        let dir = std::env::temp_dir().join(format!("crb-src-{}", std::process::id()));
        let dst = std::env::temp_dir().join(format!("crb-dst-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("guest-profile.json"), b"{\"u\":1}").unwrap();
        std::fs::write(dir.join("config.json"), b"{\"c\":2}").unwrap();
        let sealed = export(dir.to_str().unwrap(), "pw-123").unwrap();
        assert_eq!(&sealed[..4], MAGIC);
        // The plaintext persona must not be greppable in the sealed file.
        assert!(!sealed.windows(7).any(|w| w == b"{\"u\":1}"));
        let n = import(dst.to_str().unwrap(), "pw-123", &sealed).unwrap();
        assert_eq!(n, 2);
        assert_eq!(
            std::fs::read(dst.join("config.json")).unwrap(),
            b"{\"c\":2}"
        );
        // Wrong password never lands anything.
        assert!(import(dst.to_str().unwrap(), "wrong", &sealed).is_err());
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&dst);
    }

    #[test]
    fn refuses_to_clobber_and_rejects_foreign_files() {
        let dir = std::env::temp_dir().join(format!("crb-clob-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("config.json"), b"{}").unwrap();
        let sealed = export(dir.to_str().unwrap(), "pw").unwrap();
        // Existing target file => whole import refused.
        assert!(import(dir.to_str().unwrap(), "pw", &sealed).is_err());
        // Forged manifest with an out-of-set name is refused after unseal.
        let manifest = serde_json::json!({
            "format": "creance-bundle", "version": 1,
            "files": {"/etc/passwd": "eA=="}
        });
        assert!(
            Archive::open(&seal(manifest.to_string().as_bytes(), "pw").unwrap(), "pw").is_err()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn migrate_carries_the_saved_persona_tree() {
        let src = std::env::temp_dir().join(format!("crb-mig-{}", std::process::id()));
        let dst = std::env::temp_dir().join(format!("crb-migd-{}", std::process::id()));
        let pdir = src.join("bundles/work");
        std::fs::create_dir_all(&pdir).unwrap();
        std::fs::write(src.join("config.json"), b"{}").unwrap();
        std::fs::write(pdir.join("guest-profile.json"), br#"{"p":1}"#).unwrap();
        let sealed = export_with(src.to_str().unwrap(), "pw", true).unwrap();
        let n = import(dst.to_str().unwrap(), "pw", &sealed).unwrap();
        assert_eq!(n, 2);
        assert_eq!(
            std::fs::read(dst.join("bundles/work/guest-profile.json")).unwrap(),
            b"{\"p\":1}"
        );
        // A traversal-shaped relpath can never have been produced by
        // export — and is refused on a forged manifest anyway.
        assert!(!allowed_relpath("bundles/../x"));
        assert!(!allowed_relpath("../config.json"));
        let _ = std::fs::remove_dir_all(&src);
        let _ = std::fs::remove_dir_all(&dst);
    }

    #[test]
    fn legacy_manifests_normalize_store_paths_and_reject_unknown_versions() {
        let mut manifest = serde_json::json!({
            "format":"creance-bundle", "version":1,
            "files":{"sources.json":"e30=","bundles/work/sources.json":"e30="}
        });
        let open = |value: &serde_json::Value| {
            Archive::open(&seal(value.to_string().as_bytes(), "pw").unwrap(), "pw")
        };
        let archive = open(&manifest).unwrap();
        assert_eq!(archive.version, 1);
        assert_eq!(archive.current.sources.as_deref(), Some("{}"));
        assert_eq!(archive.saved["work"].sources.as_deref(), Some("{}"));
        assert!(archive.current.guest.is_none());
        manifest["version"] = serde_json::json!(17);
        assert!(open(&manifest).is_err());
    }
}
