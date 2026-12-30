//! 声明式 agent 注册表（0.8.5 工作台）：左侧面板的数据源。
//! 设计原则（PRODUCT-DEEP-0.8）：接入点是数据不是逐 agent 工程——
//! cli 类 = 安装命令 + 启动命令；desktop 类 = Xvnc 应用通道；
//! web 类 = 内置浏览器。八个 CLI 可按需安装与更新，三款原生客户端可按需安装。
//!
//! 安全纪律：install/launch 命令在 guest 内执行（经 ssh 通道），
//! 永远不在 host 执行；命令模板是编译期常量不是用户输入，无注入面。
//!
//! 对齐客体实况（F-153）：安装脚本把命令放在会话用户的主目录下
//! （`~/.local/bin`、`~/.opencode/bin`），而客体里没有哪种 shell 的 PATH
//! 带这些目录。检测和启动都先把它们放到 PATH 前面，否则装完了面板照样
//! 说「未安装」。新增条目也不依赖来宾预装 npm 或 pip。

use serde::Serialize;

/// Under the session user's home, in front of the PATH: where every
/// CLI installer here puts its command except opencode, which has a directory
/// of its own.
const AGENT_HOME_BIN: &str = ".local/bin";
const LOCAL_BIN: &[&str] = &[AGENT_HOME_BIN];
const OPENCODE_BIN: &str = ".opencode/bin";
/// Every directory an installer here uses: what the bare terminal is
/// given, so what the panel installed can be typed there too.
const EVERY_HOME_BIN: &[&str] = &[AGENT_HOME_BIN, OPENCODE_BIN];

#[derive(Clone, Debug, Serialize)]
pub struct AgentEntry {
    pub id: &'static str,
    pub name: &'static str,
    /// cli | desktop | web
    pub kind: &'static str,
    /// guest 内检测是否已安装的命令（which/存在性检查）
    pub detect: &'static str,
    /// guest 内安装命令（bash -c 执行）；空=需手工安装，UI 给指引
    pub install: &'static str,
    /// Explicit vendor or verified bundle update, empty = not supported.
    pub update: &'static str,
    /// guest 内启动命令；cli 类在终端里跑，desktop 类经 Xvnc 通道
    pub launch: &'static str,
    /// 接入依据（开源/官方 linux 版），UI 存疑时给用户看
    pub note: &'static str,
    /// 安装脚本把命令放在 `$HOME` 下的哪些目录。面板的检测和工作台终端的
    /// 启动都把它们依次排在系统 PATH 前面——跟 Ubuntu 的 `~/.profile` 一个
    /// 次序。空的 = 只用通道给的 PATH。
    pub home_bins: &'static [&'static str],
}

impl AgentEntry {
    /// `PATH="…:$PATH"`：`home_bins` 依次排在通道给的 PATH 前面。给 sh
    /// 当前缀、给 env 当参数都行。没有 `home_bins` 的项是 `None`。
    pub fn path_assignment(&self) -> Option<String> {
        (!self.home_bins.is_empty()).then(|| {
            let dirs = self
                .home_bins
                .iter()
                .map(|dir| format!("$HOME/{dir}"))
                .collect::<Vec<_>>()
                .join(":");
            format!("PATH=\"{dirs}:$PATH\"")
        })
    }

    /// 面板问客体「装了没有」用的脚本：这一项自己的检查，跑在上面那条
    /// PATH 上。
    pub fn detect_script(&self) -> String {
        if self.kind == "desktop" && !self.install.is_empty() {
            return self.detect_managed_desktop();
        }
        match self.path_assignment() {
            Some(path) => format!("{path}; {}", self.detect),
            None => self.detect.to_owned(),
        }
    }

