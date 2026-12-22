//! 手机审批通道（0.7 规格：复用成熟通道 + 端到端签名回执）。
//!
//! 通道=Telegram Bot：`approve <action>` 给本人 chat 发一条含随机回执码
//! 的请求，轮询 getUpdates 等本人回复该码；回执命中即在
//! `<profile>/.approvals/` 落一张限时批条（0600）。敏感操作经
//! `has_grant` 查批条——批条不在或过期即拒。

use std::time::{Duration, Instant};

use creance_net::egress::{self, Egress};
use creance_vm::config::Config;

const POLL_BUDGET: Duration = Duration::from_secs(600);

fn api(eg: &Egress, token: &str, method: &str, body: &[u8]) -> Result<String, String> {
    let r = egress::request(
        eg,
        "POST",
        &format!("https://api.telegram.org/bot{token}/{method}"),
        creance_net::egress::HttpOpts {
            content_type: Some("application/json"),
            body,
            user_agent: creance_net::egress::NEUTRAL_UA,
        },
        Instant::now() + Duration::from_secs(30),
    )?;
    if r.status != 200 {
        return Err(format!("telegram {method} 返回 {}", r.status));
    }
    Ok(String::from_utf8_lossy(&r.body).into_owned())
}

/// 发送审批请求并等待手机回执；确认后落批条。
pub fn request_approval(profile: &str, cfg: &Config, action: &str) -> Result<(), String> {
    if cfg.approval_bot_token.is_empty() || cfg.approval_chat_id.is_empty() {
        return Err(
            "审批通道未配置（config.json 需 approval_bot_token + approval_chat_id）".to_owned(),
        );
    }
    let eg = Egress::new(&cfg.resolved_proxy_url()?, &cfg.dns_url)?;
    let token = cfg.resolved_approval_bot_token()?;
    let nonce = &creance_vm::token()[..12];
    let text = format!(
        "creance 审批请求：{action}\n回执码：{nonce}\n在本对话直接回复该回执码即批准（10 分钟有效）"
    );
    api(
        &eg,
        &token,
        "sendMessage",
        serde_json::json!({"chat_id": cfg.approval_chat_id, "text": text})
            .to_string()
            .as_bytes(),
    )?;
    eprintln!("审批请求已发出（回执码 {nonce}），等待手机回执……");
    let deadline = Instant::now() + POLL_BUDGET;
    let mut offset: i64 = -1; // -1 = 只看新消息
    while Instant::now() < deadline {
        let url_body =
            serde_json::json!({"timeout": 25, "offset": offset, "allowed_updates": ["message"]});
        let resp = api(&eg, &token, "getUpdates", url_body.to_string().as_bytes());
        let Ok(resp) = resp else { continue };
        let v: serde_json::Value = serde_json::from_str(&resp).unwrap_or_default();
        let Some(updates) = v["result"].as_array() else {
            continue;
        };
        for u in updates {
            if let Some(id) = u["update_id"].as_i64() {
                offset = id + 1;
            }
            let msg = &u["message"];
            let chat = msg["chat"]["id"].to_string();
            let chat = chat.trim_matches('"');
            if chat != cfg.approval_chat_id.trim_matches('"') {
                continue;
            }
            let text = msg["text"].as_str().unwrap_or_default();
            if text.contains(nonce) {
                creance_vm::approval::issue(profile, action).map_err(|e| {
                    format!("无法保存审批记录，请核对本环境的私有审批目录和批条（{e}）。")
                })?;
                return Ok(());
            }
        }
    }
    Err("审批超时（10 分钟无回执），操作未执行".to_owned())
}

