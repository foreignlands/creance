//! Inventory is one read-only SSH round trip. A display update uses only
//! embedded source and the observed guest revision. It needs no egress.
use super::{GUEST_EXEC_BUDGET, ServeCtx, guest_exec, running_instance};
use crate::api::{
    self, DesktopAppStatus, DesktopComponentsResponse, DesktopInstaller, DesktopSource,
    DisplayState,
};
use creance_vm::display;

fn desktops() -> impl Iterator<Item = &'static crate::agents::AgentEntry> {
    crate::agents::REGISTRY
        .iter()
        .filter(|entry| entry.kind == "desktop")
}

// Only observe the existing local X server. Never run the guest start script
// here, including after a timeout or when an old socket is left behind.
const PROBE: &str = r#"
if /usr/bin/timeout -k 1 3 /usr/bin/python3 -IB -c '
import ctypes
x = ctypes.CDLL("libX11.so.6")
x.XOpenDisplay.restype = ctypes.c_void_p
d = x.XOpenDisplay(b":99")
if not d:
    raise SystemExit(1)
x.XCloseDisplay(ctypes.c_void_p(d))
' </dev/null >/dev/null 2>&1; then
    echo up
elif [ "$?" = 1 ] && [ ! -e /tmp/.X11-unix/X99 ] && [ ! -e /tmp/.X99-lock ] &&
     [ "$(sh /usr/local/bin/creance-oauth status 2>/dev/null)" = down ]; then
    echo down
else
    echo unknown
fi
"#;

fn session_state(value: &str) -> Result<Option<bool>, ()> {
    match value {
        "up" => Ok(Some(true)),
        "down" => Ok(Some(false)),
        "unknown" => Ok(None),
        _ => Err(()),
    }
}

pub(super) fn session(ctx: &ServeCtx) -> (u16, serde_json::Value) {
    let Ok(instance) = running_instance(&ctx.profile) else {
        return conflict("无法确认来宾正在运行");
    };
    let state = run(ctx, PROBE, Some(&instance)).ok().and_then(|v| {
        let line = std::str::from_utf8(&v).ok()?.strip_suffix('\n')?;
        session_state(line).ok().flatten()
    });
    match state {
        Some(open) if running_instance(&ctx.profile).as_ref() == Ok(&instance) => (
            200,
            api::json(&api::DesktopStatusResponse { instance, open }),
        ),
        _ => conflict("无法确认原桌面状态，请重新检查"),
    }
}

fn inventory() -> String {
    let mut script = display::inspect();
    script.push_str("session=$(\n");
    script.push_str(PROBE);
    script.push_str(
        r#")
installer=unavailable
if [ -S /run/creance-desktop.sock ] && [ -x /usr/local/lib/creance-desktop/request ]; then
    installer=legacy
    if [ -x /usr/local/lib/creance-desktop/update-v1 ]; then installer=current; fi
fi
printf '%s %s\n' "$session" "$installer"
"#,
    );
    script.push_str(creance_vm::toolchain::TRUSTED_PATH_PREAMBLE);
    for entry in desktops() {
        let id = entry.id;
        let check = entry.desktop_inventory_script();
        script.push_str(&format!(
            "if line=$(\n{check}\n); then printf '{id} %s\\n' \"$line\"; elif [ \"$?\" -eq 1 ]; then echo '{id} absent'; else exit 1; fi\n"
        ));
    }
    script
}

fn run(ctx: &ServeCtx, script: &str, instance: Option<&str>) -> Result<Vec<u8>, ()> {
    let batch = format!(
        "exec /usr/bin/env -i HOME=\"$HOME\" PATH=/usr/bin:/bin LC_ALL=C.UTF-8 /usr/bin/timeout -k 2 25 /bin/bash --norc -s <<'CREANCE_COMPONENTS'\n{script}\nCREANCE_COMPONENTS\n"
    );
    let out = guest_exec(ctx, &batch, GUEST_EXEC_BUDGET, None, instance).map_err(|_| ())?;
    out.status.success().then_some(out.stdout).ok_or(())
}

fn version_ok(value: &str) -> bool {
    value.split('.').count() == 3
        && value
            .split('.')
            .all(|part| (1..=10).contains(&part.len()) && part.bytes().all(|b| b.is_ascii_digit()))
}

