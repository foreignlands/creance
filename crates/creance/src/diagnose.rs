//! `creance doctor`: one report of everything the environment needs, each item
//! judged ok / warn / fail with an actionable hint.

use creance_proxy::{self};
use creance_vm::config;
use creance_vm::host;
use creance_vm::paths;
use creance_vm::vm;
use std::path::Path;

#[derive(serde::Serialize)]
pub struct Check {
    pub status: Status,
    pub name: &'static str,
    pub detail: String,
}

#[derive(PartialEq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Ok,
    Warn,
    Fail,
}

impl Check {
    fn marker(&self) -> &'static str {
        match self.status {
            Status::Ok => "✅",
            Status::Warn => "⚠️ ",
            Status::Fail => "❌",
        }
    }
}

/// Builds the full diagnostic report for one profile.
pub fn diagnose(profile: &str, config_path: &str) -> Vec<Check> {
    let mut out = Vec::new();

    // Tooling: the VM layer's backend needs its driver, the proxy layer
    // needs the core.
    #[cfg(target_os = "macos")]
    match which("limactl") {
        Some(_) => out.push(Check {
            status: Status::Ok,
            name: "limactl",
            detail: "Lima CLI available".to_owned(),
        }),
        None => out.push(Check {
            status: Status::Fail,
            name: "limactl",
            detail: "not installed; `brew install lima` is required for VM environments".to_owned(),
        }),
    }
    #[cfg(not(target_os = "macos"))]
    for tool in [
        creance_vm::qemu::runner::qemu_binary(),
        "qemu-img",
        "ssh-keygen",
        "ssh",
        "pgrep",
        "curl",
    ] {
        let package = match tool {
            "qemu-system-x86_64" => "qemu-system-x86",
            "qemu-img" => "qemu-utils",
            "ssh-keygen" | "ssh" => "openssh-client",
            "pgrep" => "procps",
            "curl" => "curl",
            _ => tool,
        };
        out.push(Check {
            status: if which(tool).is_some() {
                Status::Ok
            } else {
                Status::Fail
            },
            name: if tool == creance_vm::qemu::runner::qemu_binary() {
                "qemu"
            } else {
                tool
            },
            detail: if which(tool).is_some() {
                format!("{tool} available")
            } else {
                format!(
                    "not installed; on Ubuntu 24.04, `sudo apt install {package}` provides {tool}"
                )
            },
        });
    }
    #[cfg(not(target_os = "macos"))]
    {
        // KVM decides whether a VM is usable at all — TCG fallback would be
        // silent 8–12× pain, so it is judged here, loudly.
        match std::fs::OpenOptions::new().read(true).write(true).open("/dev/kvm") {
            Ok(_) => out.push(Check {
                status: Status::Ok,
                name: "kvm",
                detail: "/dev/kvm writable".to_owned(),
            }),
            Err(e) => out.push(Check {
                status: Status::Fail,
                name: "kvm",
                detail: format!(
                    "/dev/kvm unavailable ({e}); enable VT-x/AMD-V in firmware and add the user to the kvm group"
                ),
            }),
        }
    }
    match creance_proxy::service::core_path() {
        Ok(path) => out.push(Check {
            status: Status::Ok,
            name: "mihomo core",
            detail: path,
        }),
        Err(e) => out.push(Check {
            status: Status::Fail,
            name: "mihomo core",
            detail: e,
        }),
    }

    // Configuration and proxy state.
    let loaded_config = config::load(config_path);
    match &loaded_config {
        Ok(cfg) => {
            out.push(Check {
                status: Status::Ok,
                name: "config",
                // F-R35-2: 明文形的 userinfo 密码不得上屏幕/日志——
                // 掩码 userinfo；keychain 引用形原样展示（本就无真值）。
                detail: format!("valid; proxy {}", mask_userinfo(&cfg.proxy_url)),
            });
            match cfg
                .resolved_proxy_url()
                .and_then(|u| creance_proxy::applied(profile, &u, &cfg.proxy_revision))
            {
                Ok(store) => {
                    out.push(Check {
                        status: Status::Ok,
                        name: "applied node",
                        detail: store.route().unwrap_or_default().join(" -> "),
                    });
                    out.push(Check {
                        status: if creance_proxy::service::running(profile, &store) {
                            Status::Ok
                        } else {
                            Status::Warn
                        },
                        name: "proxy core",
                        detail: if creance_proxy::service::running(profile, &store) {
                            "running and matching the applied store".to_owned()
                        } else {
                            "not running; `creance proxy-start` brings it up".to_owned()
                        },
                    });
                }
                Err(e) => out.push(Check {
                    status: Status::Warn,
                    name: "applied node",
                    detail: e,
                }),
            }
            // 审批通道：成对校验已在 config validate 兜底；这里报启用态。
            if !cfg.approval_bot_token.is_empty() {
                out.push(Check {
                    status: Status::Ok,
                    name: "approval channel",
                    detail: format!("Telegram bot 已配置，chat {}", cfg.approval_chat_id),
                });
            }
        }
        Err(e) => out.push(Check {
            status: Status::Fail,
            name: "config",
            detail: e.clone(),
        }),
    }

    // Host resources.
    match host::disk_free_bytes(if Path::new(profile).exists() {
        profile
    } else {
        "/tmp"
    }) {
        Ok(free) => out.push(Check {
            status: if free > 10 << 30 {
                Status::Ok
            } else {
                Status::Warn
            },
            name: "disk",
            detail: format!("{} free at {}", host::gib(free), profile),
        }),
        Err(e) => out.push(Check {
            status: Status::Warn,
            name: "disk",
            detail: e,
        }),
    }
    match host::total_memory_bytes() {
        Ok(total) => out.push(Check {
            status: if total >= 4 << 30 {
                Status::Ok
            } else {
                Status::Warn
            },
            name: "memory",
            detail: host::gib(total),
        }),
        Err(e) => out.push(Check {
            status: Status::Warn,
            name: "memory",
            detail: e,
        }),
    }

    // The environment VM, if it was ever created.
    let instance = vm::instance_name(profile, &vm::environment_dir(profile));
    let instance_exists = Path::new(&vm::instance_marker(profile, &instance)).exists();
    if instance_exists {
        out.push(Check {
            status: Status::Ok,
            name: "environment",
            detail: format!("instance {instance} created"),
        });
    } else {
        out.push(Check {
            status: Status::Warn,
            name: "environment",
            detail: format!("no instance yet; `creance setup` creates {instance}"),
        });
    }

    #[cfg(not(target_os = "macos"))]
    {
        let requested_intent = match &loaded_config {
            Ok(cfg) => creance_vm::runtime::resolve_boot_intent(cfg),
            Err(e) => Err(e.clone()),
        };
        let request_bad = requested_intent.is_err();
        let (network_text, control_text, env_note) = match &requested_intent {
            Ok(intent) => (
                intent.network.as_str().to_owned(),
                intent.control.as_str().to_owned(),
                match (intent.network_from_env, intent.control_from_env) {
                    (false, false) => "none".to_owned(),
                    (true, true) => "network+control".to_owned(),
                    (true, false) => "network".to_owned(),
                    (false, true) => "control".to_owned(),
                },
            ),
            Err(e) => (
                "invalid".to_owned(),
                "invalid".to_owned(),
                format!("unknown ({e})"),
            ),
        };
        out.push(Check {
            status: if request_bad { Status::Warn } else { Status::Ok },
            name: "runtime request",
            detail: format!(
                "next boot network={network_text} control={control_text} env_overrides={env_note}; live boot contract remains authoritative while the VM is running"
            ),
        });

        let mut sealed_relevant = requested_intent.as_ref().is_ok_and(|intent| {
            intent.network == creance_vm::runtime::RuntimeNetworkMode::None
                || intent.control == creance_vm::control::ControlTransport::Vsock
        });
        if instance_exists {
            match creance_vm::qemu::runtime_instance_facts(profile, &instance) {
                Ok(facts) => {
                    let generation = facts.provision_generation;
                    let cid = facts.vsock_cid;
                    let provisioned = facts.provisioned;
                    let running = vm::instance_running(profile, &instance);
                    let live = facts.live_boot_contract;
                    let recorded = facts.recorded_boot_contract;
                    sealed_relevant = sealed_relevant
                        || live
                            .as_ref()
                            .is_some_and(|boot| boot.network_mode == "none")
                        || recorded
                            .as_ref()
                            .is_some_and(|boot| boot.network_mode == "none");
                    let contract = if let Some(boot) = &live {
                        format!(
                            "live {}/{} pid={}",
                            boot.network_mode, boot.control_transport, boot.pid
                        )
                    } else if let Some(boot) = &recorded {
                        format!(
                            "stale-or-stopped {}/{} pid={}",
                            boot.network_mode, boot.control_transport, boot.pid
                        )
                    } else {
                        "absent".to_owned()
                    };
                    let ready = generation >= 2 && cid != 0;
                    let contract_ok = !running || live.is_some();
                    let topology_problem = sealed_relevant && (!ready || !contract_ok);
                    out.push(Check {
                        status: if topology_problem {
                            Status::Warn
                        } else {
                            Status::Ok
                        },
                        name: "runtime topology",
                        detail: format!(
                            "proof={provisioned} generation={generation} vsock_cid={cid} boot_contract={contract}"
                        ),
                    });
                    if sealed_relevant && !ready {
                        out.push(Check {
                            status: Status::Warn,
                            name: "runtime migration",
                            detail: "该磁盘缺少 generation>=2 的 boot-time sshwire/vsock 条件；如要实验 no-NIC，请备份工作区后 `creance stop && creance setup` 重建".to_owned(),
                        });
                    } else if sealed_relevant && running && live.is_none() {
                        out.push(Check {
                            status: Status::Warn,
                            name: "runtime migration",
                            detail: "运行中的 boot 没有 live boot contract；用当前版本重启一次后，状态面与 ssh 控制面才能继承真实拓扑".to_owned(),
                        });
                    }
                    if sealed_relevant
                        && (creance_vm::qemu::PROVISION_GENERATION_VSOCK
                            ..creance_vm::qemu::CURRENT_PROVISION_GENERATION)
                            .contains(&generation)
                    {
                        out.push(Check {
                            status: Status::Warn,
                            name: "runtime hardening",
                            detail: "该磁盘支持 sshwire/vsock，但缺少 needrestart override；自动升级可能杀死控制会话。建议备份工作区后 `creance stop && creance setup` 重建".to_owned(),
                        });
                    }
                }
                Err(e) => out.push(Check {
                    status: Status::Warn,
                    name: "runtime topology",
                    detail: e,
                }),
            }
        }
        if sealed_relevant {
            out.push(Check {
                status: Status::Ok,
                name: "runtime recovery",
                detail: "sealed/no-NIC 控制面不可用时的显式恢复：同一 profile 先 `creance stop`，再 `creance runtime-mode nat` 并 `creance up`；之后如仍要实验 seal，需显式 `creance runtime-mode none`。产品不会静默自动回退".to_owned(),
            });
        }
    }
    out
}

