//! Fixed guest-only catalog. Only installation needs the live egress lease.
use super::{ServeCtx, guest_exec, install_binding, running_instance};
use crate::api::{self, LocalModelInfo, LocalModelsResponse};
use serde::Deserialize;
use serde_json::Value;
use std::time::Duration;

// Exact registry.ollama.ai/v2/library/qwen2.5/manifests/<tag> digests.
// Last field is the per-profile OpenCode service port. The desktop leaves
// that service running on exit, independently of Ollama.
const CATALOG: [(&str, &str, &str, &str, u16); 3] = [
    (
        "qwen2.5:0.5b-instruct",
        "Qwen2.5 0.5B",
        "约 398 MB",
        "a8b0c51577010a279d933d14c2a8ab4b268079d44c5c8830c0a93900f1827c67",
        21431,
    ),
    (
        "qwen2.5:1.5b-instruct",
        "Qwen2.5 1.5B",
        "约 986 MB",
        "65ec06548149b04c096a120e4a6da9d4017ea809c91734ea5631e89f96ddc57b",
        21432,
    ),
    (
        "qwen2.5:7b-instruct",
        "Qwen2.5 7B",
        "约 4.7 GB",
        "845dbda0ea48ed749caafd9e6037047aa19acfcfd82e704d7ca97d631a0b697e",
        21433,
    ),
];

#[cfg(test)]
#[test]
fn desktop_profiles_do_not_contend_for_the_default_service_port() {
    let ports: std::collections::BTreeSet<_> = CATALOG.iter().map(|m| m.4).collect();
    assert_eq!(ports.len(), CATALOG.len());
    assert!(!ports.contains(&49374) && !ports.contains(&11439));
    for port in ports {
        assert!(session_setup().contains(&format!(",{port}]")));
    }
}

fn known(id: &str) -> bool {
    CATALOG.iter().any(|m| m.0 == id)
}

// All arguments come from this module, never an unchecked HTTP field.
fn helper(action: &str, id: &str) -> String {
    let entries: std::collections::BTreeMap<_, _> =
        CATALOG.iter().map(|m| (m.0, (m.3, m.4))).collect();
    let catalog = serde_json::to_string(&entries).unwrap();
    let config =
        include_str!("../../../../docs/examples/opencode-local.json").replace('\'', "'\\''");
    format!(
        "/usr/bin/python3 -IB - '{action}' '{id}' '{catalog}' '{config}' <<'CREANCE_MODEL_PY'\n{}\nCREANCE_MODEL_PY\n",
        include_str!("../local-models.py")
    )
}

pub(crate) fn session_setup() -> String {
    // Keep the inherited PATH so the CLI already detected in ~/.opencode/bin
    // remains reachable. A missing selected provider must never fall back online.
    format!(
        r#"if [ -e "$HOME/.local/share/creance/models/selected" ] || [ -L "$HOME/.local/share/creance/models/selected" ]; then
    creance_model=$(
{}
    ) || {{ echo '本地模型不可用，请在工作台重新加载或恢复原配置。' >&2; exit 1; }}
    export HOME="$HOME/.local/share/creance/models/profiles/$creance_model"
    export XDG_CONFIG_HOME="$HOME/.config" XDG_DATA_HOME="$HOME/.local/share"
    export XDG_STATE_HOME="$HOME/.local/state" XDG_CACHE_HOME="$HOME/.cache"
    export OPENCODE_DISABLE_FREE_MODELS=1 OPENCODE_DISABLE_MODELS_FETCH=1 OPENCODE_CONFIG_PROJECT_DISABLE=1
    export OPENCODE_DISABLE_CLAUDE_CODE=1 OPENCODE_DISABLE_AUTOUPDATE=1 OPENCODE_DISABLE_SHARE=1
    export OPENCODE_DISABLE_DEFAULT_PLUGINS=1 OPENCODE_DISABLE_LSP_DOWNLOAD=1 DO_NOT_TRACK=1
    unset OPENCODE_CONFIG OPENCODE_CONFIG_CONTENT OPENCODE_CONFIG_DIR
fi
"#,
        helper("launch", "")
    )
}