fn parse(bytes: &[u8]) -> Result<DesktopComponentsResponse, ()> {
    let text = std::str::from_utf8(bytes)
        .map_err(|_| ())?
        .strip_suffix('\n')
        .ok_or(())?;
    let mut lines = text.split('\n');
    let mut header = lines.next().ok_or(())?.split(' ');
    let display = match header.next() {
        Some("current") => DisplayState::Current,
        Some("outdated") => DisplayState::Outdated,
        Some("missing") => DisplayState::Missing,
        Some("unavailable") => DisplayState::Unavailable,
        _ => return Err(()),
    };
    let can_update = match header.next() {
        Some("yes") if !matches!(display, DisplayState::Current) => true,
        Some("no") => false,
        _ => return Err(()),
    };
    let revision = header.next().ok_or(())?;
    if header.next().is_some()
        || revision.len() != 64
        || !revision
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    {
        return Err(());
    }
    let (session, service) = lines.next().ok_or(())?.split_once(' ').ok_or(())?;
    let desktop_open = session_state(session)?;
    let installer = match service {
        "current" => DesktopInstaller::Current,
        "legacy" => DesktopInstaller::Legacy,
        "unavailable" => DesktopInstaller::Unavailable,
        _ => return Err(()),
    };
    let mut apps = Vec::new();
    for entry in desktops() {
        let mut fields = lines.next().ok_or(())?.split(' ');
        if fields.next() != Some(entry.id) {
            return Err(());
        }
        let (source, version, updatable) = match fields.next() {
            Some("absent") => (DesktopSource::Absent, None, false),
            Some("system") => (DesktopSource::System, None, false),
            Some("managed") if !entry.install.is_empty() => {
                let version = match fields.next() {
                    Some("-") => None,
                    Some(v) if version_ok(v) => Some(v.to_owned()),
                    _ => return Err(()),
                };
                let updatable = match fields.next() {
                    Some("yes")
                        if version.is_some()
                            && !entry.update.is_empty()
                            && matches!(installer, DesktopInstaller::Current) =>
                    {
                        true
                    }
                    Some("no") => false,
                    _ => return Err(()),
                };
                (DesktopSource::Managed, version, updatable)
            }
            _ => return Err(()),
        };
        if fields.next().is_some() {
            return Err(());
        }
        apps.push(DesktopAppStatus {
            id: entry.id.to_owned(),
            installed: !matches!(source, DesktopSource::Absent),
            source,
            version,
            updatable,
        });
    }
    if lines.next().is_some() {
        return Err(());
    }
    let message = match display {
        DisplayState::Current => "已通过编码器自检。新连接将使用当前版本。",
        _ if can_update => "可在来宾内离线构建，无需管理员权限。重新连接桌面后生效。",
        _ => "无法自动更新。请检查来宾编译依赖和用户目录权限。仍可使用终端。",
    };
    Ok(DesktopComponentsResponse {
        desktop_open,
        installer,
        revision: revision.to_owned(),
        display,
        can_update,
        message: message.to_owned(),
        apps,
    })
}

fn read(ctx: &ServeCtx) -> Result<DesktopComponentsResponse, ()> {
    parse(&run(ctx, &inventory(), None)?)
}

fn conflict(message: &str) -> (u16, serde_json::Value) {
    (409, api::error_json(message))
}

pub(super) fn check(ctx: &ServeCtx, body: &serde_json::Value) -> (u16, serde_json::Value) {
    if !body.as_object().is_some_and(|obj| obj.is_empty()) {
        return (400, api::error_json("此检查不接受参数"));
    }
    match read(ctx) {
        Ok(status) => (200, api::json(&status)),
        Err(()) => conflict("无法读取组件状态，请确认来宾运行后重新检查"),
    }
}

/// Reopening the workbench must not itself activate the installer. This is
/// an explicit same-instance check, including a real socket round trip.
pub(super) fn verify_installer(ctx: &ServeCtx, instance: &str) -> (u16, serde_json::Value) {
    let probe = creance_vm::provision::desktop_service_probe();
    let Ok(result) = run(ctx, &probe, Some(instance)) else {
        return conflict("无法确认安装服务。请核对原环境、出口锁和服务配置，保留原盘。");
    };
    let same = running_instance(&ctx.profile).is_ok_and(|current| current == instance);
    verified(&result, same)
}