/// Masks the password (and username) in a proxy URL's userinfo for display.
/// Non-URL values pass through trimmed at the scheme separator.
fn mask_userinfo(url: &str) -> String {
    if creance_vm::secret::is_reference(url) {
        return url.to_owned();
    }
    // scheme://[userinfo@]host… — mask everything between // and @.
    if let Some(sep) = url.find("://") {
        let rest = &url[sep + 3..];
        if let Some(at) = rest.find('@') {
            return format!("{}://***:***{}", &url[..sep], &rest[at..]);
        }
    }
    url.to_owned()
}

fn which(program: &str) -> Option<String> {
    for dir in std::env::var("PATH").unwrap_or_default().split(':') {
        let candidate = paths::join(dir, program);
        // is_file, not exists: a directory named like the tool on PATH is
        // not an executable (same rule as runner::require_tools).
        if Path::new(&candidate).is_file() {
            return Some(candidate);
        }
    }
    None
}

/// Renders the report as the CLI prints it, with a verdict line.
pub fn render(checks: &[Check]) -> String {
    let mut out = String::new();
    for c in checks {
        out.push_str(&format!("{} {}\n    {}\n", c.marker(), c.name, c.detail));
    }
    let fails = checks.iter().filter(|c| c.status == Status::Fail).count();
    let warns = checks.iter().filter(|c| c.status == Status::Warn).count();
    if fails > 0 {
        out.push_str(&format!("\n{fails} failing, {warns} warnings\n"));
    } else if warns > 0 {
        out.push_str(&format!("\nall critical checks passed, {warns} warnings\n"));
    } else {
        out.push_str("\nall checks passed\n");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diagnose_covers_the_essentials() {
        let profile = std::env::temp_dir()
            .join(format!(
                "cage-diag-{}",
                creance_proxy::token()[..12].to_owned()
            ))
            .to_string_lossy()
            .into_owned();
        std::fs::create_dir_all(&profile).unwrap();
        let config_path = paths::join(&profile, "config.json");
        let config = config::default_config();
        std::fs::write(&config_path, serde_json::to_vec_pretty(&config).unwrap()).unwrap();
        let checks = diagnose(&profile, &config_path);
        let names: Vec<&str> = checks.iter().map(|c| c.name).collect();
        for required in [
            #[cfg(target_os = "macos")]
            "limactl",
            #[cfg(not(target_os = "macos"))]
            "qemu",
            #[cfg(not(target_os = "macos"))]
            "kvm",
            #[cfg(not(target_os = "macos"))]
            "ssh",
            #[cfg(not(target_os = "macos"))]
            "curl",
            #[cfg(not(target_os = "macos"))]
            "runtime request",
            "mihomo core",
            "config",
            "disk",
            "memory",
            "environment",
        ] {
            assert!(names.contains(&required), "{required} missing: {names:?}");
        }
        let report = render(&checks);
        assert!(report.contains("config"), "{report}");
        // Fresh profile: config is valid, nothing applied.
        assert!(
            report.contains("not running") || report.contains("applied"),
            "{report}"
        );
        std::fs::remove_dir_all(&profile).unwrap();
    }
}