/// Approval is optional for CLI identity operations. A partial channel
/// configuration must never be interpreted as a disabled channel.
pub fn has_grant(profile: &str, cfg: &Config, action: &str) -> bool {
    match (
        cfg.approval_bot_token.is_empty(),
        cfg.approval_chat_id.is_empty(),
    ) {
        (true, true) => true,
        (false, false) => creance_vm::approval::valid(profile, action),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::Digest;
    use std::fs;
    use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
    use std::path::{Path, PathBuf};
    use std::time::{SystemTime, UNIX_EPOCH};

    fn legacy_file(profile: &str, action: &str) -> PathBuf {
        let key = hex::encode(sha2::Sha256::digest(action.as_bytes()));
        Path::new(profile).join(".approvals").join(&key[..16])
    }

    fn fixture(check: impl FnOnce(&str, &Config, &Path, u64)) {
        let root = std::env::temp_dir().join(format!("creance-approval-{}", creance_vm::token()));
        let profile = root.to_str().unwrap();
        creance_vm::private::ensure_private_dir(profile).unwrap();
        let cfg = Config {
            approval_bot_token: "keychain:fixture".to_owned(),
            approval_chat_id: "1234".to_owned(),
            ..creance_vm::config::default_config()
        };
        let path = legacy_file(profile, "apply");
        let dir = path.parent().unwrap();
        creance_vm::private::ensure_private_dir(dir.to_str().unwrap()).unwrap();
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs();
        creance_vm::private::write_new_file(&path, (now + 300).to_string().as_bytes()).unwrap();
        check(profile, &cfg, &path, now);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn grants_preserve_legacy_expiry_scope_and_optional_channel() {
        fixture(|profile, cfg, path, now| {
            let other = Path::new(profile).join("other");
            let other = other.to_str().unwrap();
            assert!(has_grant(profile, cfg, "apply"));
            assert!(!has_grant(profile, cfg, "identity-reset"));
            assert!(!has_grant(other, cfg, "apply"));
            assert!(has_grant(other, &Config::default(), "apply"));
            assert!(!Path::new(other).exists());
            creance_vm::private::ensure_private_dir(other).unwrap();
            creance_vm::approval::issue(other, "apply").unwrap();
            assert!(has_grant(other, cfg, "apply"));
            fs::write(path, now.to_string()).unwrap();
            assert!(!has_grant(profile, cfg, "apply"));
            assert!(has_grant(other, cfg, "apply"));
            creance_vm::approval::issue(profile, "apply").unwrap();
            assert!(has_grant(profile, cfg, "apply"));
            assert_eq!(fs::metadata(path).unwrap().mode() & 0o777, 0o600);
            creance_vm::approval::issue(profile, "identity-reset").unwrap();
            assert!(has_grant(profile, cfg, "identity-reset"));
        });
    }

    #[test]
    fn grant_rejects_partial_channel_and_linked_profile() {
        fixture(|profile, cfg, _, _| {
            let alias = Path::new(profile).join("alias");
            symlink(profile, &alias).unwrap();
            let alias = alias.to_str().unwrap();
            assert!(!has_grant(alias, cfg, "apply"));
            assert!(creance_vm::approval::issue(alias, "apply").is_err());
            let mut partial = cfg.clone();
            partial.approval_chat_id.clear();
            assert!(!has_grant(profile, &partial, "apply"));
            assert!(has_grant(profile, cfg, "apply"));
        });
    }

    #[test]
    fn grant_check_never_sweeps_other_files_or_follows_directory_links() {
        fixture(|profile, cfg, path, _| {
            let dir = path.parent().unwrap();
            let notes = dir.join("notes");
            let alias = dir.join("alias");
            fs::write(&notes, b"1").unwrap();
            symlink(&notes, &alias).unwrap();
            assert!(has_grant(profile, cfg, "apply"));
            assert_eq!(fs::read(&notes).unwrap(), b"1");
            assert_eq!(fs::read_link(&alias).unwrap(), notes);
            let other = Path::new(profile).join("other");
            creance_vm::private::ensure_private_dir(other.to_str().unwrap()).unwrap();
            symlink(dir, other.join(".approvals")).unwrap();
            assert!(!has_grant(other.to_str().unwrap(), cfg, "apply"));
            assert!(creance_vm::approval::issue(other.to_str().unwrap(), "apply").is_err());
            assert_eq!(fs::read(&notes).unwrap(), b"1");
        });
    }

    #[test]
    fn grant_refuses_file_links_without_replacing_them() {
        for soft in [false, true] {
            fixture(|profile, cfg, path, _| {
                let sibling = path.with_extension("original");
                fs::rename(path, &sibling).unwrap();
                if soft {
                    symlink(&sibling, path).unwrap();
                } else {
                    fs::hard_link(&sibling, path).unwrap();
                }
                let original = path.symlink_metadata().unwrap();
                assert!(!has_grant(profile, cfg, "apply"));
                assert!(creance_vm::approval::issue(profile, "apply").is_err());
                assert_eq!(path.symlink_metadata().unwrap().ino(), original.ino());
                fs::write(&sibling, b"1").unwrap();
                assert!(!has_grant(profile, cfg, "apply"));
                assert_eq!(path.symlink_metadata().unwrap().ino(), original.ino());
            });
        }
    }

    #[test]
    fn grant_refuses_non_private_records_without_chmod() {
        for directory in [false, true] {
            fixture(|profile, cfg, path, _| {
                let (target, mode) = if directory {
                    (path.parent().unwrap(), 0o750)
                } else {
                    (path, 0o640)
                };
                fs::set_permissions(target, fs::Permissions::from_mode(mode)).unwrap();
                assert!(!has_grant(profile, cfg, "apply"));
                assert!(creance_vm::approval::issue(profile, "apply").is_err());
                assert_eq!(target.metadata().unwrap().mode() & 0o777, mode);
            });
        }
    }

    #[test]
    fn time_passing_cannot_turn_an_overlong_grant_into_a_valid_one() {
        fixture(|profile, cfg, path, now| {
            let file = fs::OpenOptions::new().write(true).open(path).unwrap();
            file.set_modified(UNIX_EPOCH + Duration::from_secs(now - 3600))
                .unwrap();
            assert!(!has_grant(profile, cfg, "apply"));
            assert!(creance_vm::approval::issue(profile, "apply").is_err());
            assert_eq!(fs::read(path).unwrap(), (now + 300).to_string().as_bytes());
        });
    }

    #[test]
    fn grant_refuses_damaged_or_unbounded_expiries_in_place() {
        fixture(|profile, cfg, path, now| {
            for invalid in [
                u64::MAX.to_string(),
                (now + 1200).to_string(),
                format!("+{}", now + 60),
                format!("0{}", now + 60),
                format!("{}\n", now + 60),
                "1".repeat(4096),
                "bad".to_owned(),
                String::new(),
            ] {
                fs::write(path, &invalid).unwrap();
                assert!(!has_grant(profile, cfg, "apply"));
                assert!(creance_vm::approval::issue(profile, "apply").is_err());
                assert_eq!(fs::read(path).unwrap(), invalid.as_bytes());
            }
        });
    }
}