fn verified(output: &[u8], same: bool) -> (u16, serde_json::Value) {
    if !same {
        return conflict("环境已变化，请重新检查");
    }
    let service = match output {
        b"current\n" => DesktopInstaller::Current,
        b"legacy\n" => DesktopInstaller::Legacy,
        _ => return conflict("安装服务响应异常，请保留原盘"),
    };
    (200, api::json(&service))
}

pub(super) fn update(
    ctx: &ServeCtx,
    request: &api::DesktopUpdateRequest,
) -> (u16, serde_json::Value) {
    let Ok(script) = display::update(&request.revision) else {
        return (400, api::error_json("请先检查显示组件"));
    };
    let Ok(target) = ctx.writer("display-update") else {
        return conflict("环境正在变更，请稍后重新检查");
    };
    let same = || running_instance(&ctx.profile).as_ref() == Ok(&target.instance);
    if !same() {
        return conflict("环境已变化，请重新检查");
    }
    if run(ctx, &script, Some(&target.instance)).as_deref() != Ok(b"published\n") || !same() {
        return conflict("未确认更新。请重新检查版本、编译依赖和目录权限，再决定是否重试");
    }
    let _ = crate::toolchain::refresh(&ctx.profile, &target.instance);
    let Ok(mut status) = read(ctx) else {
        return conflict("组件已写入，无法确认运行状态，请重新检查");
    };
    if !same() || !matches!(status.display, DisplayState::Current) {
        return conflict("组件已写入，但未确认生效，请重新检查");
    }
    status.message = "显示组件已更新。重新连接桌面后生效，正在运行的应用不受影响。".into();
    (200, api::json(&status))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verification_accepts_only_a_single_matching_live_reply() {
        for valid in ["current", "legacy"] {
            let output = format!("{valid}\n");
            assert_eq!(
                verified(output.as_bytes(), true),
                (200, serde_json::json!(valid))
            );
            assert_eq!(verified(output.as_bytes(), false).0, 409);
        }
        for bad in [
            "",
            "current",
            "legacy\ncurrent\n",
            "unavailable\n",
            "current \n",
        ] {
            assert_eq!(verified(bad.as_bytes(), true).0, 409);
        }
        let script = creance_vm::provision::desktop_service_probe();
        assert!(script.contains("verify_live("));
        assert!(!script.contains("renameat2"));
        assert!(!script.contains("def maintain("));
    }

    #[test]
    fn inventory_requires_one_complete_ordered_reply_with_known_versions() {
        let sample = format!(
            "outdated yes {}\nup current\nclaude-desktop managed 1.2.3 yes\nchatgpt managed - no\nopencode-desktop absent\nantigravity system\n",
            "a".repeat(64)
        );
        let status = parse(sample.as_bytes()).unwrap();
        assert_eq!(api::json(&status)["desktop_open"], true);
        assert_eq!(api::json(&status)["installer"], "current");
        for (line, open, installer) in [
            ("down legacy", Some(false), "legacy"),
            ("unknown unavailable", None, "unavailable"),
        ] {
            let raw = sample
                .replace("up current", line)
                .replace("1.2.3 yes", "1.2.3 no");
            let data = api::json(&parse(raw.as_bytes()).unwrap());
            assert_eq!(data["desktop_open"], serde_json::json!(open));
            assert_eq!(data["installer"], installer);
        }
        assert!(status.can_update && status.apps[0].updatable);
        assert!(
            status.apps[1].installed
                && !status.apps[1].updatable
                && status.apps[1].version.is_none()
        );
        assert!(!status.apps[2].installed && status.apps[3].installed);
        for bad in [
            sample.replace("up current", "up extra current"),
            sample.replace("up current", "gone current"),
            sample.replace("up current", "up bogus"),
            sample.replace("up current", "up legacy"),
            sample.replace("1.2.3", "bad"),
            sample.replace("outdated", "current"),
            sample.replace("chatgpt", "claude-desktop"),
            sample.replace("absent", "managed 1.2.3 yes"),
            sample.replace("managed - no", "managed - yes"),
            sample.replace("antigravity system\n", ""),
            sample.replace("system", "system yes"),
            sample.clone() + "extra\n",
        ] {
            assert!(parse(bad.as_bytes()).is_err());
        }
    }
}
