//! One guest task. The only host service is a private, temporary Unix socket.
//! No model endpoint, model path, executable or SSH option comes from the request.
use super::{ServeCtx, agent_channel_ready, running_instance};
use crate::api::{self, LocalCodeRequest, LocalCodeResponse};
use creance_vm::vm;
use serde_json::Value;
use std::io::Write;
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::time::Duration;

static BUSY: Mutex<()> = Mutex::new(());
const CHANNEL: &str = "无法确认来宾连接，请检查环境后重试";
const UNKNOWN: &str = "未确认任务完成，请先检查来宾 ~/Creance 目录";
const PLATFORM: &str =
    "需要 Linux NVIDIA 主机、Ollama 自带的 llama-server 和 Qwen2.5 7B Instruct Q4_K_M";

#[cfg(test)]
#[test]
fn only_confirm_changes_in_the_requested_set() {
    let req = LocalCodeRequest {
        instance: "qa".into(),
        files: vec!["a.py".into(), "b.py".into()],
        task: "fix".into(),
    };
    let good = serde_json::json!({"folder":"~/Creance/proposal-abc123abc123abc123abc123","gpu_mib":5000,"edits":1,
        "changes":[{"name":"a.py","diff":"@@\n-old\n+new\n","sha256":"b".repeat(64)}]});
    let check = |x: &Value| receipt(x.to_string().as_bytes(), &req).is_ok();
    assert!(check(&good));
    for (field, bad) in [
        ("folder", Value::from("/tmp")),
        ("gpu_mib", 0.into()),
        ("edits", 0.into()),
        ("changes", serde_json::json!([])),
        (
            "changes",
            serde_json::json!([good["changes"][0], good["changes"][0]]),
        ),
    ] {
        let mut x = good.clone();
        x[field] = bad;
        assert!(!check(&x));
    }
    for (field, bad) in [
        ("name", "c.py"),
        ("name", "../a.py"),
        ("diff", ""),
        ("sha256", "abc"),
    ] {
        let mut x = good.clone();
        x["changes"][0][field] = bad.into();
        assert!(!check(&x));
    }
}

fn channel(target: &vm::SshTarget) -> Result<Child, &'static str> {
    let mut cmd = Command::new("ssh");
    vm::apply_ssh_options(&mut cmd, target).map_err(|_| CHANNEL)?;
    let mut child = cmd
        .args([
            "-o",
            "StrictHostKeyChecking=yes",
            "127.0.0.1",
            "env",
            "-u",
            "SSH_CLIENT",
            "-u",
            "SSH2_CLIENT",
            "/bin/bash",
            "--norc",
            "-s",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| CHANNEL)?;
    if agent_channel_ready(&mut child, Duration::from_secs(12)).is_err() {
        let _ = child.kill();
        let _ = child.wait();
        return Err(CHANNEL);
    }
    Ok(child)
}

fn task(mut ssh: Child, req: &LocalCodeRequest) -> Result<LocalCodeResponse, &'static str> {
    let result = (|| {
        let body = serde_json::json!({"files":req.files,"task":req.task});
        let input = send(&mut ssh, &body, "")?;
        let output = host_command("250")?
            .stdin(ssh.stdout.take().ok_or(CHANNEL)?)
            .stdout(input)
            .stderr(Stdio::piped())
            .output()
            .map_err(|_| PLATFORM)?;
        if !output.status.success() {
            return Err(UNKNOWN);
        }
        receipt(&output.stderr, req)
    })();
    let _ = ssh.kill();
    let _ = ssh.wait();
    result
}

fn filename(name: &str) -> bool {
    name.strip_suffix(".py").is_some_and(|stem| {
        (1..=61).contains(&stem.len())
            && stem.as_bytes()[0].is_ascii_alphanumeric()
            && stem
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    })
}