    /// Match the allowlist in the guest installer's PROGRAMS. A launcher
    /// alone cannot prove that its native program and sidecar are present.
    fn detect_managed_desktop(&self) -> String {
        let programs: &[&str] = match self.id {
            "claude-desktop" => &["usr/lib/claude-desktop/claude-desktop"],
            "chatgpt" => &["usr/lib/chatgpt/codex-launcher", "usr/lib/chatgpt/ChatGPT"],
            "opencode-desktop" => &["usr/bin/opencode", "usr/share/opencode/opencode-cli"],
            _ => return "false".into(),
        };
        let checks = programs
            .iter()
            .map(|p| format!(r#"test ! -L "$app/{p}" && test -f "$app/{p}" && test -x "$app/{p}""#))
            .collect::<Vec<_>>()
            .join(" &&\n    ");
        format!(
            r#"if {}; then
    desktop_exec="{}"
else
    app="/var/lib/creance-desktops/{}"
    desktop_exec="$app/launch"
    test ! -L "$app" && test -d "$app" &&
    test -L "$desktop_exec" && test "$(readlink "$desktop_exec")" = "{primary}" &&
    test "$desktop_exec" -ef "$app/{primary}" &&
    {checks}
fi"#,
            self.detect,
            self.launch,
            self.id,
            primary = programs[0],
        )
    }

    /// Inspect the same launcher as dispatch. Never execute a desktop app to
    /// obtain a version. Older guest images have no receipt or update client.
    pub(crate) fn desktop_inventory_script(&self) -> String {
        let detect = self.detect_script();
        if self.install.is_empty() {
            return format!("( {detect} ) >/dev/null || exit 1\necho system\n");
        }
        let available = if self.update.is_empty() {
            "false"
        } else {
            "test -x /usr/local/lib/creance-desktop/update-v1 && test -S /run/creance-desktop.sock"
        };
        format!(
            r#"app=
{{ {detect}; }} >/dev/null || exit 1
if [ -z "$app" ]; then
    echo system
else
    version=-
    capable=no
    record="$app/.creance-version"
    if [ -f "$record" ] && [ ! -L "$record" ] &&
        [ "$(stat -c %a:%u "$record")" = "644:$(stat -c %u "$app")" ] &&
        [ "$(stat -c %s "$record")" -le 33 ] && IFS= read -r value < "$record" &&
        [[ "$value" =~ ^[0-9]{{1,10}}\.[0-9]{{1,10}}\.[0-9]{{1,10}}$ ]] &&
        [ "$(stat -c %s "$record")" -eq "$(( ${{#value}} + 1 ))" ]; then
        version=$value
        if {available}; then capable=yes; fi
    fi
    printf 'managed %s %s\n' "$version" "$capable"
fi
"#
        )
    }

    /// One guest-side critical section across clients and SSH timeouts.
    /// Keep the directory descriptor open until the installer has returned.
    /// A successful exit without a command on the launch PATH is a failure.
    pub(crate) fn install_script(&self) -> String {
        if self.kind == "desktop" && !self.install.is_empty() {
            return format!(
                r#"{}{}
if ! ( {detect} ) >/dev/null; then
    test -x /usr/local/lib/creance-desktop/request || {{ echo 'creance: 来宾缺少桌面安装组件。请保留当前环境，另建来宾安装，或继续使用已有系统安装和 CLI。' >&2; exit 1; }}
    {} </dev/null
fi
( {detect} ) >/dev/null || {{ echo 'creance: 未确认桌面安装结果，请重新检查' >&2; exit 1; }}
echo 'ready {}'
"#,
                creance_vm::toolchain::TRUSTED_PATH_PREAMBLE,
                AGENT_LOCK,
                self.install,
                self.id,
                detect = self.detect_script(),
            );
        }
        // Keep vendor output off the receipt channel. Only a successful
        // lookup of this CLI on its launch PATH can emit its receipt.
        format!(
            r#"{}{}
if ! ( {detect} ) >/dev/null; then
    work="$(mktemp -d "$HOME/.cache/creance/work.XXXXXXXX")"
    trap 'rm -rf -- "$work"' EXIT
    (
    cd "$work"
    {}
    ) >&2 </dev/null
    ( {detect} ) >/dev/null || {{ echo 'creance: 安装后找不到可执行命令，请检查安装目录' >&2; exit 1; }}
fi
echo 'ready {}'
"#,
            creance_vm::toolchain::TRUSTED_PATH_PREAMBLE,
            AGENT_LOCK,
            self.install,
            self.id,
            detect = self.detect_script(),
        )
    }

    /// An explicit update shares the install lock and verifies the actual
    /// command before and after. Never attempt an administrator install.
    pub(crate) fn update_script(&self) -> String {
        if self.kind == "desktop" && !self.update.is_empty() {
            return format!(
                r#"{}{}
[ "$(sh /usr/local/bin/creance-oauth status)" = down ] || {{ echo 'creance: 请先保存工作并结束共享桌面会话再更新' >&2; exit 1; }}
managed_version() {{
    local result source version enabled
    result="$({inventory})" || return 1
    read -r source version enabled <<< "$result"
    [ "$source" = managed ] && [ "$enabled" = yes ] || return 1
    printf '%s\n' "$version"
}}
before="$(managed_version)" || {{ echo 'creance: 未确认受管安装或更新服务，保留现有版本' >&2; exit 1; }}
receipt="$({} </dev/null)"
after="$(managed_version)" && [ "$receipt" = "$before $after" ] || {{ echo 'creance: 更新结果未确认，请重新检查' >&2; exit 1; }}
printf '%s\n%s\n' "$before" "$after"
"#,
                creance_vm::toolchain::TRUSTED_PATH_PREAMBLE,
                AGENT_LOCK,
                self.update,
                inventory = self.desktop_inventory_script(),
            );
        }
        let path = self
            .path_assignment()
            .expect("updatable CLI has a home PATH");
        // Copilot also prints a second line explaining how to update.
        // Keep only its banner and preserve the command status via pipefail.
        let version_filter = if self.id == "copilot" {
            " | /usr/bin/sed -n '1p'"
        } else {
            ""
        };
        format!(
            r#"{}{}
if ! ( {detect} ) >/dev/null; then
    echo 'creance: 请先安装 Agent' >&2; exit 1
fi
work="$(mktemp -d "$HOME/.cache/creance/work.XXXXXXXX")"
trap 'rm -rf -- "$work"' EXIT
(
cd "$work"
{}
agent_version() {{
    local agent
    agent="$(command -v {})" || return 1
    case "$agent" in
        "$HOME"/.local/bin/*|"$HOME"/.opencode/bin/*) "$agent" --version{version_filter} ;;
        *) echo 'creance: 仅更新用户目录中的 Agent' >&2; return 1 ;;
    esac
}}
before="$(agent_version)"
( {} ) >&2 </dev/null
hash -r
( {detect} ) >/dev/null || {{ echo 'creance: 更新后找不到可执行命令，请检查安装目录' >&2; exit 1; }}
after="$(agent_version)"
printf '%s\n%s\n' "$before" "$after"
)
"#,
            creance_vm::toolchain::TRUSTED_PATH_PREAMBLE,
            AGENT_LOCK,
            path,
            self.launch,
            self.update,
            detect = self.detect_script(),
        )
    }

    /// The guest alone owns the display. A launcher may hand off to a running
    /// instance and exit cleanly. A receipt never asserts window visibility.
    pub(crate) fn desktop_script(&self) -> Option<String> {
        if self.kind != "desktop" {
            return None;
        }
        Some(format!(
            r#"{}{}[ "$(sh /usr/local/bin/creance-oauth status)" = up ] || exit 1
{{ {}; }} >/dev/null || exit 1
set --
{desktop_session}
{utf8}DISPLAY=:99 /usr/bin/setsid {} "$@" 9<&- </dev/null >/dev/null 2>&1 &
pid=$!
/bin/sleep 1 || exit 1
kill -0 "$pid" 2>/dev/null || wait "$pid" || exit 1
echo dispatched
"#,
            creance_vm::toolchain::TRUSTED_PATH_PREAMBLE,
            AGENT_LOCK,
            self.detect_script(),
            if self.install.is_empty() {
                self.launch
            } else {
                r#""$desktop_exec""#
            },
            desktop_session = self.session_setup(),
            utf8 = creance_vm::provision::SESSION_UTF8,
        ))
    }

    /// 工作台终端最后执行的那一段（sh 源码）：在同一条 PATH 上找到命令，
    /// 然后 `exec`——shell 被替换掉，关掉终端就是结束它，后面不留东西。
    pub fn start(&self) -> String {
        // Official, per-process preferences. Do not change the user's
        // settings, managed policy, security checks or update channel.
        // Recheck at exec time too. The system OpenCode may be the GUI.
        format!(
            "{{ {}; }} >/dev/null || exit 1; {}exec {}",
            self.detect_script(),
            self.session_setup(),
            self.launch
        )
    }

    fn session_setup(&self) -> String {
        match self.id {
            "claude-desktop" => include_str!("claude-session.sh").into(),
            "claude-code" => "export DISABLE_TELEMETRY=1 DISABLE_ERROR_REPORTING=1 DISABLE_FEEDBACK_COMMAND=1 CLAUDE_CODE_DISABLE_FEEDBACK_SURVEY=1 CLAUDE_CODE_DISABLE_OFFICIAL_MARKETPLACE_AUTOINSTALL=1; ".into(),
            "opencode" | "opencode-desktop" => crate::serve::local_models::session_setup(),
            _ => String::new(),
        }
    }

    /// These options are interpreted by the guest's own CLI, after SSH.
    /// No host bridge, persistent settings, or caller-supplied arguments.
    pub(crate) fn start_with_magpie(&self) -> Option<String> {
        let args = match self.id {
            "claude-code" => {
                r#"--strict-mcp-config --mcp-config '{"mcpServers":{"creance_magpie":{"type":"http","url":"http://127.0.0.1:3425/mcp/magpie/hub/claude"}}}'"#
            }
            "codex" => {
                r#"-c 'mcp_servers.creance_magpie.url="http://127.0.0.1:3425/mcp/magpie/hub/codex"'"#
            }
            _ => return None,
        };
        let local = r#"export NO_PROXY="127.0.0.1${NO_PROXY:+,$NO_PROXY}" no_proxy="127.0.0.1${no_proxy:+,$no_proxy}""#;
        Some(format!("{local}; {} {args}", self.start()))
    }
}

const AGENT_LOCK: &str = r#"set -eo pipefail
umask 077
mkdir -p "$HOME/.cache/creance"
exec 9<"$HOME/.cache/creance"
flock -n 9 || { echo 'creance: 安装或更新忙，稍后重新检查' >&2; exit 1; }
"#;

/// Vendor scripts are fetched before they run and checked for a shell header before
/// bash sees it: on an intercepting network an installer URL answered with
/// a web page, which the old `curl … | bash` ran word for word (S1). Each
/// install downloads into a file of its own and takes it away however it
/// ends. A download that fails can never hand bash yesterday's file, and
/// a retry cannot cut the file out from under an install that is still
/// running in the guest: the workbench gives up on a stalled install, the
/// guest does not (F-154).
///
/// The download itself takes no setting from the session user (F-172):
/// no `~/.curlrc`, no proxy variable. The panel reads the installer's last
/// words for its hint, and a curlrc pointing at a dead port used to let
/// the session user choose which network error it was shown. Vendor code
/// can make further requests of its own.
macro_rules! download {
    ($url:literal) => {
        download!($url, "67108864")
    };
    ($url:literal, $max_bytes:literal) => {
        concat!(
            "mkdir -p \"$HOME/.cache/creance\" && ",
            "f=\"$(mktemp \"$HOME/.cache/creance/install.XXXXXXXX\")\" && ",
            "trap 'rm -f \"$f\"' EXIT && ",
            "curl -q --noproxy '*' -fsSL --proto '=https' --proto-redir '=https' ",
            "--max-filesize ",
            $max_bytes,
            " --connect-timeout 30 -m 120 -o \"$f\" ",
            $url
        )
    };
}

macro_rules! shell_installer {
    ($url:literal) => {
        shell_installer!($url, r#"bash "$f""#)
    };
    ($url:literal, $run:expr) => {
        concat!(
            download!($url),
            r#" && { head -n 1 "$f" | grep -Eq '^#![[:blank:]]*(/bin/(ba)?sh|/usr/bin/env (ba)?sh)[[:space:]]*$' ||
{ echo 'creance: 安装地址返回的不是 shell 脚本，已拒绝执行' >&2; false; }; } && "#,
            $run
        )
    };
}

// Official @github/copilot Linux platform packages. SHA-512 pins are the
// decoded dist.integrity values for 1.0.129 from registry.npmjs.org.
// These packages include their runtime and need a larger download budget
// than the JS bundle. Never invoke a package manager or change shell files.
const COPILOT_INSTALL: &str = concat!(
    r#"case "$(uname -m)" in
    x86_64) arch=x64; sha=d4b70314bcdf91c2118462b89f268f2da0128dbdbc4c7c2577e43564b2e28552f5a24d408d1934cbb051cef56f69e7d09ddd670d30326c0baaffafd71aac3c47 ;;
    aarch64|arm64) arch=arm64; sha=e649309e7116c339f3682e8173fef9f9af4ae8a417b366cf9a2df481ae1c762ca9f400229e5ba1ddec2740babb42ceb9535302f11a3c1d0139ebe2f00ccbe664 ;;
    *) echo 'creance: Copilot CLI 仅支持 Linux x64 和 arm64' >&2; exit 1 ;;
esac
link="$HOME/.local/bin/copilot"
test ! -e "$link" && test ! -L "$link" ||
{ echo 'creance: 已有 copilot 入口，请检查后再安装' >&2; exit 1; }
"#,
    download!(
        r#""https://registry.npmjs.org/@github/copilot-linux-$arch/-/copilot-linux-$arch-1.0.129.tgz""#,
        "268435456"
    ),
    r#" && printf '%s  %s\n' "$sha" "$f" | sha512sum -c - ||
{ echo 'creance: Copilot 下载或校验失败，已拒绝执行' >&2; exit 1; }
mkdir -p "$HOME/.local/bin" "$HOME/.local/share/creance"
d="$(mktemp -d "$HOME/.local/share/creance/copilot.XXXXXXXX")"
bin="$d/package/copilot"
if tar --no-same-owner -xzf "$f" -C "$d" && test ! -L "$d/package" &&
   test ! -L "$bin" && test -f "$bin" && chmod 700 "$bin" &&
   COPILOT_HOME="$work" COPILOT_AUTO_UPDATE=false timeout 30 "$bin" --version &&
   ln -sT "$bin" "$link"; then exit 0; fi
rm -rf -- "$d"
echo 'creance: Copilot 解包或启动检查失败，请检查来宾的 OpenSSL 运行库及安装目录' >&2
exit 1"#
);

// Official npm bundle, including its JS chunks. No package manager or
// postinstall hooks. Publish one link only after verifying the entire tarball.
// The destination may be a personal install, even a dangling link.
const GEMINI_INSTALL: &str = concat!(
    r#"node -e 'process.exit(Number(process.versions.node.split(".")[0]) >= 20 ? 0 : 1)' ||
{ echo 'creance: Gemini CLI 需要 Node.js 20 或更高版本' >&2; exit 1; }
"#,
    download!("https://registry.npmjs.org/@google/gemini-cli/-/gemini-cli-0.74.1.tgz"),
    r#" && printf '%s  %s\n' 12d15ca4ec5e94022ef7a82ea18328beb3c785d3cdb5fc1c42504f84bf2ae412 "$f" | sha256sum -c - ||
{ echo 'creance: Gemini 下载或校验失败，已拒绝执行' >&2; exit 1; }
mkdir -p "$HOME/.local/bin" "$HOME/.local/share/creance"
d="$(mktemp -d "$HOME/.local/share/creance/gemini.XXXXXXXX")"
if tar --no-same-owner -xzf "$f" -C "$d" && test -x "$d/package/bundle/gemini.js" &&
   ln -sT "$d/package/bundle/gemini.js" "$HOME/.local/bin/gemini"; then exit 0; fi
rm -rf -- "$d"
exit 1"#
);

// Explicit updates trust the official npm HTTPS registry's version and
// SHA-512 integrity metadata. The first install keeps its independent pin.
const GEMINI_UPDATE: &str = concat!(
    "PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin; export PATH; ",
    "node --input-type=module <<'CREANCE_GEMINI_UPDATE'\n",
    include_str!("gemini-update.mjs"),
    "\nCREANCE_GEMINI_UPDATE\n"
);

/// Native apps run inside the guest. System installations take priority over
/// the managed tree, and a desktop executable never enters the CLI PATH.
pub const REGISTRY: &[AgentEntry] = &[
    AgentEntry {
        // Match the native DEB launchers, not a namesake CLI on PATH.
        id: "claude-desktop",
        name: "Claude Desktop",
        kind: "desktop",
        detect: r#"test -f "/usr/bin/claude-desktop" && test -x "/usr/bin/claude-desktop" && test "/usr/bin/claude-desktop" -ef "/usr/lib/claude-desktop/claude-desktop" && test -f "/usr/share/applications/com.anthropic.Claude.desktop""#,
        install: "/usr/local/lib/creance-desktop/request claude-desktop",
        update: "/usr/local/lib/creance-desktop/update-v1 claude-desktop",
        note: "Linux 测试版 · 不沿用 CLI 隐私设置\n安装前验证 Anthropic 软件源签名。",
        launch: "/usr/bin/claude-desktop",
        home_bins: &[],
    },
    AgentEntry {
        id: "chatgpt",
        name: "ChatGPT (Codex)",
        kind: "desktop",
        detect: r#"test -f "/usr/bin/chatgpt" && test -x "/usr/bin/chatgpt" && test "/usr/bin/chatgpt" -ef "/usr/lib/chatgpt/codex-launcher" && test -f "/usr/lib/chatgpt/ChatGPT" && test -x "/usr/lib/chatgpt/ChatGPT" && test -f "/usr/share/applications/chatgpt.desktop""#,
        install: "/usr/local/lib/creance-desktop/request chatgpt",
        update: "/usr/local/lib/creance-desktop/update-v1 chatgpt",
        note: "Linux 预览版 · 在应用内选择 Codex\n安装前验证 OpenAI 软件源签名。",
        launch: "/usr/bin/chatgpt",
        home_bins: &[],
    },
    AgentEntry {
        id: "opencode-desktop",
        name: "OpenCode Desktop",
        kind: "desktop",
        // The official stable DEB shares its command name with the CLI.
        detect: r#"test -f "/usr/bin/opencode" && test -x "/usr/bin/opencode" && test -f "/usr/share/opencode/opencode-cli" && test -x "/usr/share/opencode/opencode-cli" && { grep -Fxq 'Exec=/usr/bin/opencode %u' "/usr/share/applications/ai.opencode.desktop.desktop" 2>/dev/null || grep -Fxq 'Exec=/usr/bin/opencode %u' "/usr/share/applications/ai.opencode.desktop" 2>/dev/null; }"#,
        install: "/usr/local/lib/creance-desktop/request opencode-desktop",
        note: "版本 2.6.7 · GitHub 签名发布\n安装前核对 GitHub 不可变发布签名。",
        update: "",
        launch: "/usr/bin/opencode",
        home_bins: &[],
    },
    AgentEntry {
        id: "antigravity",
        name: "Antigravity",
        kind: "desktop",
        detect: "command -v antigravity",
        install: "",
        update: "",
        launch: "antigravity",
        note: "手动管理安装与更新\n来宾需有可执行的 antigravity 桌面入口，可放在 ~/.local/bin。",
        home_bins: LOCAL_BIN,
    },
    AgentEntry {
        id: "claude-code",
        name: "Claude Code CLI",
        kind: "cli",
        detect: "which claude",
        install: shell_installer!("https://claude.ai/install.sh"),
        update: "claude update",
        launch: "claude",
        note: "模型请求仍会外发\n从工作台启动时默认关闭可选遥测、错误报告与反馈。",
        home_bins: LOCAL_BIN,
    },
    AgentEntry {
        id: "codex",
        name: "Codex CLI",
        kind: "cli",
        detect: "which codex",
        install: shell_installer!(
            "https://chatgpt.com/codex/install.sh",
            include_str!("codex-install.sh")
        ),
        update: "codex update",
        launch: "codex",
        note: "OpenAI 官方独立安装器，无需 npm",
        home_bins: LOCAL_BIN,
    },
    AgentEntry {
        id: "opencode",
        name: "OpenCode CLI",
        kind: "cli",
        detect: r#"which opencode && { test ! -f "/usr/share/applications/ai.opencode.desktop" && test ! -f "/usr/share/applications/ai.opencode.desktop.desktop" || ! test "$(command -v opencode)" -ef "/usr/bin/opencode"; }"#,
        install: include_str!("opencode-install.sh"),
        note: "官方 CLI 2.6.7 · 断点续传并验证 SHA-512，优先使用 ~/.opencode/bin。",
        update: "opencode upgrade",
        launch: "opencode",
        home_bins: &[OPENCODE_BIN, AGENT_HOME_BIN],
    },
    AgentEntry {
        id: "gemini-cli",
        name: "Gemini CLI",
        kind: "cli",
        detect: "which gemini",
        install: GEMINI_INSTALL,
        update: GEMINI_UPDATE,
        launch: "gemini",
        note: "Google 官方 CLI 0.74.1，校验下载摘要。\n需要 Node.js 20+，不含可选原生扩展。",
        home_bins: LOCAL_BIN,
    },
    AgentEntry {
        id: "aider",
        name: "Aider CLI",
        kind: "cli",
        detect: "which aider",
        install: concat!(
            r#"export UV_UNMANAGED_INSTALL="$HOME/.local/share/creance/aider-uv" UV_TOOL_DIR="$HOME/.local/share/creance/aider-tools" UV_TOOL_BIN_DIR="$HOME/.local/bin"; "#,
            shell_installer!("https://aider.chat/install.sh")
        ),
        update: "aider --yes-always --upgrade",
        launch: "aider",
        note: "Aider 官方安装器，使用独立 uv 目录按需下载 Python 3.12",
        home_bins: LOCAL_BIN,
    },
    AgentEntry {
        id: "goose",
        name: "Goose CLI",
        kind: "cli",
        detect: "which goose",
        install: concat!(
            "command -v bzip2 >/dev/null || { echo 'creance: Goose 的 Linux 安装包需要 bzip2' >&2; exit 1; }; ",
            "export CONFIGURE=false; ",
            shell_installer!(
                "https://github.com/aaif-goose/goose/releases/latest/download/download_cli.sh"
            )
        ),
        update: "CONFIGURE=false goose update",
        launch: "goose",
        note: "Linux 需要 bzip2。安装后首次启动时再配置。",
        home_bins: LOCAL_BIN,
    },
    AgentEntry {
        id: "kiro",
        name: "Kiro CLI",
        kind: "cli",
        detect: "which kiro-cli",
        install: concat!(
            shell_installer!("https://cli.kiro.dev/install"),
            " --no-modify-path"
        ),
        update: "kiro-cli update",
        launch: "kiro-cli",
        note: "亚马逊官方 CLI\nLinux glibc 2.34+ / musl 有官方安装器（2026-12 核实）",
        home_bins: LOCAL_BIN,
    },
    AgentEntry {
        id: "copilot",
        name: "GitHub Copilot CLI",
        kind: "cli",
        // VS Code can own /usr/bin/copilot even before the real CLI exists.
        // Inspect its target without launching the interactive bootstrapper.
        detect: r#"cli="$(command -v copilot)" && target="$(readlink -f "$cli")" && case "$target" in */bin/copilot-shim/copilot) false ;; *) test -f "$target" && test -x "$target" ;; esac"#,
        install: COPILOT_INSTALL,
        update: "copilot update",
        launch: "copilot",
        note: "GitHub 官方 Linux x64/arm64 包 1.0.129，校验 SHA-512。\n需要 glibc 和 OpenSSL 运行库。",
        home_bins: LOCAL_BIN,
    },
    AgentEntry {
        id: "browser",
        name: "浏览器",
        kind: "web",
        // web 类检测的是串流基础设施而非应用二进制。
        // -f 而非 -x：调用永远经 `sh <script>` 不需要执行位
        // （0.8.9 实测：旧 provision chmod 漏了它，-x 误杀所有老 guest）
        detect: "test -f /usr/local/bin/creance-oauth",
        install: "",
        update: "",
        launch: "chromium",
        note: "在来宾中浏览网页和完成登录授权",
        home_bins: &[],
    },
    AgentEntry {
        id: "terminal",
        name: "终端",
        kind: "cli",
        detect: "true",
        install: "",
        update: "",
        launch: "bash",
        note: "guest 内的裸 shell",
        home_bins: EVERY_HOME_BIN,
    },
];

pub fn registry_json() -> serde_json::Value {
    serde_json::json!(REGISTRY
        .iter()
        .map(|a| serde_json::json!({
            "id": a.id, "name": a.name, "kind": a.kind,
            "installable": !a.install.is_empty(), "updatable": !a.update.is_empty(), "note": a.note,
        }))
        .collect::<Vec<_>>())
}

/// Two bounded human-readable version lines, never arbitrary installer output.
pub(crate) fn update_versions(bytes: &[u8]) -> Option<(String, String)> {
    let text = std::str::from_utf8(bytes).ok()?;
    let mut lines = text.trim_end_matches('\n').split('\n');
    let clean = |s: &str| {
        (!s.is_empty() && s.len() <= 160 && !s.chars().any(char::is_control)).then(|| s.to_owned())
    };
    let before = clean(lines.next()?)?;
    let after = clean(lines.next()?)?;
    lines.next().is_none().then_some((before, after))
}

pub fn find(id: &str) -> Option<&'static AgentEntry> {
    REGISTRY.iter().find(|a| a.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_installable_clis_and_managed_apt_desktops_offer_updates() {
        for a in REGISTRY {
            assert_eq!(
                (a.kind == "cli" && !a.install.is_empty())
                    || matches!(a.id, "claude-desktop" | "chatgpt"),
                !a.update.is_empty(),
                "{}",
                a.id
            );
            if !a.update.is_empty() {
                let script = a.update_script();
                assert!(script.starts_with(creance_vm::toolchain::TRUSTED_PATH_PREAMBLE));
                assert!(script.contains(AGENT_LOCK));
                if a.kind == "desktop" {
                    assert!(script.contains("update-v1"));
                    continue;
                }
                assert!(script.contains("--version"));
                assert!(script.contains("仅更新用户目录中的 Agent"));
            }
        }
    }

    #[test]
    fn update_runs_under_install_lock_and_observes_the_changed_version() {
        let home = scratch("update-command");
        let agent = find("codex").unwrap();
        let script = agent.update_script().replace(
            creance_vm::toolchain::TRUSTED_PATH_PREAMBLE,
            "export PATH=\"$HOME/bin:/usr/bin:/bin\"\n",
        );
        let run = || {
            start_install(&home, "", &script)
                .wait_with_output()
                .unwrap()
        };
        assert!(
            !run().status.success(),
            "an absent agent must not be installed by update"
        );
        let personal = home.join(".local/bin");
        std::fs::create_dir_all(&personal).unwrap();
        let version = home.join("version");
        std::fs::write(&version, "1.0.0").unwrap();
        executable(
            &personal.join("codex"),
            r#"#!/bin/sh
case "$1" in
  --version) cat "$HOME/version";;
  update) printf '1.1.0' > "$HOME/version";;
  *) exit 4;;
esac
"#,
        );
        executable(&home.join("bin/flock"), "#!/bin/sh\nexit 1\n");
        assert!(!run().status.success());
        assert_eq!(std::fs::read_to_string(&version).unwrap(), "1.0.0");
        executable(&home.join("bin/flock"), "#!/bin/sh\nexit 0\n");
        let answer = run();
        assert!(
            answer.status.success(),
            "{}",
            String::from_utf8_lossy(&answer.stderr)
        );
        assert_eq!(
            update_versions(&answer.stdout),
            Some(("1.0.0".into(), "1.1.0".into()))
        );
        // Resolving the old path still succeeds after an update can change
        // which program the panel will actually launch.
        executable(
            &home.join("bin/which"),
            "#!/bin/sh\ntest ! -e \"$HOME/changed\" && command -v \"$1\"\n",
        );
        executable(
            &personal.join("codex"),
            "#!/bin/sh\ncase \"$1\" in --version) echo 1.2;; update) touch \"$HOME/changed\";; esac\n",
        );
        let changed = run();
        assert!(home.join("changed").is_file());
        assert!(!changed.status.success());
        assert!(changed.stdout.is_empty());
        assert!(leftovers(&home).is_empty());
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn update_reads_the_version_on_the_new_launch_path_and_rejects_a_system_fallback() {
        let home = scratch("update-path");
        let local = home.join(".local/bin/opencode");
        let preferred = home.join(".opencode/bin/opencode");
        for command in [&local, &preferred] {
            std::fs::create_dir_all(command.parent().unwrap()).unwrap();
        }
        executable(
            &local,
            r#"#!/bin/sh
case "$1" in
  --version) echo 1.0;;
  upgrade) mv "$HOME/new" "$HOME/.opencode/bin/opencode";;
  *) exit 4;;
esac
"#,
        );
        executable(
            &home.join("new"),
            r#"#!/bin/sh
case "$1" in
  --version) echo 2.0;;
  upgrade) rm "$HOME/.opencode/bin/opencode" "$HOME/.local/bin/opencode";;
  *) exit 4;;