fn script(action: &str, id: &str, seconds: u64) -> String {
    let setup = if action == "install" {
        include_str!("../local-model-runtime.sh")
    } else {
        ""
    };
    let install = if action == "install" {
        r#"
root="$HOME/.local/share/creance/models"
mkdir -p "$root"
exec 8<"$root"
flock -n 8 || exit 41
if ! test -x "$root/runtime/bin/ollama" && ! test -x /usr/bin/ollama && ! test -x /usr/local/bin/ollama; then
    install_local_runtime || exit 42
fi
"#
    } else {
        ""
    };
    format!(
        r#"exec /usr/bin/env -i HOME="$HOME" PATH=/usr/bin:/bin LC_ALL=C.UTF-8 /usr/bin/timeout -k 3 {seconds} /bin/bash --norc -s <<'CREANCE_MODELS'
set -euo pipefail
umask 077
{setup}
{install}
{}
CREANCE_MODELS
"#,
        helper(action, id)
    )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Receipt {
    runtime: bool,
    runtime_cached_mib: u32,
    selected: String,
    installed: Vec<String>,
    loaded: std::collections::BTreeMap<String, Option<u64>>,
}

fn parse(bytes: &[u8], action: &str, id: &str) -> Option<LocalModelsResponse> {
    let r: Receipt = serde_json::from_slice(bytes).ok()?;
    let installed = |key: &str| r.installed.iter().any(|s| s == key);
    if (!r.selected.is_empty() && !known(&r.selected))
        || r.installed.iter().any(|m| !known(m))
        || r.loaded.keys().any(|m| !installed(m))
        || (action != "status" && !id.is_empty() && !(r.runtime && installed(id)))
        || (action == "select"
            && (r.selected != id || (!id.is_empty() && !r.loaded.contains_key(id))))
    {
        return None;
    }
    let models = CATALOG
        .iter()
        .map(|&(key, name, size, _, _)| LocalModelInfo {
            id: key.into(),
            name: name.into(),
            size: size.into(),
            installed: installed(key),
            acceleration: match r.loaded.get(key) {
                None => "未加载".into(),
                Some(None) => "未知".into(),
                Some(Some(0)) => "CPU".into(),
                Some(Some(bytes)) => format!("GPU · {} MiB 显存", bytes.div_ceil(1024 * 1024)),
            },
        })
        .collect();
    Some(LocalModelsResponse {
        runtime: r.runtime,
        runtime_cached_mib: r.runtime_cached_mib,
        selected: r.selected,
        models,
    })
}

pub(super) fn run(ctx: &ServeCtx, action: &str, id: &str) -> (u16, Value) {
    let error = |msg: &str| (409, api::error_json(msg));
    if (!id.is_empty() && !known(id)) || (action == "install" && id.is_empty()) {
        return (400, api::error_json("请选择列表中的本地模型"));
    }
    let Ok(instance) = running_instance(&ctx.profile) else {
        return error("请先启动来宾环境");
    };
    let binding = if action == "install" {
        let Some(binding) = install_binding(ctx) else {
            return error("请先验证来宾网络出口再下载");
        };
        Some(binding)
    } else {
        None
    };
    // Serialize offline selection with stop/switch. Installation uses the
    // existing short-lived writer and authenticated generation handshake.
    let _target = if action == "select" {
        match ctx.writer("model-select") {
            Ok(t) if t.instance == instance => Some(t),
            _ => return error("环境正在变化，请重新检查"),
        }
    } else {
        None
    };
    let budget = match action {
        // At 250 kB/s the largest catalog entry + runtime takes over 7 h.
        // Only the authenticated channel setup holds the lifecycle permit.
        "install" => 9 * 3600,
        "select" => 120,
        _ => 20,
    };
    let script = script(action, id, budget - 5);
    let Ok(out) = guest_exec(
        ctx,
        &script,
        Duration::from_secs(budget),
        binding.as_ref(),
        None,
    ) else {
        return error("来宾未确认模型操作，请先刷新状态");
    };
    if running_instance(&ctx.profile).as_ref() != Ok(&instance)
        || binding.is_some() && install_binding(ctx) != binding
    {
        return error("环境或网络已变化，请重新检查模型状态");
    }
    if !out.status.success() {
        return error(match out.status.code() {
            Some(41) => "另一项模型操作正在进行，请稍后刷新",
            Some(42) => {
                "Ollama 安装失败，请检查网络、架构及可用空间（约需 5 GiB），重试会复用有效的下载缓存"
            }
            Some(43) => "模型下载未完成或校验不符，请检查网络、空间和模型版本",
            Some(44) => "本地模型未就绪，请检查内存、运行时和来宾端口 11439",
            Some(45) => "本地模型配置已更改或不可写，已保留文件，请检查后重试",
            _ => "操作未确认，请刷新模型状态后再决定是否重试",
        });
    }
    match parse(&out.stdout, action, id) {
        Some(status) => (200, api::json(&status)),
        None => error("模型回执不完整，请刷新状态"),
    }
}
