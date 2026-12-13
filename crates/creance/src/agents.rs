//! 声明式 agent 注册表（0.8.5 工作台）：左侧面板的数据源。
//! 设计原则（PRODUCT-DEEP-0.8）：接入点是数据不是逐 agent 工程——
//! cli 类 = 安装命令 + 启动命令；desktop 类 = Xvnc 应用通道；
//! web 类 = 内置浏览器。懒安装：点图标=装，再点=开。
//!
//! 安全纪律：install/launch 命令在 guest 内执行（经 ssh 通道），
//! 永远不在 host 执行；命令模板是编译期常量不是用户输入，无注入面。

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AgentEntry {
    pub id: &'static str,
    pub name: &'static str,
    /// cli | desktop | web
    pub kind: &'static str,
    /// guest 内检测是否已安装的命令（which/存在性检查）
    pub detect: &'static str,
    /// guest 内安装命令（bash -c 执行）；空=需手工安装，UI 给指引
    pub install: &'static str,
    /// guest 内启动命令；cli 类在终端里跑，desktop 类经 Xvnc 通道
    pub launch: &'static str,
    /// 接入依据（开源/官方 linux 版），UI 存疑时给用户看
    pub note: &'static str,
}

/// An installer is fetched before it runs, and has to be a script before
/// bash sees it: on an intercepting network an installer URL answered with
/// a web page, which the old `curl … | bash` ran word for word (S1). What
/// an earlier download left behind is removed first, so a download that
/// fails can never hand bash yesterday's file.
macro_rules! installer {
    ($url:literal) => {
        concat!(
            "f=\"$HOME/.cache/creance/install.sh\"; rm -f \"$f\"; ",
            "mkdir -p \"$HOME/.cache/creance\" && ",
            "curl -fsSL --connect-timeout 30 -m 120 -o \"$f\" ", $url, " && ",
            "{ head -n 1 \"$f\" | grep -q \"^#!\" || ",
            "{ echo \"creance: 安装地址返回的不是脚本，已拒绝执行\" >&2; false; }; } && ",
            "bash \"$f\""
        )
    };
}

/// 首期内置注册表。核实口径（2026-11-27 联网核实）：
/// 全部开源或有官方 Linux 渠道；star 数为那时值。
pub const REGISTRY: &[AgentEntry] = &[
    AgentEntry {
        id: "claude-code",
        name: "Claude Code",
        kind: "cli",
        detect: "which claude",
        install: installer!("https://claude.ai/install.sh"),
        launch: "claude",
        note: "官方 CLI；OAuth 授权走内置浏览器通道",
    },
    AgentEntry {
        id: "codex",
        name: "Codex CLI",
        kind: "cli",
        detect: "which codex",
        install: "npm install -g @openai/codex",
        launch: "codex",
        note: "开源（openai/codex）",
    },
    AgentEntry {
        id: "opencode",
        name: "opencode",
        kind: "cli",
        detect: "which opencode",
        install: installer!("https://opencode.ai/install"),
        launch: "opencode",
        note: "开源（sst/opencode）",
    },
    AgentEntry {
        id: "gemini-cli",
        name: "Gemini CLI",
        kind: "cli",
        detect: "which gemini",
        install: "npm install -g @google/gemini-cli",
        launch: "gemini",
        note: "开源（google-gemini/gemini-cli）",
    },
    AgentEntry {
        id: "aider",
        name: "aider",
        kind: "cli",
        detect: "which aider",
        install: "pip install aider-chat || pipx install aider-chat",
        launch: "aider",
        note: "开源（paul-gauthier/aider）",
    },
    AgentEntry {
        id: "goose",
        name: "goose",
        kind: "cli",
        detect: "which goose",
        install: installer!("https://github.com/block/goose/releases/latest/download/install.sh"),
        launch: "goose",
        note: "开源（block/goose）",
    },
    AgentEntry {
        id: "antigravity",
        name: "Antigravity",
        kind: "desktop",
        detect: "test -d /opt/antigravity || which antigravity",
        install: "",
        launch: "antigravity",
        note: "官方 Linux 桌面版；需手工装一次。若提示未装而实际已装，可能是老 provision 缺桌面资产——重建环境",
    },
    AgentEntry {
        id: "browser",
        name: "浏览器",
        kind: "web",
        // web/desktop 类检测的是串流基础设施而非应用二进制——
        // 缺基础设施=老 provision，错误文案指向重建环境而非手工安装
        // -f 而非 -x：调用永远经 `sh <script>` 不需要执行位
        // （0.8.9 实测：旧 provision chmod 漏了它，-x 误杀所有老 guest）
        detect: "test -f /usr/local/bin/creance-oauth",
        install: "",
        launch: "chromium",
        note: "内置浏览器通道——OAuth 授权与网页访问",
    },
    AgentEntry {
        id: "terminal",
        name: "终端",
        kind: "cli",
        detect: "true",
        install: "",
        launch: "bash",
        note: "guest 内的裸 shell",
    },
    AgentEntry {
        id: "kiro",
        name: "Kiro CLI",
        kind: "cli",
        detect: "which kiro-cli",
        install: installer!("https://cli.kiro.dev/install"),
        launch: "kiro-cli",
        note: "亚马逊官方 CLI；Linux glibc 2.34+ / musl 有官方安装器（2026-12 核实）",
    },
];