esac
"#,
        );
        executable(
            &home.join("bin/opencode"),
            "#!/bin/sh\ntouch \"$HOME/system-ran\"\necho 3.0\n",
        );
        let script = find("opencode").unwrap().update_script().replace(
            creance_vm::toolchain::TRUSTED_PATH_PREAMBLE,
            "export PATH=\"$HOME/bin:/usr/bin:/bin\"\n",
        );
        let run = || {
            start_install(&home, "", &script)
                .wait_with_output()
                .unwrap()
        };
        let moved = run();
        assert!(moved.status.success(), "{moved:?}");
        assert!(local.is_file() && preferred.is_file());
        assert_eq!(said(&moved), "1.0\n2.0\n");
        let fallback = run();
        assert!(!fallback.status.success());
        assert!(fallback.stdout.is_empty());
        assert!(!home.join("system-ran").exists());
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn update_versions_rejects_empty_extra_or_control_output() {
        assert_eq!(
            update_versions(b"1.0.0\n1.1.0\n"),
            Some(("1.0.0".into(), "1.1.0".into()))
        );
        for bad in [
            b"".as_slice(),
            b"1\n",
            b"1\n2\n3\n",
            b"1\n\x1b2\n",
            b"1\n\n",
        ] {
            assert_eq!(update_versions(bad), None);
        }
    }

    #[test]
    fn registry_ids_unique_and_kinds_valid() {
        let mut seen = std::collections::HashSet::new();
        for a in REGISTRY {
            assert!(seen.insert(a.id), "dup id {}", a.id);
            assert!(matches!(a.kind, "cli" | "desktop" | "web"));
            assert!(!a.launch.is_empty());
            assert!(!a.detect.is_empty());
            // F-153: every directory is spelled relative to `$HOME` — it
            // goes in front of the PATH as `$HOME/<dir>`.
            for dir in a.home_bins {
                assert!(
                    !dir.is_empty()
                        && !dir.starts_with('/')
                        && !dir.split('/').any(|part| part.is_empty() || part == ".."),
                    "{}: {dir:?} is not a directory under $HOME",
                    a.id
                );
            }
        }
    }

    #[test]
    fn installable_clis_are_looked_for_in_their_home_bins() {
        // F-153. The installers put the command under the session user's
        // home, on no shell's PATH. An entry the panel can install and
        // never looks for there is installed for nothing.
        for a in REGISTRY
            .iter()
            .filter(|a| a.kind == "cli" && !a.install.is_empty())
        {
            assert_eq!(a.kind, "cli", "{}", a.id);
            assert!(
                a.home_bins.contains(&AGENT_HOME_BIN),
                "{}: installed, but not looked for under the home directory",
                a.id
            );
            // The check names the command that is started.
            assert!(a.detect.contains(a.launch), "{}", a.id);
        }
        // opencode's installer has a directory of its own.
        assert_eq!(
            find("opencode").unwrap().home_bins.first(),
            Some(&".opencode/bin")
        );
    }

    const INSTALLABLE: &[&str] = &[
        "claude-code",
        "codex",
        "opencode",
        "gemini-cli",
        "aider",
        "goose",
        "kiro",
        "copilot",
    ];

    #[test]
    fn panel_keeps_all_eight_cli_installers() {
        let ids: Vec<_> = REGISTRY
            .iter()
            .filter(|a| a.kind == "cli" && !a.install.is_empty())
            .map(|a| a.id)
            .collect();
        assert_eq!(ids, INSTALLABLE);
        for id in INSTALLABLE {
            let a = find(id).unwrap();
            assert!(!a.update.is_empty(), "{id} cannot update");
            assert!(a.install.contains("https://"), "{id} is unavailable");
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn claude_link_handlers_are_scoped_to_the_managed_process() {
        let home = scratch_home("xdg");
        let root = home.to_str().unwrap();
        let launch = find("claude-desktop").unwrap().desktop_script().unwrap();
        let block = launch
            .split_once("\nset --\n")
            .unwrap()
            .1
            .split_once(creance_vm::provision::SESSION_UTF8)
            .unwrap()
            .0
            .replace("/usr/local/bin/creance-oauth", &format!("{root}/channel"))
            .replace(
                "/var/lib/creance-desktops/claude-desktop/launch",
                &format!("{root}/claude"),
            )
            .replace("/usr/local/bin/creance-browser", &format!("{root}/chrome"));
        executable(&home.join("channel"), "#!/bin/sh\necho gnome-libsecret\n");
        for app in ["chrome", "claude", "user"] {
            executable(
                &home.join(app),
                "#!/bin/sh\nprintf '%s\\n' \"$@\" > \"$0.args\"\n",
            );
        }
        let run = |binary: &str, check: &str| {
            let cmd = format!("set -eu\ndesktop_exec={root}/{binary}\n{block}\n{check}");
            let out = std::process::Command::new("sh")
                .args(["-c", &cmd])
                .env_clear()
                .env("HOME", root)
                .env("XDG_RUNTIME_DIR", root)
                .env("XDG_CONFIG_DIRS", root)
                .env("XDG_DATA_DIRS", root)
                .env("PATH", "/usr/bin:/bin")
                .env("DISPLAY", ":9999")
                .env("BROWSER", "/bin/false")
                .output()
                .unwrap();
            assert!(out.status.success(), "{out:?}");
        };
        run("user", r#"test "$XDG_DATA_DIRS" = "$HOME""#);
        run(
            "claude",
            r#"
            xdg-open 'https://example.invalid/?a=1&b=x'
            xdg-open 'claude://fixture/test'
            gio mime x-scheme-handler/https | grep -F creance-browser.desktop
            gio mime x-scheme-handler/claude | grep -F creance-claude.desktop
        "#,
        );
        assert_eq!(
            std::fs::read_to_string(home.join("chrome.args")).unwrap(),
            "https://example.invalid/?a=1&b=x\n"
        );
        assert_eq!(
            std::fs::read_to_string(home.join("claude.args")).unwrap(),
            "--password-store=gnome-libsecret\nclaude://fixture/test\n"
        );
        assert!(!home.join(".config/mimeapps.list").exists());
        let existing = home.join(".config/mimeapps.list");
        std::fs::create_dir_all(existing.parent().unwrap()).unwrap();
        std::fs::create_dir_all(home.join("applications")).unwrap();
        std::fs::write(home.join("applications/user.desktop"),format!("[Desktop Entry]\nType=Application\nName=User\nExec={root}/user %u\nMimeType=x-scheme-handler/https;\n")).unwrap();
        let prefs = "[Default Applications]\nx-scheme-handler/https=user.desktop;\n";
        std::fs::write(&existing, prefs).unwrap();
        run("claude", "xdg-open https://example.invalid/user");
        assert!(home.join("user.args").exists());
        assert_eq!(std::fs::read_to_string(existing).unwrap(), prefs);
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn openbox_claude_uses_the_guest_secret_service_when_provisioned() {
        for id in [
            "claude-desktop",
            "chatgpt",
            "opencode-desktop",
            "antigravity",
        ] {
            let cmd = find(id).unwrap().desktop_script().unwrap();
            assert!(!cmd.contains("--password-store=basic"));
            assert_eq!(
                cmd.contains("--password-store=gnome-libsecret"),
                id == "claude-desktop"
            );
            if id == "claude-desktop" {
                assert!(cmd.contains(
                    r#"[ "$desktop_exec" = /var/lib/creance-desktops/claude-desktop/launch ]"#
                ));
                assert!(cmd.contains("creance-oauth keyring"));
            }
        }
    }

    #[test]
    fn desktop_entries_are_native_and_separate_from_the_clis() {
        let desktop: Vec<_> = REGISTRY
            .iter()
            .filter(|a| a.kind == "desktop")
            .map(|a| (a.id, a.launch))
            .collect();
        assert_eq!(
            desktop,
            [
                ("claude-desktop", "/usr/bin/claude-desktop"),
                ("chatgpt", "/usr/bin/chatgpt"),
                ("opencode-desktop", "/usr/bin/opencode"),
                ("antigravity", "antigravity"),
            ]
        );
        for (id, _) in desktop {
            let a = find(id).unwrap();
            assert_eq!(
                a.update.is_empty(),
                matches!(id, "antigravity" | "opencode-desktop")
            );
            assert_eq!(a.install.is_empty(), id == "antigravity");
            if id == "antigravity" {
                assert!(a.note.starts_with("手动管理"));
            }
            assert!(a.detect.contains(a.launch));
        }
        assert_eq!(find("kiro").unwrap().kind, "cli");
    }

    const MANAGED_DESKTOPS: &[(&str, &str, Option<&str>)] = &[
        (
            "claude-desktop",
            "usr/lib/claude-desktop/claude-desktop",
            None,
        ),
        (
            "chatgpt",
            "usr/lib/chatgpt/codex-launcher",
            Some("usr/lib/chatgpt/ChatGPT"),
        ),
        (
            "opencode-desktop",
            "usr/bin/opencode",
            Some("usr/share/opencode/opencode-cli"),
        ),
    ];

    fn managed_program(dir: &std::path::Path, relative: &str) {
        let file = dir.join(relative);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        executable(&file, "#!/bin/sh\nexit 0\n");
    }

    #[test]
    fn managed_desktop_requires_exact_launch_link_and_complete_programs() {
        use std::os::unix::fs::symlink;
        let home = scratch_home("managed desktop");
        for &(id, primary, companion) in MANAGED_DESKTOPS {
            let dir = home.join("apps").join(id);
            let link = dir.join("launch");
            let script = find(id)
                .unwrap()
                .detect_script()
                .replace("/var/lib/creance-desktops/", "$HOME/apps/")
                .replace("\"/usr/bin/", "\"$HOME/empty/");
            let found = || {
                asked(&script, &home, &a_path_with_no_agent_on_it())
                    .status
                    .success()
            };
            managed_program(&dir, primary);
            symlink(primary, &link).unwrap();
            if let Some(other) = companion {
                assert!(!found(), "{id} missing companion");
                let file = dir.join(other);
                std::fs::create_dir_all(file.parent().unwrap()).unwrap();
                std::fs::write(&file, "not executable").unwrap();
                assert!(!found(), "{id} companion without execute permission");
                std::fs::remove_file(&file).unwrap();
                symlink(dir.join(primary), &file).unwrap();
                assert!(!found(), "{id} substituted companion");
                std::fs::remove_file(&file).unwrap();
                managed_program(&dir, other);
            }
            assert!(found(), "{id} complete installation");
            std::fs::remove_file(&link).unwrap();
            symlink(dir.join(primary), &link).unwrap();
            assert!(!found(), "{id} unexpected absolute link");
            std::fs::remove_file(&link).unwrap();
            symlink(primary, &link).unwrap();
            let moved = home.join(id);
            std::fs::rename(&dir, &moved).unwrap();
            symlink(&moved, &dir).unwrap();
            assert!(!found(), "{id} substituted application directory");
        }
        std::fs::remove_dir_all(home).unwrap();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn managed_desktop_inventory_and_update_bind_the_live_version_and_worker() {
        let home = scratch_home("desktop-update");
        let a = find("claude-desktop").unwrap();
        let local = |s: String| {
            s.replace("/var/lib/creance-desktops/", "$HOME/apps/")
                .replace("\"/usr/bin/", "\"$HOME/empty/")
                .replace(
                    "/usr/local/lib/creance-desktop/update-v1",
                    r#""$HOME/update-v1""#,
                )
                .replace("/usr/local/bin/creance-oauth", r#""$HOME/channel""#)
                .replace("-S /run/creance-desktop.sock", r#"-f "$HOME/socket""#)
        };
        let manual = find("antigravity").unwrap();
        let manual_query = manual
            .desktop_inventory_script()
            .replace("antigravity", "fixture-manual");
        let manual_bin = home.join(".local/bin");
        std::fs::create_dir_all(&manual_bin).unwrap();
        executable(&manual_bin.join("fixture-manual"), "#!/bin/sh\nexit 1\n");
        executable(&manual_bin.join("which"), "#!/bin/sh\nexit 77\n");
        let run = |script: &str| asked(script, &home, &a_path_with_no_agent_on_it());
        assert_eq!(said(&run(&manual_query)), "system\n");
        let query = local(a.desktop_inventory_script());
        let update = local(a.update_script());
        assert_eq!(run(&query).status.code(), Some(1));
        let primary = MANAGED_DESKTOPS[0].1;
        let dir = home.join("apps/claude-desktop");
        managed_program(&dir, primary);
        std::os::unix::fs::symlink(primary, dir.join("launch")).unwrap();
        let receipt = dir.join(".creance-version");
        assert_eq!(said(&run(&query)), "managed - no\n");
        std::fs::write(&receipt, "1.2.3\n").unwrap();
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&receipt, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert_eq!(said(&run(&query)), "managed 1.2.3 no\n");
        executable(
            &home.join("update-v1"),
            "#!/bin/sh\necho requested > \"$HOME/call\"\necho 1.2.3 1.2.5\n",
        );
        std::fs::write(home.join("socket"), "").unwrap();
        for &(id, main, sidecar) in &MANAGED_DESKTOPS[1..] {
            let root = home.join("apps").join(id);
            managed_program(&root, main);
            managed_program(&root, sidecar.unwrap());
            std::os::unix::fs::symlink(main, root.join("launch")).unwrap();
            std::fs::copy(&receipt, root.join(".creance-version")).unwrap();
            let probe = local(find(id).unwrap().desktop_inventory_script());
            let enabled = if id == "chatgpt" { "yes" } else { "no" };
            assert_eq!(said(&run(&probe)), format!("managed 1.2.3 {enabled}\n"));
        }
        assert_eq!(said(&run(&query)), "managed 1.2.3 yes\n");
        executable(&home.join("channel"), "#!/bin/sh\necho up\n");
        assert!(!run(&update).status.success());
        assert!(!home.join("call").exists());
        executable(&home.join("channel"), "#!/bin/sh\necho down\n");
        let wrong = run(&update);
        assert!(
            !wrong.status.success() && wrong.stdout.is_empty(),
            "{wrong:?}"
        );
        assert!(home.join("call").exists());
        executable(
            &home.join("update-v1"),
            r#"#!/bin/sh
test "$1" = claude-desktop || exit 1
echo 1.2.5 > "$HOME/apps/$1/.creance-version"
echo 1.2.3 1.2.5
"#,
        );
        let ok = run(&update);
        assert!(ok.status.success(), "{ok:?}");
        assert_eq!(said(&ok), "1.2.3\n1.2.5\n");
        let external = AgentEntry {
            detect: "true",
            ..a.clone()
        };
        assert_eq!(
            said(&run(&local(external.desktop_inventory_script()))),
            "system\n"
        );
        assert!(!run(&local(external.update_script())).status.success());
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn desktop_installs_use_the_guest_lock_check_the_final_path_and_never_run_a_root_install() {
        let home = scratch_home("native installer");
        let bin = home.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        executable(
            &bin.join("request"),
            "#!/bin/sh\necho requested >> \"$HOME/calls\"\n",
        );
        for &(id, primary, companion) in MANAGED_DESKTOPS {
            let a = find(id).unwrap();
            let script = a.install_script();
            assert!(script.contains(AGENT_LOCK));
            assert!(script.contains(primary));
            if let Some(other) = companion {
                assert!(script.contains(other));
            }
            assert!(
                script.contains("/usr/local/lib/creance-desktop/request"),
                "{id}"
            );
            assert!(!script.contains("sudo") && !script.contains("apt-get"));
            assert!(a.detect_script().contains("/var/lib/creance-desktops/"));
            assert!(
                a.desktop_script()
                    .unwrap()
                    .contains("/var/lib/creance-desktops/")
            );
            #[cfg(target_os = "linux")]
            {
                let s = script
                    .replace(
                        "/usr/local/lib/creance-desktop/request",
                        r#""$HOME/bin/request""#,
                    )
                    .replace("/var/lib/creance-desktops/", "$HOME/apps/")
                    .replace("\"/usr/bin/", "\"$HOME/empty/");
                let run = || asked(&s, &home, &a_path_with_no_agent_on_it());
                let failed = run();
                assert!(
                    !failed.status.success(),
                    "a bare exit code cannot confirm installation"
                );
                assert!(failed.stdout.is_empty());
                assert!(failed.stderr.starts_with(b"creance: "), "{id}");
                let dir = home.join("apps").join(id);
                managed_program(&dir, primary);
                std::os::unix::fs::symlink("/bin/true", dir.join("launch")).unwrap();
                let wrong = run();
                assert!(!wrong.status.success() && wrong.stdout.is_empty(), "{id}");
                std::fs::remove_file(dir.join("launch")).unwrap();
                std::os::unix::fs::symlink(primary, dir.join("launch")).unwrap();
                if let Some(other) = companion {
                    let partial = run();
                    assert!(
                        !partial.status.success() && partial.stdout.is_empty(),
                        "{id}"
                    );
                    managed_program(&dir, other);
                }
                let calls = std::fs::read_to_string(home.join("calls")).unwrap();
                let existing = run();
                assert!(existing.status.success());
                assert_eq!(said(&existing), format!("ready {id}\n"));
                assert_eq!(std::fs::read_to_string(home.join("calls")).unwrap(), calls);
            }
        }
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn native_clients_require_their_packaged_launcher_and_desktop_file() {
        let home = scratch_home("native clients");
        for (id, binary, entry) in [
            (
                "claude-desktop",
                "claude-desktop/claude-desktop",
                "com.anthropic.Claude.desktop",
            ),
            ("chatgpt", "chatgpt/codex-launcher", "chatgpt.desktop"),
        ] {
            let agent = find(id).unwrap();
            let cli = home.join(".local/bin").join(id);
            let link = home.join("usr/bin").join(id);
            let target = home.join("usr/lib").join(binary);
            let marker = home.join("usr/share/applications").join(entry);
            for path in [&cli, &link, &target, &marker] {
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            }
            let script = agent
                .detect_script()
                .replace("/var/lib/creance-desktops/", "$HOME/apps/")
                .replace("/usr/", "$HOME/usr/");
            let found = || {
                asked(&script, &home, &a_path_with_no_agent_on_it())
                    .status
                    .success()
            };
            executable(&cli, "#!/bin/sh\nexit 0\n");
            assert!(!found(), "shadow command {id}");
            executable(&target, "#!/bin/sh\nexit 0\n");
            std::os::unix::fs::symlink(&target, &link).unwrap();
            assert!(!found(), "no native desktop entry {id}");
            std::fs::write(&marker, "fixture").unwrap();
            if id == "chatgpt" {
                assert!(!found(), "launcher without ChatGPT");
                executable(&home.join("usr/lib/chatgpt/ChatGPT"), "#!/bin/sh\nexit 0\n");
            }
            assert!(found(), "missing packaged client {id}");
            std::fs::remove_file(&link).unwrap();
            executable(&link, "#!/bin/sh\nexit 0\n");
            assert!(!found(), "unrelated system command {id}");
        }
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn opencode_system_desktop_cannot_impersonate_the_cli_or_vice_versa() {
        let home = scratch_home("opencode channels");
        let bin = home.join("usr/bin");
        let apps = home.join("usr/share/applications");
        let user = home.join(".opencode/bin");
        for dir in [&bin, &apps, &user] {
            std::fs::create_dir_all(dir).unwrap();
        }
        let path = std::env::join_paths([
            bin.as_path(),
            std::path::Path::new("/usr/bin"),
            std::path::Path::new("/bin"),
        ])
        .unwrap();
        let local = |s: String| {
            s.replace("/var/lib/creance-desktops/", "$HOME/apps/")
                .replace("\"/usr/", "\"$HOME/usr/")
        };
        let gui = find("opencode-desktop").unwrap();
        let cli = find("opencode").unwrap();
        let desktop = local(gui.detect_script());
        let terminal = local(cli.detect_script());
        let start = local(cli.start());
        executable(&bin.join("opencode"), "#!/bin/sh\necho system\n");
        assert!(!asked(&desktop, &home, &path).status.success());
        assert!(asked(&terminal, &home, &path).status.success());
        std::fs::write(
            apps.join("ai.opencode.desktop"),
            "Exec=/usr/bin/opencode %u\n",
        )
        .unwrap();
        assert!(
            !asked(&desktop, &home, &path).status.success(),
            "missing sidecar"
        );
        let sidecar = home.join("usr/share/opencode/opencode-cli");
        std::fs::create_dir_all(sidecar.parent().unwrap()).unwrap();
        executable(&sidecar, "#!/bin/sh\nexit 0\n");
        assert!(asked(&desktop, &home, &path).status.success());
        assert!(!asked(&terminal, &home, &path).status.success());
        assert!(!started(&start, &home, &path, "").status.success());
        std::fs::rename(
            apps.join("ai.opencode.desktop"),
            apps.join("ai.opencode.desktop.desktop"),
        )
        .unwrap();
        assert!(
            asked(&desktop, &home, &path).status.success(),
            "packaged OpenCode 2.6.7"
        );
        assert!(!asked(&terminal, &home, &path).status.success());
        assert!(!started(&start, &home, &path, "").status.success());
        executable(&user.join("opencode"), "#!/bin/sh\necho CLI\n");
        assert_eq!(said(&started(&start, &home, &path, "")).trim(), "CLI");
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn desktop_dispatch_checks_display_executable_and_early_failure() {
        check_desktop_dispatch(true);
        #[cfg(target_os = "linux")]
        check_desktop_dispatch(false);
    }

    fn check_desktop_dispatch(portable: bool) {
        let home = scratch_home("desktop dispatch");
        let bin = home.join(".local/bin");
        std::fs::create_dir_all(&bin).unwrap();
        let agent = find("antigravity").unwrap();
        let channel = home.join("channel");
        let program = bin.join("fixture-creance-desktop");
        let launcher = home.join("setsid");
        executable(&launcher, "#!/bin/sh\nexec \"$@\"\n");
        let script = guest_fixture(&home, &agent.desktop_script().unwrap(), portable)
            .replace("antigravity", "fixture-creance-desktop")
            .replace("/usr/local/bin/creance-oauth", r#""$HOME/channel""#)
            .replace("/usr/bin/setsid", r#""$HOME/setsid""#)
            .replace("sleep 1", "sleep 0.2");
        let tools = home.join("bin");
        let run = || asked(&script, &home, tools.as_os_str());
        executable(&channel, "#!/bin/sh\necho up\n");
        std::fs::write(&program, "not executable").unwrap();
        assert!(!run().status.success());
        executable(&program, "#!/bin/sh\nexit 17\n");
        assert!(!run().status.success());
        executable(&program, "#!/bin/sh\necho \"$DISPLAY\" > \"$HOME/seen\"\n");
        executable(&channel, "#!/bin/sh\necho down\n");
        assert!(!run().status.success());
        assert!(!home.join("seen").exists());
        executable(&channel, "#!/bin/sh\necho up\n");
        let lock = std::fs::File::open(home.join(".cache/creance")).unwrap();
        fs4::FileExt::try_lock(&lock).unwrap();
        let busy = run();
        assert!(!busy.status.success());
        assert!(String::from_utf8_lossy(&busy.stderr).contains("安装或更新忙"));
        assert!(!home.join("seen").exists());
        drop(lock);
        let receipt = run();
        assert!(receipt.status.success(), "{receipt:?}");
        assert_eq!(said(&receipt).trim(), "dispatched");
        assert_eq!(std::fs::read_to_string(home.join("seen")).unwrap(), ":99\n");
        #[cfg(target_os = "linux")]
        {
            executable(
                &program,
                "#!/bin/sh\n/usr/bin/locale charmap > \"$HOME/charset\"\n",
            );
            for locale in ["C", "missing.UTF-8", "C.UTF-8"] {
                let launch = format!("export LC_ALL={locale}\n{script}");
                assert!(asked(&launch, &home, tools.as_os_str()).status.success());
                assert_eq!(
                    std::fs::read_to_string(home.join("charset")).unwrap(),
                    "UTF-8\n"
                );
            }
        }
        for a in REGISTRY {
            assert_eq!(a.desktop_script().is_some(), a.kind == "desktop");
        }
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn guest_magpie_uses_fixed_argv_and_keeps_guest_process_preferences() {
        let home = scratch_home("guest-magpie");
        let bin = home.join(".local/bin");
        std::fs::create_dir_all(&bin).unwrap();
        for (id, args) in [
            (
                "claude-code",
                &[
                    "--strict-mcp-config",
                    "--mcp-config",
                    r#"{"mcpServers":{"creance_magpie":{"type":"http","url":"http://127.0.0.1:3425/mcp/magpie/hub/claude"}}}"#,
                ][..],
            ),
            (
                "codex",
                &[
                    "-c",
                    r#"mcp_servers.creance_magpie.url="http://127.0.0.1:3425/mcp/magpie/hub/codex""#,
                ][..],
            ),
        ] {
            let a = find(id).unwrap();
            executable(
                &bin.join(a.launch),
                r#"#!/bin/sh
printf '%s\n' "$NO_PROXY" "$no_proxy" "$DISABLE_TELEMETRY" "$#"
for arg do printf '%s\n' "$arg"; done
"#,
            );
            for mcp in [false, true] {
                let cmd = if mcp {
                    a.start_with_magpie().unwrap()
                } else {
                    a.start()
                };
                let output = std::process::Command::new("/bin/sh")
                    .args(["-c", &cmd])
                    .env_clear()
                    .env("HOME", &home)
                    .env("PATH", "/usr/bin:/bin")
                    .env("NO_PROXY", "upper.invalid")
                    .env("no_proxy", "lower.invalid")
                    .output()
                    .unwrap();
                assert!(output.status.success(), "{output:?}");
                let stdout = said(&output);
                let mut lines = stdout.lines();
                let prefix = if mcp { "127.0.0.1," } else { "" };
                assert_eq!(lines.next().unwrap(), format!("{prefix}upper.invalid"));
                assert_eq!(lines.next().unwrap(), format!("{prefix}lower.invalid"));
                assert_eq!(
                    lines.next().unwrap(),
                    if id == "claude-code" { "1" } else { "" }
                );
                let expected = if mcp { args } else { &[] };
                assert_eq!(lines.next().unwrap(), expected.len().to_string());
                assert_eq!(lines.collect::<Vec<_>>(), expected);
            }
        }
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn claude_panel_launch_reduces_optional_reporting_only_for_claude() {
        let home = scratch_home("privacy");
        let bin = home.join(".local/bin");
        std::fs::create_dir_all(&bin).unwrap();
        for id in ["claude-code", "codex"] {
            let agent = find(id).unwrap();
            executable(&bin.join(agent.launch), "#!/bin/sh\n/usr/bin/env\n");
            let out = std::process::Command::new("/bin/sh")
                .arg("-c")
                .arg(agent.start())
                .env_clear()
                .env("HOME", &home)
                .env("PATH", "/usr/bin:/bin")
                .output()
                .unwrap();
            assert!(out.status.success());
            let vars = said(&out);
            for opt in [
                "DISABLE_TELEMETRY",
                "DISABLE_ERROR_REPORTING",
                "DISABLE_FEEDBACK_COMMAND",
                "CLAUDE_CODE_DISABLE_FEEDBACK_SURVEY",
                "CLAUDE_CODE_DISABLE_OFFICIAL_MARKETPLACE_AUTOINSTALL",
            ] {
                assert_eq!(
                    vars.lines().any(|s| s == format!("{opt}=1")),
                    id == "claude-code",
                    "{id}: {opt}"
                );
            }
            assert!(!vars.contains("DISABLE_AUTOUPDATER"));
        }
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn opencode_resumes_a_partial_package_and_publishes_only_verified_bytes() {
        check_opencode_resume(true);
        #[cfg(target_os = "linux")]
        check_opencode_resume(false);
    }

    fn check_opencode_resume(portable: bool) {
        use sha2::Digest;
        let home = scratch_home("opencode-resume");
        let command = guest_fixture(&home, &find("opencode").unwrap().install_script(), portable);
        let entry = home.join(".opencode/bin/opencode");
        std::fs::create_dir_all(home.join("package/bin")).unwrap();
        executable(
            &home.join("package/bin/opencode"),
            "#!/bin/sh\necho 2.6.7\n",
        );
        assert!(
            std::process::Command::new("tar")
                .current_dir(&home)
                .args(["-czf", "pkg.tgz", "package/bin/opencode"])
                .status()
                .unwrap()
                .success()
        );
        let sha = hex::encode(sha2::Sha512::digest(
            std::fs::read(home.join("pkg.tgz")).unwrap(),
        ));
        executable(&home.join("bin/sleep"), "#!/bin/sh\nexit 0\n");
        executable(
            &home.join("bin/curl"),
            r#"#!/bin/sh
set -eu
resume= out= url=
while [ "$#" -gt 0 ]; do
    case "$1" in
        -o) shift; out=$1 ;;
        -C) shift; resume=$1 ;;
        https://*) url=$1 ;;
    esac
    shift
done
case "$url" in https://registry.npmjs.org/@opencode/cli-linux-*/-/cli-linux-*-2.6.7.tgz) ;; *) exit 2;; esac
test "$resume" = -
printf D >> "$HOME/count"
case "$CREANCE_TEST_PAYLOAD" in
    bad) printf damaged > "$out"; exit 0;;
    cert) exit 60;;
    never) exit 18;;
    range) if [ -s "$out" ]; then exit 33; fi
           if [ "$(cat "$HOME/count")" = DDD ]; then cp "$HOME/pkg.tgz" "$out"; exit 0; fi;;
esac
if [ -s "$out" ]; then tail -c +11 "$HOME/pkg.tgz" >> "$out"; exit 0; fi
head -c 10 "$HOME/pkg.tgz" > "$out"; exit 18
"#,
        );
        let mut valid = command.clone();
        let pins: Vec<_> = command
            .split(|c: char| !c.is_ascii_hexdigit())
            .filter(|s| s.len() == 128)
            .collect();
        assert_eq!(pins.len(), 3);
        for pin in pins {
            valid = valid.replace(pin, &sha);
        }
        // A valid tarball with the wrong digest must fail before extraction.
        let rejected = start_install(&home, "partial", &command)
            .wait_with_output()
            .unwrap();
        assert!(!rejected.status.success());
        assert!(String::from_utf8_lossy(&rejected.stderr).contains("OpenCode 校验失败"));
        assert!(!entry.exists());
        assert!(leftovers(&home).is_empty());
        for (mode, count, success) in [
            ("cert", "D", false),
            ("bad", "D", false),
            ("never", "DDDDD", false),
            ("range", "DDD", true),
            ("partial", "DD", true),
        ] {
            std::fs::write(home.join("count"), "").unwrap();
            let run = || {
                start_install(&home, mode, &valid)
                    .wait_with_output()
                    .unwrap()
            };
            let out = run();
            assert_eq!(out.status.success(), success, "{mode}: {out:?}");
            assert_eq!(entry.exists(), success);
            if success {
                assert_eq!(said(&out), "ready opencode\n");
                assert!(run().status.success());
                std::fs::remove_file(&entry).unwrap();
            }
            assert_eq!(std::fs::read_to_string(home.join("count")).unwrap(), count);
            assert!(leftovers(&home).is_empty());
        }
        std::os::unix::fs::symlink("personal", &entry).unwrap();
        assert!(
            !start_install(&home, "partial", &valid)
                .wait_with_output()
                .unwrap()
                .status
                .success()
        );
        assert_eq!(
            std::fs::read_link(&entry).unwrap(),
            std::path::Path::new("personal")
        );
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn codex_resumes_only_the_current_asset_and_never_replays_the_installer() {
        let script = find("codex").unwrap().install_script().replace(
            creance_vm::toolchain::TRUSTED_PATH_PREAMBLE,
            "export PATH=\"$HOME/bin:/usr/bin:/bin\"\n",
        );
        // Match the upstream installer's two curl forms. Metadata goes to
        // stdout. The primary and fallback archives share an output path.
        let vendor = r#"#!/bin/sh
set -eu
echo started >> "$HOME/starts"
[ "$(curl -fsSL --connect-timeout 10 --max-time 30 https://fixture/meta)" = release ]
archive="$PWD/test archive"
if ! curl -fsSL --connect-timeout 10 --max-time 300 https://fixture/asset -o "$archive"; then
    [ "$(cat "$HOME/mode")" = fallback ] || exit 1
    curl -fsSL https://fixture/other -o "$archive"
fi
[ "$(cat "$archive")" = complete ] || exit 1
mkdir -p "$HOME/.local/bin"
touch "$HOME/.local/bin/codex"
chmod +x "$HOME/.local/bin/codex"
"#;
        for (mode, calls, success) in [
            ("partial", "MAA", true),
            ("no-range", "MAAA", true),
            ("fallback", "MABB", true),
            ("certificate", "MA", false),
            ("exhausted", "MAAAAA", false),
            ("bad-digest", "MAA", false),
            ("metadata", "M", false),
        ] {
            let home = scratch("codex-partial");
            std::fs::write(home.join("mode"), mode).unwrap();
            executable(&home.join("bin/sleep"), "#!/bin/sh\nexit 0\n");
            // macOS also runs this suite with BSD mv.
            executable(
                &home.join("bin/mv"),
                "#!/bin/sh\n[ \"$1\" != -T ] && exec /bin/mv \"$@\"\n",
            );
            executable(
                &home.join("bin/curl"),
                r#"#!/bin/sh
set -eu
out= resume= url=
while [ "$#" -gt 0 ]; do
    case "$1" in
        -o) shift; out=$1 ;;
        -C) shift; resume=$1 ;;
        https://*) url=$1 ;;
    esac
    shift
done
mode=$(cat "$HOME/mode")
case "$url" in
    https://chatgpt.com/codex/install.sh) printf "%s\n" "$CREANCE_TEST_PAYLOAD" > "$out"; exit 0 ;;
    https://fixture/meta)
        printf M >> "$HOME/calls"
        [ -z "$out$resume" ] || exit 2
        if [ "$mode" = metadata ]; then printf rel; exit 18; fi
        printf release; exit 0 ;;
    https://fixture/asset) printf A >> "$HOME/calls" ;;
    https://fixture/other) printf B >> "$HOME/calls" ;;
    *) exit 2 ;;
esac
[ "$mode" != certificate ] || exit 60
[ "$mode" != exhausted ] || exit 18
if [ "$resume" = - ] && [ -s "$out" ]; then
    [ "$mode" != no-range ] || exit 33
    [ "$(cat "$out")" = com ] || exit 2
    if [ "$mode" = bad-digest ]; then printf wrong; else printf plete; fi >> "$out"
    exit 0
fi
case "$(cat "$HOME/calls"):$mode" in
    MA:fallback) printf unrelated > "$out"; exit 22 ;;
    MAAA:no-range) printf complete > "$out"; exit 0 ;;
esac
printf com > "$out"; exit 18
"#,
            );
            let out = start_install(&home, vendor, &script)
                .wait_with_output()
                .unwrap();
            assert_eq!(out.status.success(), success, "{mode}: {out:?}");
            assert_eq!(said(&out), if success { "ready codex\n" } else { "" });
            assert_eq!(std::fs::read_to_string(home.join("calls")).unwrap(), calls);
            assert_eq!(
                std::fs::read_to_string(home.join("starts")).unwrap(),
                "started\n"
            );
            assert!(leftovers(&home).is_empty(), "{mode}");
            std::fs::remove_dir_all(home).unwrap();
        }
    }

    #[test]
    fn agent_install_requires_a_real_command_and_preserves_personal_installs() {
        let home = scratch("postcondition");
        let agent = find("codex").unwrap();
        let script = agent.install_script().replace(
            creance_vm::toolchain::TRUSTED_PATH_PREAMBLE,
            "export PATH=\"$HOME/bin:/usr/bin:/bin\"\n",
        );
        let run = |payload: &str| {
            start_install(&home, payload, &script)
                .wait_with_output()
                .unwrap()
        };
        let other = run(
            "#!/bin/sh\nmkdir -p \"$HOME/.local/bin\"\ntouch \"$HOME/.local/bin/claude\"\nchmod +x \"$HOME/.local/bin/claude\"\necho 'ready codex'",
        );
        assert!(!other.status.success(), "the selected CLI is still absent");
        assert!(other.stdout.is_empty(), "installer output is not a receipt");
        let ok = run(
            "#!/bin/sh\necho 'vendor message'\ntouch \"$HOME/.local/bin/codex\"\nchmod +x \"$HOME/.local/bin/codex\"",
        );
        assert!(
            ok.status.success(),
            "{:?}",
            String::from_utf8_lossy(&ok.stderr)
        );
        assert_eq!(said(&ok), "ready codex\n");
        let existing = run("FAIL");
        assert!(existing.status.success(), "must skip a second download");
        assert_eq!(said(&existing), "ready codex\n");
        std::fs::remove_dir_all(home).unwrap();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn agent_install_lock_survives_another_panel_and_gemini_publishes_only_a_verified_bundle() {
        use sha2::Digest;
        let home = scratch("gemini-bundle");
        let package = home.join("package/bundle");
        std::fs::create_dir_all(&package).unwrap();
        executable(&package.join("gemini.js"), "#!/bin/sh\necho fixture\n");
        let archive = home.join("fixture.tgz");
        assert!(
            std::process::Command::new("tar")
                .current_dir(&home)
                .args(["-czf", "fixture.tgz", "package"])
                .status()
                .unwrap()
                .success()
        );
        let sha = hex::encode(sha2::Sha256::digest(std::fs::read(archive).unwrap()));
        let agent = find("gemini-cli").unwrap();
        let script = agent.install_script();
        assert!(script.starts_with(creance_vm::toolchain::TRUSTED_PATH_PREAMBLE));
        let script = script.replace(
            creance_vm::toolchain::TRUSTED_PATH_PREAMBLE,
            "export PATH=\"$HOME/bin:/usr/bin:/bin\"\n",
        );
        executable(
            &home.join("bin/curl"),
            "#!/bin/sh\nwhile [ $# -gt 0 ] && [ \"$1\" != -o ]; do shift; done\ncp \"$HOME/fixture.tgz\" \"$2\"\n",
        );
        std::fs::remove_file(home.join("bin/flock")).unwrap();
        let run = |s: &str| start_install(&home, "", s).wait_with_output().unwrap();
        let link = home.join(".local/bin/gemini");
        let pin = script
            .split_whitespace()
            .find(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
            .unwrap();
        let valid = script.replace(pin, &sha);
        assert!(!run(&script).status.success());
        assert!(!link.exists());
        let lock = std::fs::File::open(home.join(".cache/creance")).unwrap();
        fs4::FileExt::try_lock(&lock).unwrap();
        assert!(!run(&valid).status.success());
        assert!(!link.exists());
        drop(lock);
        let ok = run(&valid);
        assert!(
            ok.status.success(),
            "{}",
            String::from_utf8_lossy(&ok.stderr)
        );
        assert_eq!(
            std::fs::read_to_string(&link).unwrap(),
            "#!/bin/sh\necho fixture\n"
        );
        assert!(leftovers(&home).is_empty());
        std::fs::remove_dir_all(home).unwrap();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn copilot_checks_each_platform_archive_and_handles_multiline_versions() {
        use sha2::Digest;
        let agent = find("copilot").expect("GitHub Copilot CLI");
        let home = scratch("copilot");
        let link = home.join(".local/bin/copilot");
        // VS Code's system command bootstraps Copilot. It must never
        // satisfy detection or intercept the first launch.
        let shim = home.join("code/bin/copilot-shim/copilot");
        std::fs::create_dir_all(shim.parent().unwrap()).unwrap();
        executable(&shim, "#!/bin/sh\ntouch \"$HOME/ran-shim\"\n");
        std::os::unix::fs::symlink(&shim, home.join("bin/copilot")).unwrap();
        let path = std::ffi::OsString::from(format!("{}/bin:/usr/bin:/bin", home.display()));
        assert!(!asked(&agent.detect_script(), &home, &path).status.success());
        assert!(!started(&agent.start(), &home, &path, "").status.success());
        assert!(!home.join("ran-shim").exists());
        std::fs::create_dir_all(home.join("package")).unwrap();
        // npm marks bin entries executable on extraction. Exercise an
        // archive where the published mode does not already include +x.
        std::fs::write(
            home.join("package/copilot"),
            r#"#!/bin/sh
case "$1" in
  --version)
    v=1.0.129
    test ! -e "$HOME/updated" || v=1.0.130
    printf 'GitHub Copilot CLI %s.\nRun copilot update to check for updates.\n' "$v";;
  update) touch "$HOME/updated";;
  *) exit 3;;
esac
"#,
        )
        .unwrap();
        assert!(
            std::process::Command::new("tar")
                .current_dir(&home)
                .args(["-czf", "fixture.tgz", "package"])
                .status()
                .unwrap()
                .success()
        );
        let sha = hex::encode(sha2::Sha512::digest(
            std::fs::read(home.join("fixture.tgz")).unwrap(),
        ));
        executable(
            &home.join("bin/curl"),
            r#"#!/bin/sh
while [ $# -gt 0 ] && [ "$1" != -o ]; do shift; done
test "$3" = "https://registry.npmjs.org/@github/copilot-linux-$CREANCE_TEST_PAYLOAD/-/copilot-linux-$CREANCE_TEST_PAYLOAD-1.0.129.tgz" || exit 2
cp "$HOME/fixture.tgz" "$2"
"#,
        );
        let run = |arch: &str, script: &str| {
            let command = script.replace(
                creance_vm::toolchain::TRUSTED_PATH_PREAMBLE,
                "export PATH=\"$HOME/bin:/usr/bin:/bin\"\n",
            );
            start_install(&home, arch, &command)
                .wait_with_output()
                .unwrap()
        };
        let install = agent.install_script();
        let pins: Vec<_> = install
            .split(|c: char| !c.is_ascii_hexdigit())
            .filter(|part| part.len() == 128)
            .collect();
        assert_eq!(pins.len(), 2);
        assert_ne!(pins[0], pins[1]);
        std::fs::create_dir_all(link.parent().unwrap()).unwrap();
        for ((machine, arch), pin) in [("x86_64", "x64"), ("aarch64", "arm64")]
            .into_iter()
            .zip(pins)
        {
            executable(
                &home.join("bin/uname"),
                &format!("#!/bin/sh\necho {machine}\n"),
            );
            assert!(!run(arch, &install).status.success());
            assert!(!link.exists());
            let valid = install.replace(pin, &sha);
            std::os::unix::fs::symlink("personal", &link).unwrap();
            assert!(!run(arch, &valid).status.success());
            assert_eq!(
                std::fs::read_link(&link).unwrap(),
                std::path::Path::new("personal")
            );
            std::fs::remove_file(&link).unwrap();
            let installed = run(arch, &valid);
            assert!(installed.status.success(), "{installed:?}");
            assert_eq!(said(&installed), "ready copilot\n");
            assert!(link.is_file());
            assert!(run("no-second-download", &install).status.success());
            let updated = run(arch, &agent.update_script());
            assert!(updated.status.success(), "{updated:?}");
            assert_eq!(
                said(&updated),
                "GitHub Copilot CLI 1.0.129.\nGitHub Copilot CLI 1.0.130.\n"
            );
            std::fs::remove_file(home.join("updated")).unwrap();
            std::fs::remove_file(&link).unwrap();
            assert!(leftovers(&home).is_empty());
        }
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn nothing_the_guest_cannot_install_is_offered_for_install() {
        // F-153: the guest has node but no npm, and no pip, pipx or uv
        // (2026-12-14, on a real guest), and after provisioning there is no
        // administrator to add them. An install that needs one of them can
        // only fail; the panel says so instead of offering it.
        for a in REGISTRY {
            for needs in ["npm ", "npx ", "pip ", "pipx ", "uv "] {
                assert!(
                    !a.install.contains(needs),
                    "{}: the install needs {needs:?}, which the guest does not have",
                    a.id
                );
            }
        }
    }

    #[test]
    fn the_panel_and_the_terminal_go_through_the_registry() {
        // Where the two are wired: a handler that reads the bare fields
        // looks on the channel's PATH again (F-153).
        let production = |source: &str| source.split("#[cfg(test)]").next().unwrap().to_owned();
        let serve = production(include_str!("serve.rs"));
        assert!(serve.contains("&& let Some(launch) = terminal_launch(query)"));
        assert!(serve.contains("if agent.kind != \"cli\""));
        assert!(serve.contains("agent.desktop_script()"));
        assert!(!serve.contains("agent.launch.to_owned()"));
        assert!(
            serve
                .contains("guest_exec(ctx, &agent.detect_script(), GUEST_EXEC_BUDGET, None, None)")
        );
        assert!(!serve.contains("guest_exec(ctx, agent.detect,"));
        let term = production(include_str!("term.rs"));
        assert!(term.contains("stty rows {} cols {} 2>/dev/null; {}\","));
        // The statement brings its own `exec`; a second one in front of it
        // would make the PATH assignment the command.
        assert!(!term.contains("2>/dev/null; exec {}\","));
    }

    /// The PATH the tests look things up on: the administrator's, and
    /// nothing the machine running the tests may have installed for its
    /// user — `which` and `bash` are needed, an agent that happens to be
    /// here is not.
    fn a_path_with_no_agent_on_it() -> std::ffi::OsString {
        "/usr/bin:/bin".into()
    }

    fn executable(path: &std::path::Path, text: &str) {
        std::fs::write(path, text).unwrap();
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    // Both hosts exercise the guest scripts without Linux tools. Linux also
    // runs the same cases with the native utilities, including real flock.
    fn guest_fixture(home: &std::path::Path, script: &str, portable: bool) -> String {
        let body = script
            .strip_prefix(creance_vm::toolchain::TRUSTED_PATH_PREAMBLE)
            .unwrap();
        let bin = home.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let mut prefix = String::from("export PATH=\"$HOME/bin:/usr/bin:/bin\"\n");
        if portable {
            // Fail on accidental fallthrough even on hosts with GNU coreutils.
            for name in ["flock", "sha512sum", "timeout", "ln"] {
                executable(
                    &bin.join(name),
                    "#!/bin/sh\necho \"unavailable: $0\" >&2\nexit 127\n",
                );
            }
            prefix.push_str(
                r#"
flock() {
    [ "$#" = 2 ] && [ "$1" = -n ] && [ "$2" = 9 ] || return 2
    perl -MFcntl=:flock -e 'open my $fd, "<&=", 9 or die $!; flock($fd, LOCK_EX|LOCK_NB) or exit 1'
}
sha512sum() { shasum -a 512 "$@"; }
timeout() {
    [ "$1" = 30 ] || return 2
    perl -e 'alarm shift; exec @ARGV or die $!' "$@"
}
ln() {
    [ "$#" = 3 ] && [ "$1" = -T ] || return 2
    perl -e 'link $ARGV[0], $ARGV[1] or die $!' "$2" "$3"
}
"#,
            );
        }
        prefix + body
    }

    fn said(output: &std::process::Output) -> String {
        String::from_utf8_lossy(&output.stdout).into_owned()
    }

    fn scratch_home(tag: &str) -> std::path::PathBuf {
        let home =
            std::env::temp_dir().join(format!("creance-agents-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).unwrap();
        home
    }

    /// Asks what the panel asks, the way the workbench does: `bash --norc
    /// -s`, `home` standing for the session user's.
    fn asked(script: &str, home: &std::path::Path, path: &std::ffi::OsStr) -> std::process::Output {
        use std::io::Write as _;
        let mut child = std::process::Command::new("/bin/bash")
            .args(["--norc", "-s"])
            .env("PATH", path)
            .env("HOME", home)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(script.as_bytes())
            .unwrap();
        child.wait_with_output().unwrap()
    }

    /// Runs what the terminal is given last, under `sh -c` as sshd runs it.
    fn started(
        statement: &str,
        home: &std::path::Path,
        path: &std::ffi::OsStr,
        typed: &str,
    ) -> std::process::Output {
        use std::io::Write as _;
        let mut child = std::process::Command::new("/bin/sh")
            .args(["-c", statement])
            .env("PATH", path)
            .env("HOME", home)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(typed.as_bytes())
            .unwrap();
        child.wait_with_output().unwrap()
    }

    #[test]
    fn a_command_under_the_home_directory_is_found_and_started() {
        // F-153, executed with every entry that has directories of its own:
        // the command the installer put under the home directory, on no
        // PATH, is found by the panel's check and by what the terminal
        // runs. Each directory is tried on its own, with a command of the
        // same name on the PATH after it: the user's own install is the
        // one that runs.
        let home = scratch_home("lookup");
        let decoys = home.join("decoys");
        std::fs::create_dir_all(&decoys).unwrap();
        // Host tools such as VS Code can add a "copilot" to /usr/bin.
        // Nothing except the guest's lookup tools belongs on this PATH.
        let tools = home.join("tools");
        std::fs::create_dir(&tools).unwrap();
        for tool in ["which", "readlink"] {
            std::os::unix::fs::symlink(format!("/usr/bin/{tool}"), tools.join(tool)).unwrap();
        }
        let bare = tools.into_os_string();
        let with_decoys: std::ffi::OsString = {
            let mut path: std::ffi::OsString = decoys.clone().into();
            path.push(":");
            path.push(&bare);
            path
        };
        let entries: Vec<&AgentEntry> = REGISTRY
            .iter()
            .filter(|a| a.kind == "cli" && !a.home_bins.is_empty())
            .collect();
        assert_eq!(entries.len(), INSTALLABLE.len() + 1); // bare terminal
        for a in &entries {
            // Nothing anywhere: an agent is not found and has nothing to
            // run. (The bare terminal always has a shell to start.)
            if a.id != "terminal" {
                let absent = asked(&a.detect_script(), &home, &bare);
                assert!(!absent.status.success(), "{}: installed?", a.id);
                let nothing = started(&a.start(), &home, &bare, "");
                assert!(!nothing.status.success(), "{}: started?", a.id);
                executable(&decoys.join(a.launch), "#!/bin/sh\necho \"ran $0\"\n");
            }
            for dir in a.home_bins {
                for other in a.home_bins {
                    let _ = std::fs::remove_dir_all(home.join(other));
                }
                std::fs::create_dir_all(home.join(dir)).unwrap();
                executable(
                    &home.join(dir).join(a.launch),
                    "#!/bin/sh\necho \"ran $0\"\n",
                );

                // Asked with nothing of that name on the PATH: the answer
                // has to be the command under the home directory's.
                let present = asked(&a.detect_script(), &home, &bare);
                assert!(
                    present.status.success(),
                    "{} not found in {dir}: {:?}",
                    a.id,
                    present.stderr
                );
                let ran = started(&a.start(), &home, &with_decoys, "");
                assert!(ran.status.success(), "{}: {:?}", a.id, ran.stderr);
                let ran = said(&ran);
                assert!(
                    ran.contains(&format!("/{dir}/{}", a.launch)),
                    "{}: started something other than the command in {dir}: {ran:?}",
                    a.id
                );
                assert!(
                    !ran.contains("decoys"),
                    "{}: a command on the PATH ran in front of the user's: {ran:?}",
                    a.id
                );
            }
        }
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn each_installer_s_directory_is_one_the_panel_looks_in() {
        // F-153, executed: where each installer puts its command, read from
        // the installers themselves (2026-12-14). The command is put in that
        // one directory and nowhere else, and the panel has to find it —
        // an entry that lists a directory of its own and not this one is
        // found in the test above and still missed in the guest.
        let installers: &[(&str, &str)] = &[
            ("claude-code", ".local/bin"),
            ("codex", ".local/bin"),
            ("gemini-cli", ".local/bin"),
            ("aider", ".local/bin"),
            ("opencode", ".opencode/bin"),
            ("goose", ".local/bin"),
            ("kiro", ".local/bin"),
            ("copilot", ".local/bin"),
        ];
        let home = scratch_home("installers");
        let bare = a_path_with_no_agent_on_it();
        for (id, dir) in installers {
            let a = find(id).expect("an entry the panel can install");
            assert!(
                a.home_bins.contains(dir),
                "{id}: its installer puts the command in {dir}, and the panel does not look there"
            );
            std::fs::create_dir_all(home.join(dir)).unwrap();
            executable(
                &home.join(dir).join(a.launch),
                "#!/bin/sh\necho \"ran $0\"\n",
            );
            let present = asked(&a.detect_script(), &home, &bare);
            assert!(
                present.status.success(),
                "{id} not found where its installer puts it ({dir}): {:?}",
                present.stderr
            );
            let ran = said(&started(&a.start(), &home, &bare, ""));
            assert!(
                ran.contains(&format!("/{dir}/{}", a.launch)),
                "{id}: {:?}",
                ran
            );
            let _ = std::fs::remove_dir_all(home.join(dir));
        }
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn the_bare_terminal_finds_what_the_panel_installed() {
        // The bare terminal starts no agent of its own: what the user types
        // in it is looked up where the panel installs (F-153), with the
        // real shell the guest starts.
        let home = scratch_home("terminal");
        let mut installed = Vec::new();
        for a in REGISTRY
            .iter()
            .filter(|a| a.kind == "cli" && !a.install.is_empty())
        {
            let dir = a.home_bins[0];
            std::fs::create_dir_all(home.join(dir)).unwrap();
            executable(
                &home.join(dir).join(a.launch),
                "#!/bin/sh\necho \"ran $0\"\n",
            );
            installed.push((a.launch, dir));
        }
        let typed: String = installed
            .iter()
            .map(|(launch, _)| format!("{launch}\n"))
            .chain(std::iter::once("exit\n".to_owned()))
            .collect();
        let ran = started(
            &find("terminal").unwrap().start(),
            &home,
            &a_path_with_no_agent_on_it(),
            &typed,
        );
        let said = said(&ran);
        for (launch, dir) in &installed {
            assert!(
                said.contains(&format!("ran {}/{dir}/{launch}", home.display())),
                "{launch} was not found in {dir}: {said:?}"
            );
        }
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn goose_requires_bzip2_before_downloading_on_all_linux_guests() {
        let goose = find("goose").unwrap();
        let dir = scratch_home("no-bzip2");
        let out = asked(goose.install, &dir, dir.as_os_str());
        assert!(!out.status.success());
        assert!(String::from_utf8_lossy(&out.stderr).contains("bzip2"));
        assert!(goose.note.contains("bzip2"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn goose_uses_an_isolated_noninteractive_linux_installer() {
        let home = scratch("goose-env");
        let agent = find("goose").unwrap();
        let script = agent.install_script().replace(
            creance_vm::toolchain::TRUSTED_PATH_PREAMBLE,
            "export PATH=\"$HOME/bin:/usr/bin:/bin\"\n",
        );
        let out = start_install(
            &home,
            r#"#!/bin/sh
test "$CONFIGURE" = false || exit 2
case "$PWD" in "$HOME/.cache/creance/"*) ;; *) exit 3;; esac
mkdir -p "$HOME/.local/bin"
touch "$HOME/.local/bin/goose"
chmod +x "$HOME/.local/bin/goose""#,
            &script,
        )
        .wait_with_output()
        .unwrap();
        assert!(out.status.success(), "{out:?}");
        assert!(leftovers(&home).is_empty());
        std::fs::remove_dir_all(home).unwrap();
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

    /// A stand-in for curl that hands out whatever the test says the
    /// network answered — and a failure when the test says the download
    /// failed. Bounded: an installer that does not download to a file gets
    /// a refusal from it, never a standstill. bzip2 is stood in for too:
    /// an installer's guard looks for it, and whether the machine running
    /// the tests has it is not the tests' business.
    fn stand_in_for_curl(dir: &std::path::Path) {
        use std::os::unix::fs::PermissionsExt;
        std::fs::create_dir_all(dir.join("bin")).unwrap();
        let bzip2 = dir.join("bin/bzip2");
        std::fs::write(&bzip2, "#!/bin/sh\nexit 0\n").unwrap();
        std::fs::set_permissions(&bzip2, std::fs::Permissions::from_mode(0o755)).unwrap();
        executable(&dir.join("bin/node"), "#!/bin/sh\nexit 0\n");
        executable(&dir.join("bin/flock"), "#!/bin/sh\nexit 0\n");
        let curl = dir.join("bin/curl");
        std::fs::write(
            &curl,
            "#!/bin/sh\nwhile [ $# -gt 0 ] && [ \"$1\" != -o ]; do shift; done\n\
             [ $# -gt 0 ] || exit 2\nshift\n\
             [ \"$CREANCE_TEST_PAYLOAD\" != FAIL ] || exit 22\n\
             printf '%s\\n' \"$CREANCE_TEST_PAYLOAD\" > \"$1\"\n",
        )
        .unwrap();
        std::fs::set_permissions(&curl, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    /// Starts an install the way the workbench runs one, with the stand-in
    /// curl first on PATH and `dir` standing for the home directory. The
    /// command runs under an alarm: one that never returns must not pin
    /// the suite.
    fn start_install(dir: &std::path::Path, payload: &str, command: &str) -> std::process::Child {
        use std::io::Write as _;
        let mut child = std::process::Command::new("perl")
            .args(["-e", "alarm shift; exec @ARGV", "30", "bash", "-s"])
            .env(
                "PATH",
                format!(
                    "{}:{}",
                    dir.join("bin").display(),
                    std::env::var("PATH").unwrap()
                ),
            )
            .env("HOME", dir)
            .env("CREANCE_TEST_PAYLOAD", payload)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(command.as_bytes())
            .unwrap();
        child
    }

    /// What an install has left in the download directory.
    fn leftovers(dir: &std::path::Path) -> Vec<String> {
        std::fs::read_dir(dir.join(".cache/creance"))
            .map(|entries| {
                entries
                    .flatten()
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default()
    }

    fn scratch(tag: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("creance-install-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        stand_in_for_curl(&dir);
        dir
    }

    #[test]
    fn installers_refuse_what_is_not_a_script() {
        // S1, executed: each fetched installer runs under the workbench's
        // own prefix, with a `curl` that hands out whatever the network
        // hands out.
        let dir = scratch("refuse");
        let marker = dir.join("ran");
        let fetched_installers: Vec<&AgentEntry> = REGISTRY
            .iter()
            .filter(|a| a.install.contains("curl"))
            .collect();
        assert_eq!(
            fetched_installers.len(),
            INSTALLABLE.len(),
            "one per fetched installer"
        );
        for agent in fetched_installers {
            let command = format!("set -eo pipefail; {}", agent.install);
            let run = |payload: &str| {
                start_install(&dir, payload, &command)
                    .wait_with_output()
                    .unwrap()
            };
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
            // Only a pinned archive can install these CLIs. Even a shell script
            // must fail and must not leave a download or a command behind.
            if matches!(agent.id, "gemini-cli" | "copilot" | "opencode") {
                let bad = run(&format!("#!/bin/sh\ntouch '{}'", marker.display()));
                assert!(!bad.status.success() && !marker.exists());
                assert!(leftovers(&dir).is_empty());
                assert!(!dir.join(".local/bin").join(agent.launch).exists());
                continue;
            }
            assert!(!run("#!/usr/bin/python3\nexit 0").status.success());
            // A script runs...
            let script = run(&format!("#!/bin/sh\ntouch '{}'\n", marker.display()));
            assert!(
                script.status.success(),
                "{} refused a script: {:?} / {:?}",
                agent.id,
                script.stdout,
                script.stderr
            );
            assert!(marker.exists(), "{}: the script did not run", agent.id);
            // ...and whatever became of an install, its download goes with
            // it: nothing is left for a later one to run.
            assert!(
                leftovers(&dir).is_empty(),
                "{}: an install kept its download: {:?}",
                agent.id,
                leftovers(&dir)
            );
            let failed = run("FAIL");
            assert!(!failed.status.success(), "{}", agent.id);
            assert!(
                leftovers(&dir).is_empty(),
                "{} kept a download that failed: {:?}",
                agent.id,
                leftovers(&dir)
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn installs_at_once_do_not_share_a_download() {
        // F-154, executed. The workbench gives up on a stalled install;
        // the guest goes on running it. A retry used to take down the one
        // file every install downloaded to and put its own there, and the
        // first install read on from that. Here the first install waits
        // inside its script until the second has come and gone, then
        // checks that what it is running from is still its own.
        let dir = scratch("at-once");
        let agent = REGISTRY
            .iter()
            .find(|a| a.id == "claude-code")
            .expect("a fetched installer");
        let command = format!("set -eo pipefail; {}", agent.install);
        let (go, inside, verdict, own) = (
            dir.join("go"),
            dir.join("inside"),
            dir.join("verdict"),
            dir.join("own-copy"),
        );
        let first = format!(
            "#!/bin/sh\ntouch '{}'\nwhile [ ! -f '{}' ]; do sleep 0.05; done\nif cmp -s \"$0\" '{}'; then echo own > '{}'; else echo replaced > '{}'; fi\n",
            inside.display(),
            go.display(),
            own.display(),
            verdict.display(),
            verdict.display()
        );
        // What the stand-in writes: the payload and the newline printf adds.
        std::fs::write(&own, format!("{first}\n")).unwrap();
        let running = start_install(&dir, &first, &command);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !inside.exists() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(
            inside.exists(),
            "the first install never reached its script"
        );

        let second = start_install(&dir, "#!/bin/sh\necho ran\n", &command)
            .wait_with_output()
            .unwrap();
        assert!(second.status.success(), "{:?}", second.stderr);

        std::fs::write(&go, "").unwrap();
        let first = running.wait_with_output().unwrap();
        assert!(first.status.success(), "{:?}", first.stderr);
        assert_eq!(
            std::fs::read_to_string(&verdict).unwrap(),
            "own\n",
            "the first install ran on from a file that was not its own"
        );
        assert!(leftovers(&dir).is_empty(), "{:?}", leftovers(&dir));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn every_installer_download_is_sealed_against_the_guest_users_settings() {
        // F-172: one spelling for all of them, and it is the probe's own.
        let fetched: Vec<&AgentEntry> = REGISTRY
            .iter()
            .filter(|a| a.install.contains("curl"))
            .collect();
        assert_eq!(
            fetched.len(),
            INSTALLABLE.len(),
            "one per fetched installer"
        );
        for agent in fetched {
            // Only Codex also supplies a private curl function to the
            // vendor script. Both invocations must ignore guest settings.
            let calls = if agent.id == "codex" { 2 } else { 1 };
            assert_eq!(
                agent.install.matches("curl ").count(),
                calls,
                "{}",
                agent.id
            );
            assert_eq!(
                agent.install.matches("curl -q --noproxy ").count(),
                calls,
                "{}",
                agent.id
            );
            if agent.id == "opencode" {
                assert!(agent.install.contains(
                    "if curl -q --noproxy '*' -fsSL --proto '=https' --proto-redir '=https' --max-filesize 268435456 --connect-timeout 30 -m 120 -o \"$f\" -C - \"$url\""
                ));
                continue;
            }
            let limit = if agent.id == "copilot" {
                268435456
            } else {
                67108864
            };
            assert!(
                agent.install.contains(&format!(
                    "&& curl -q --noproxy '*' -fsSL --proto '=https' --proto-redir '=https' --max-filesize {limit} --connect-timeout 30 -m 120 -o \"$f\" "
                )),
                "{}: {}",
                agent.id,
                agent.install
            );
        }
    }

    #[test]
    fn the_installer_download_takes_no_setting_from_the_guest_user() {
        // F-172, executed with the real curl. The download line of an
        // installer — its URL pointed at a stand-in on loopback — runs in
        // a home whose `~/.curlrc` names a dead proxy, with the proxy
        // variables on the same dead port. It must still fetch what the
        // stand-in serves. The same line without `-q --noproxy '*'` fails
        // on that proxy: that is how the test shows it would notice the
        // options gone, and how the panel's hint used to be steered.
        use std::io::{Read, Write};
        let agent = REGISTRY
            .iter()
            .find(|a| a.id == "claude-code")
            .expect("a fetched installer");
        let sealed = "curl -q --noproxy '*' -fsSL";
        let at = agent.install.find(sealed).expect("the sealed download");
        let line = &agent.install[at..];
        let line = &line[..line.find(" && ").expect("the download ends")];
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let body = "#!/bin/sh\necho stood-in installer\n";
        // The stand-in answers until the test says it is done (it ends by
        // its deadline if nothing ever comes).
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let server = {
            let stop = stop.clone();
            std::thread::spawn(move || {
                listener.set_nonblocking(true).unwrap();
                let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
                let mut answered = 0usize;
                while answered < 2
                    && !stop.load(std::sync::atomic::Ordering::SeqCst)
                    && std::time::Instant::now() < deadline
                {
                    match listener.accept() {
                        Ok((mut stream, _)) => {
                            stream
                                .set_read_timeout(Some(std::time::Duration::from_secs(5)))
                                .unwrap();
                            let mut request = Vec::new();
                            let mut buf = [0u8; 2048];
                            loop {
                                let n = stream.read(&mut buf).unwrap_or(0);
                                if n == 0 {
                                    break;
                                }
                                request.extend_from_slice(&buf[..n]);
                                if request.windows(4).any(|w| w == b"\r\n\r\n") {
                                    break;
                                }
                            }
                            let _ = stream.write_all(
                            format!(
                                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                                body.len()
                            )
                            .as_bytes(),
                        );
                            answered += 1;
                        }
                        Err(_) => std::thread::sleep(std::time::Duration::from_millis(10)),
                    }
                }
                answered
            })
        };
        // A port nothing listens on, for the curlrc and the variables.
        let dead = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let dir = scratch("installer-curlrc");
        std::fs::write(
            dir.join(".curlrc"),
            format!("proxy = \"http://127.0.0.1:{dead}\"\nuser-agent = \"from-curlrc\"\n"),
        )
        .unwrap();
        let out = dir.join("downloaded");
        let run = |line: &str| {
            // A plain HTTP stand-in is allowed only in this test.
            let line = line.replace("--proto '=https'", "--proto '=http'").replace(
                "https://claude.ai/install.sh",
                &format!("http://127.0.0.1:{port}/install.sh"),
            );
            assert!(line.contains(&format!("127.0.0.1:{port}")), "{line}");
            // Read as the shell source it is in an installer: the quotes
            // around `*` are the shell's to take.
            std::process::Command::new("perl")
                .args([
                    "-e",
                    "alarm shift; exec @ARGV",
                    "30",
                    "sh",
                    "-c",
                    "f=\"$1\"; eval \"$2\"",
                    "curl",
                ])
                .arg(out.display().to_string())
                .arg(&line)
                .env("HOME", &dir)
                .env("http_proxy", format!("http://127.0.0.1:{dead}"))
                .env("HTTP_PROXY", format!("http://127.0.0.1:{dead}"))
                .env("https_proxy", format!("http://127.0.0.1:{dead}"))
                .env("HTTPS_PROXY", format!("http://127.0.0.1:{dead}"))
                .env("all_proxy", format!("http://127.0.0.1:{dead}"))
                .env("ALL_PROXY", format!("http://127.0.0.1:{dead}"))
                .env("no_proxy", "")
                .env("NO_PROXY", "")
                .output()
                .unwrap()
        };
        let sealed = run(line);
        assert!(
            sealed.status.success(),
            "a sealed download failed: {:?} / {:?}",
            sealed.stdout,
            sealed.stderr
        );
        assert_eq!(std::fs::read_to_string(&out).unwrap(), body);
        let _ = std::fs::remove_file(&out);
        let unsealed = run(&line.replace("curl -q --noproxy '*' ", "curl "));
        assert!(
            !unsealed.status.success(),
            "a download that honours ~/.curlrc went through: {:?}",
            unsealed.stdout
        );
        assert!(!out.exists(), "the unsealed download left a file");
        stop.store(true, std::sync::atomic::Ordering::SeqCst);
        assert!(server.join().unwrap() >= 1, "the stand-in was never asked");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
