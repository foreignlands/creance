//! Read-only, explicit preview. No client-controlled programs, paths or APT arguments.
use crate::api::{self, HostUpdatePlan, HostUpdateResponse};
use serde_json::Value;

pub(super) fn preview(body: &Value) -> (u16, Value) {
    if !body.as_object().is_some_and(|fields| fields.is_empty()) {
        return (400, api::error_json("版本检查不接受参数"));
    }
    (
        200,
        api::json(&HostUpdateResponse {
            version: env!("CARGO_PKG_VERSION").to_owned(),
            plan: local_plan(),
        }),
    )
}

#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
fn local_plan() -> HostUpdatePlan {
    HostUpdatePlan::Manual
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn system_executable(path: &str) -> bool {
    // Linux marks the old inode this way after dpkg replaces a running binary.
    matches!(
        path.strip_suffix(" (deleted)").unwrap_or(path),
        "/usr/lib/creance/creance" | "/usr/lib/creance/creance-app"
    )
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn local_plan() -> HostUpdatePlan {
    // A personal launcher can shadow a system package. Check the actual process.
    let exe = std::env::current_exe().ok();
    if !exe
        .as_deref()
        .and_then(|p| p.to_str())
        .is_some_and(system_executable)
    {
        return HostUpdatePlan::Manual;
    }
    let Ok(out) = std::process::Command::new("/usr/bin/timeout")
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .current_dir("/")
        .args([
            "-k",
            "1",
            "8",
            "/usr/lib/creance/plan-apt-upgrade",
            "--summary",
        ])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
    else {
        return HostUpdatePlan::Unconfirmed;
    };
    if !out.status.success() {
        return HostUpdatePlan::Unconfirmed;
    }
    parse(std::str::from_utf8(&out.stdout).unwrap_or_default())
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn parse(line: &str) -> HostUpdatePlan {
    let mut fields = line.strip_suffix('\n').unwrap_or_default().split(' ');
    let (Some(op @ ("upgrade" | "unchanged")), Some(installed), Some(candidate), None) =
        (fields.next(), fields.next(), fields.next(), fields.next())
    else {
        return HostUpdatePlan::Unconfirmed;
    };
    if ![installed, candidate].iter().all(|v| {
        v.split('.').count() == 3
            && v.split('.').all(|part| {
                (1..=10).contains(&part.len()) && part.bytes().all(|b| b.is_ascii_digit())
            })
    }) {
        return HostUpdatePlan::Unconfirmed;
    }
    if installed != env!("CARGO_PKG_VERSION") {
        HostUpdatePlan::Restart {
            installed: installed.into(),
        }
    } else if op == "upgrade" && candidate != installed {
        HostUpdatePlan::Upgrade {
            candidate: candidate.into(),
        }
    } else if op == "unchanged" {
        HostUpdatePlan::Unchanged
    } else {
        HostUpdatePlan::Unconfirmed
    }
}
#[cfg(all(test, target_os = "linux", target_arch = "x86_64"))]
mod tests {
    use super::*;
    #[test]
    fn package_replacement_recognizes_only_fixed_system_paths() {
        for name in ["creance", "creance-app"] {
            for suffix in ["", " (deleted)"] {
                assert!(system_executable(&format!(
                    "/usr/lib/creance/{name}{suffix}"
                )));
                assert!(!system_executable(&format!("/home/user/{name}{suffix}")));
            }
        }
        assert!(!system_executable(
            "/usr/lib/creance/creance (deleted) (deleted)"
        ));
    }

    #[test]
    fn only_accept_the_exact_local_preview_contract() {
        let current = env!("CARGO_PKG_VERSION");
        assert!(
            matches!(parse(&format!("upgrade {current} 0.11.0\n")), HostUpdatePlan::Upgrade{candidate} if candidate=="0.11.0")
        );
        assert!(matches!(
            parse(&format!("unchanged {current} {current}\n")),
            HostUpdatePlan::Unchanged
        ));
        assert!(
            matches!(parse("unchanged 1.0.0 1.0.0\n"), HostUpdatePlan::Restart{installed} if installed=="1.0.0")
        );
        for invalid in [
            "",
            "upgrade 0.3.0\n",
            "upgrade 0.1.1 1.2.rc1\n",
            "unverified 0.1.2 1.0.0\n",
            "upgrade 0.0.1 1.0.0\nprivate\n",
        ] {
            assert!(matches!(parse(invalid), HostUpdatePlan::Unconfirmed));
        }
    }
}