pub fn registry_json() -> serde_json::Value {
    serde_json::json!(
        REGISTRY
            .iter()
            .map(|a| serde_json::json!({
                "id": a.id, "name": a.name, "kind": a.kind,
                "installable": !a.install.is_empty(), "note": a.note,
            }))
            .collect::<Vec<_>>()
    )
}

pub fn find(id: &str) -> Option<&'static AgentEntry> {
    REGISTRY.iter().find(|a| a.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_ids_unique_and_kinds_valid() {
        let mut seen = std::collections::HashSet::new();
        for a in REGISTRY {
            assert!(seen.insert(a.id), "dup id {}", a.id);
            assert!(matches!(a.kind, "cli" | "desktop" | "web"));
            assert!(!a.launch.is_empty());
            assert!(!a.detect.is_empty());
        }
    }

    #[test]
    fn commands_carry_no_shell_interpolation_points() {
        // 安装/启动命令是常量模板；若未来支持参数化，必须走 argv 而非拼接
        for a in REGISTRY {
            assert!(
                !a.install.contains("${"),
                "{} install has interpolation",
                a.id
            );
            assert!(
                !a.launch.contains("${"),
                "{} launch has interpolation",
                a.id
            );
        }
    }

    #[test]
    fn installers_refuse_what_is_not_a_script() {
        // S1, executed: each fetched installer runs under the workbench's
        // own prefix, with a `curl` that hands out whatever the network
        // hands out.
        let dir = std::env::temp_dir().join(format!("creance-install-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("bin")).unwrap();
        let curl = dir.join("bin/curl");
        // The stand-in for curl is bounded: an installer that does not
        // download to a file (`curl … | bash`) gets a refusal from it, never
        // a standstill.
        std::fs::write(
            &curl,
            "#!/bin/sh\nwhile [ $# -gt 0 ] && [ \"$1\" != -o ]; do shift; done\n\
             [ $# -gt 0 ] || exit 2\nshift\n\
             [ \"$CREANCE_TEST_PAYLOAD\" != FAIL ] || exit 22\n\
             printf '%s\\n' \"$CREANCE_TEST_PAYLOAD\" > \"$1\"\n",
        )
        .unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&curl, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let marker = dir.join("ran");
        let fetched = dir.join(".cache/creance/install.sh");
        let run = |payload: &str, command: &str| {
            // The command runs under an alarm: one that never returns must
            // not pin the suite (a first stand-in for curl did exactly that).
            std::process::Command::new("perl")
                .args(["-e", "alarm shift; exec @ARGV", "30", "bash", "-s"])
                .env(
                    "PATH",
                    format!(
                        "{}:{}",
                        dir.join("bin").display(),
                        std::env::var("PATH").unwrap()
                    ),
                )
                .env("HOME", &dir)
                .env("CREANCE_TEST_PAYLOAD", payload)
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped())
                .spawn()
                .and_then(|mut child| {
                    use std::io::Write as _;
                    child.stdin.take().unwrap().write_all(command.as_bytes())?;
                    child.wait_with_output()
                })
                .unwrap()
        };
        let fetched_installers: Vec<&AgentEntry> = REGISTRY
            .iter()
            .filter(|a| a.install.contains("curl"))
            .collect();
        assert_eq!(fetched_installers.len(), 4, "one per fetched installer");
        for agent in fetched_installers {
            let command = format!("set -eo pipefail; {}", agent.install);
            let run = |payload: &str| run(payload, &command);
            let _ = std::fs::remove_file(&marker);
            // The walkthrough's network: the URL answers with a web page.
            // It is shaped so that bash would run it — the refusal has to
            // be the shebang check's, not a parse error's.
            let page = run(&format!(
                "touch '{}' # no shebang: an intercept page, not a script\n",
                marker.display()
            ));
            assert!(
                !page.status.success(),
                "{} ran what it was handed",
                agent.id
            );
            assert!(
                String::from_utf8_lossy(&page.stderr).contains("已拒绝执行"),
                "{}: {:?}",
                agent.id,
                page.stderr
            );
            assert!(!marker.exists(), "{} ran what it was handed", agent.id);
            // A script runs.
            let script = run(&format!("#!/bin/sh\ntouch '{}'\n", marker.display()));
            assert!(
                script.status.success(),
                "{} refused a script: {:?} / {:?}",
                agent.id,
                script.stdout,
                script.stderr
            );
            assert!(marker.exists(), "{}: the script did not run", agent.id);
            assert!(fetched.exists());
            // A download that fails leaves nothing behind for the next
            // attempt to run.
            let failed = run("FAIL");
            assert!(!failed.status.success(), "{}", agent.id);
            assert!(!fetched.exists(), "{} kept yesterday's download", agent.id);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