fn hex_id(s: &str, len: usize) -> bool {
    s.len() == len
        && s.bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

fn proposal_id(path: &str) -> Option<&str> {
    path.strip_prefix("~/Creance/proposal-")
        .filter(|s| hex_id(s, 24))
}

fn valid(req: &LocalCodeRequest) -> bool {
    !req.instance.trim().is_empty()
        && !req.task.trim().is_empty()
        && !req.task.contains('\0')
        && req.task.chars().count() <= 1500
        && req.files.len() <= 4
        && req
            .files
            .iter()
            .enumerate()
            .all(|(index, name)| filename(name) && !req.files[..index].contains(name))
}

fn receipt(raw: &[u8], req: &LocalCodeRequest) -> Result<LocalCodeResponse, &'static str> {
    if raw.len() > 262144 || raw.first() != Some(&b'{') {
        return Err(UNKNOWN);
    }
    let Ok(r) = serde_json::from_slice::<LocalCodeResponse>(raw) else {
        let data = serde_json::from_slice::<Value>(raw).unwrap_or_default();
        return Err(match data["error"].as_str() {
            Some("runtime") => PLATFORM,
            Some("gpu") => "未确认 NVIDIA 显存加载，请检查驱动、CUDA 后端及剩余显存",
            Some("source") => {
                "请检查所选文件。仅支持来宾 ~/Creance 下的普通 Python 文件，每个最多 8 KiB，总计 16 KiB"
            }
            Some("cli") => "请先在来宾安装 OpenCode CLI 2.6.7",
            Some("edit") => "OpenCode 没有完成可验证的 Python 修改，请缩小任务后重试",
            _ => UNKNOWN,
        });
    };
    let mut seen = std::collections::HashSet::new();
    if proposal_id(&r.folder).is_none()
        || r.gpu_mib < 4096
        || r.changes.is_empty()
        || r.edits > 64
        || (r.edits as usize) < r.changes.len()
        || r.changes.iter().any(|c| {
            !seen.insert(&c.name)
                || c.diff.trim().is_empty()
                || !hex_id(&c.sha256, 64)
                || !(req.files.contains(&c.name) || req.files.is_empty() && c.name == "solution.py")
        })
    {
        return Err(UNKNOWN);
    }
    Ok(r)
}

fn open_guest(ctx: &ServeCtx, instance: &str) -> Result<Child, &'static str> {
    let permit = ctx.writer("local-code").map_err(|_| CHANNEL)?;
    let actual = running_instance(&ctx.profile).map_err(|_| "请先启动来宾环境")?;
    if actual != permit.instance || instance != actual {
        return Err(CHANNEL);
    }
    let target = vm::ssh_target(&ctx.profile, instance).map_err(|_| CHANNEL)?;
    // Hold the writer until the authenticated transport answers, not through inference.
    channel(&target)
}

pub(super) fn run(ctx: &ServeCtx, req: &LocalCodeRequest) -> (u16, Value) {
    let fail = |msg: &str| (409, api::error_json(msg));
    if !valid(req) {
        return (
            400,
            api::error_json(
                "请输入 1 至 1500 字的任务，最多选 4 个不同的 .py 文件，文件名限英文、数字、下划线和短横线",
            ),
        );
    }
    if !cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        return fail(PLATFORM);
    }
    let Ok(_busy) = BUSY.try_lock() else {
        return fail("已有 GPU 编程任务在进行");
    };
    let result = open_guest(ctx, &req.instance).and_then(|ssh| task(ssh, req));
    match result {
        Ok(result) if running_instance(&ctx.profile).as_ref() == Ok(&req.instance) => {
            (200, serde_json::json!(result))
        }
        Ok(_) => fail(UNKNOWN),
        Err(message) => fail(message),
    }
}

pub(super) fn adopt(ctx: &ServeCtx, req: &api::CodeAdoptRequest) -> (u16, Value) {
    let Some(id) = proposal_id(&req.folder).filter(|_| {
        !req.instance.trim().is_empty() && filename(&req.name) && hex_id(&req.sha256, 64)
    }) else {
        return (400, api::error_json("请从本轮预览中选择文件"));
    };
    let fail = |msg: &str| (409, api::error_json(msg));
    let mut ssh = match open_guest(ctx, &req.instance) {
        Ok(child) => child,
        Err(msg) => return fail(msg),
    };
    let body = serde_json::json!({"folder":req.folder,"name":req.name,"sha256":req.sha256});
    if send(&mut ssh, &body, "adopt").is_err() {
        let _ = ssh.kill();
        let _ = ssh.wait();
        return fail(CHANNEL);
    }
    let Ok(super::GuestWait::Done(out)) = super::wait_bounded(ssh, Duration::from_secs(15)) else {
        return fail(UNKNOWN);
    };
    if !out.status.success() || running_instance(&ctx.profile).as_ref() != Ok(&req.instance) {
        return fail(UNKNOWN);
    }
    let expected = format!("~/Creance/accepted-{id}-{}", req.name);
    match serde_json::from_slice::<api::CodeAdoptResponse>(&out.stdout) {
        Ok(accepted) if accepted.file == expected => (200, serde_json::json!(accepted)),
        _ => fail("无法确认采纳。请检查副本是否已存在、内容是否变化或磁盘是否可写"),
    }
}

fn host_command(seconds: &str) -> Result<Command, &'static str> {
    let mut cmd = Command::new("/usr/bin/timeout");
    cmd.args([
        "-k",
        "3",
        seconds,
        "/usr/bin/python3",
        "-IB",
        "-c",
        include_str!("../gpu-host.py"),
    ])
    .env_clear()
    .env("HOME", std::env::var_os("HOME").ok_or(PLATFORM)?)
    .env("PATH", "/usr/bin:/bin");
    Ok(cmd)
}

fn send(
    ssh: &mut Child,
    request: &Value,
    mode: &str,
) -> Result<std::process::ChildStdin, &'static str> {
    let quote = |s: &str| s.replace('\'', "'\\''");
    let mut input = ssh.stdin.take().ok_or(CHANNEL)?;
    writeln!(
        input,
        "CREANCE_TASK='{}' exec /usr/bin/python3 -IB -c '{}' {mode}",
        quote(&request.to_string()),
        quote(include_str!("../gpu-guest.py"))
    )
    .map_err(|_| CHANNEL)?;
    Ok(input)
}

pub(super) fn review_weight() -> (u16, Value) {
    let fail = |msg: &str| (409, api::error_json(msg));
    if !cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        return fail(PLATFORM);
    }
    let Ok(mut cmd) = host_command("180") else {
        return fail(PLATFORM);
    };
    if let Ok(out) = cmd.arg("verify").output() {
        if out.status.success() {
            if let Ok(state) = serde_json::from_slice::<api::HostWeightReview>(&out.stdout) {
                return (200, serde_json::json!(state));
            }
        } else if let Ok(err) = serde_json::from_slice::<Value>(&out.stdout) {
            match err["error"].as_str() {
                Some("busy") => return fail("主机正在处理模型文件，请稍后复核"),
                Some("python") => return fail("复核需要 Python 3.11 或更高版本"),
                _ => {}
            }
        }
    }
    fail("无法确认私有权重，请检查目录权限、文件是否变化或读取是否超时。原文件已保留。")
}

pub(super) fn host(request: Option<&api::HostInstallRequest>) -> (u16, Value) {
    let fail = |msg: &str| (409, api::error_json(msg));
    if !cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        return fail(PLATFORM);
    }
    let Ok(mut cmd) = host_command(if request.is_some() { "32400" } else { "15" }) else {
        return fail(PLATFORM);
    };
    if let Some(route) = request {
        // Only this invocation gets the selected route. Never accept a URL,
        // credentials or environment overrides from the workbench.
        cmd.args(["install", include_str!("../local-model-runtime.sh")]);
        cmd.arg(match route {
            api::HostInstallRequest::Direct(_) => "direct".to_owned(),
            api::HostInstallRequest::Loopback(proxy) => proxy.port.to_string(),
        });
    } else {
        cmd.arg("status");
    }
    let Ok(out) = cmd.output() else {
        return fail(PLATFORM);
    };
    if !out.status.success() {
        let value = serde_json::from_slice::<Value>(&out.stdout).unwrap_or_default();
        return fail(match value["error"].as_str() {
            Some("python") => "主机需要 Python 3.11 或更高版本才能校验权重，未开始下载",
            Some("route") => "主机下载方式无效，请重新选择",
            Some("storage") => "无法安全使用主机模型目录，请检查文件和目录权限。已有文件已保留",
            Some("space") => "主机空间不足，首次安装建议预留 10 GB",
            Some("gpu") => "主机未检测到可用 NVIDIA 显卡，请检查驱动",
            Some("runtime") => {
                "主机运行时安装失败，请检查所选下载方式能否访问 GitHub，并确认磁盘空间"
            }
            Some("download") => {
                "主机模型未下完或校验不符，请检查所选下载方式能否访问 Ollama 后重试"
            }
            Some("busy") => "主机已有下载任务，请刷新进度",
            _ => "主机模型状态未确认，请核对 Python 3.11 及以上版本并刷新",
        });
    }
    let Ok(mut status) = serde_json::from_slice::<api::HostModelStatus>(&out.stdout) else {
        return fail(PLATFORM);
    };
    if status.free_mib > status.total_mib
        || request.is_some() && !(status.runtime && status.weight && !status.busy)
    {
        return fail("主机模型未就绪，请刷新检查");
    }
    status.recommendation = if status.total_mib == 0 {
        "未检测到 NVIDIA 显卡。可在来宾用 CPU 运行 0.5B 对话模型"
    } else if status.free_mib < 6144 {
        "建议先释放显存，7B 编程建议至少留出 6 GiB 空闲显存"
    } else {
        "建议使用 Qwen2.5 7B 编程，任务开始时会复核权重和显存"
    }
    .into();
    (200, serde_json::json!(status))
}
