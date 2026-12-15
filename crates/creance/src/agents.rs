//! 声明式 agent 注册表（0.8.5 工作台）：左侧面板的数据源。
//! 设计原则（PRODUCT-DEEP-0.8）：接入点是数据不是逐 agent 工程——
//! cli 类 = 安装命令 + 启动命令；desktop 类 = Xvnc 应用通道；
//! web 类 = 内置浏览器。懒安装：点图标=装，再点=开。
//!
//! 安全纪律：install/launch 命令在 guest 内执行（经 ssh 通道），
//! 永远不在 host 执行；命令模板是编译期常量不是用户输入，无注入面。
//!
//! 对齐客体实况（F-153）：安装脚本把命令放在会话用户的主目录下
//! （`~/.local/bin`、`~/.opencode/bin`），而客体里没有哪种 shell 的 PATH
//! 带这些目录。检测和启动都先把它们放到 PATH 前面，否则装完了面板照样
//! 说「未安装」。客体里也没有 npm、pip、pipx，靠它们安装的几条不提供安装，
//! 如实写着为什么。

use serde::Serialize;

/// Under the session user's home, in front of the PATH: where every
/// installer here puts its command except opencode, which has a directory
/// of its own.
const LOCAL_BIN: &[&str] = &[creance_vm::toolchain::AGENT_HOME_BIN];
const OPENCODE_BIN: &str = ".opencode/bin";
/// Every directory an installer here uses: what the bare terminal is
/// given, so what the panel installed can be typed there too.
const EVERY_HOME_BIN: &[&str] = &[creance_vm::toolchain::AGENT_HOME_BIN, OPENCODE_BIN];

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
        match self.path_assignment() {
            Some(path) => format!("{path}; {}", self.detect),
            None => self.detect.to_owned(),
        }
    }

    /// 工作台终端最后执行的那一段（sh 源码）：在同一条 PATH 上找到命令，
    /// 然后 `exec`——shell 被替换掉，关掉终端就是结束它，后面不留东西。
    pub fn start(&self) -> String {
        match self.path_assignment() {
            Some(path) => format!("{path}; exec {}", self.launch),
            None => format!("exec {}", self.launch),
        }
    }
}

/// An installer is fetched before it runs, and has to be a script before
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
/// the session user choose which network error it was shown. What the
/// installer script runs inside itself is that script's own business and
/// cannot be sealed from here.
macro_rules! installer {
    ($url:literal) => {
        concat!(
            "mkdir -p \"$HOME/.cache/creance\" && ",
            "f=\"$(mktemp \"$HOME/.cache/creance/install.XXXXXXXX\")\" && ",
            "trap 'rm -f \"$f\"' EXIT && ",
            "curl -q --noproxy '*' -fsSL --connect-timeout 30 -m 120 -o \"$f\" ", $url, " && ",
            "{ head -n 1 \"$f\" | grep -q \"^#!\" || ",
            "{ echo \"creance: 安装地址返回的不是脚本，已拒绝执行\" >&2; false; }; } && ",
            "bash \"$f\""
        )
    };
}

/// Stands in front of an installer whose package needs something the
/// guest may not have, on the architectures where its package is built
/// that way: says what is missing and stops, instead of letting the
/// installer fail further down in words that read like a network problem
/// (F-163).
macro_rules! needs_on {
    ($what:literal, $architectures:literal, $said:literal, $install:expr) => {
        concat!(
            "case \"$(uname -m)\" in ",
            $architectures,
            ") ",
            "command -v ",
            $what,
            " >/dev/null 2>&1 || ",
            "{ echo \"creance: ",
            $said,
            "\" >&2; exit 1; } ;; esac && ",
            $install,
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
        home_bins: LOCAL_BIN,
    },
    AgentEntry {
        id: "codex",
        name: "Codex CLI",
        kind: "cli",
        detect: "which codex",
        // The guest has node but no npm: this command could only fail.
        install: "",
        launch: "codex",
        note: "开源（openai/codex）。环境里没有 npm，面板装不了",
        home_bins: LOCAL_BIN,
    },
    AgentEntry {
        id: "opencode",
        name: "opencode",
        kind: "cli",
        detect: "which opencode",
        install: installer!("https://opencode.ai/install"),
        launch: "opencode",
        note: "开源（sst/opencode）",
        home_bins: &[OPENCODE_BIN, creance_vm::toolchain::AGENT_HOME_BIN],
    },
    AgentEntry {
        id: "gemini-cli",
        name: "Gemini CLI",
        kind: "cli",
        detect: "which gemini",
        install: "",
        launch: "gemini",
        note: "开源（google-gemini/gemini-cli）。只经 npm 发行，环境里没有 npm——装不了",
        home_bins: LOCAL_BIN,
    },
    AgentEntry {
        id: "aider",
        name: "aider",
        kind: "cli",
        detect: "which aider",
        // Neither pip nor pipx is in the guest.
        install: "",
        launch: "aider",
        note: "开源（paul-gauthier/aider）。要 pip 或 pipx，环境里都没有——装不了",
        home_bins: LOCAL_BIN,
    },
    AgentEntry {
        id: "goose",
        name: "goose",
        kind: "cli",
        detect: "which goose",
        // The repository moved, and its releases no longer carry
        // install.sh (2026-12-14: a 404 where the panel pointed). Its
        // Linux arm64 package is a .tar.bz2 and the guest has no bzip2
        // (2026-12-14, on a real guest): said before the installer
        // starts, naming what is missing.
        install: needs_on!(
            "bzip2",
            "aarch64|arm64",
            "goose 的 arm64 安装包是 .tar.bz2，解包要 bzip2，这个环境里没有——装不了",
            installer!(
                "https://github.com/aaif-goose/goose/releases/latest/download/download_cli.sh"
            )
        ),
        launch: "goose",
        note: "开源（aaif-goose/goose，原 block/goose）。arm64 的环境里没有 bzip2 就装不了",
        home_bins: LOCAL_BIN,
    },
    AgentEntry {
        id: "antigravity",
        name: "Antigravity",
        kind: "desktop",
        detect: "test -d /opt/antigravity || which antigravity",
        install: "",
        launch: "antigravity",
        note: "官方 Linux 桌面版；需手工装一次。若提示未装而实际已装，可能是老 provision 缺桌面资产——重建环境",
        home_bins: &[],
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
        home_bins: &[],
    },
    AgentEntry {
        id: "terminal",
        name: "终端",
        kind: "cli",
        detect: "true",
        install: "",
        launch: "bash",
        note: "guest 内的裸 shell",
        home_bins: EVERY_HOME_BIN,
    },
    AgentEntry {
        id: "kiro",
        name: "Kiro CLI",
        kind: "cli",
        detect: "which kiro-cli",
        install: installer!("https://cli.kiro.dev/install"),
        launch: "kiro-cli",
        note: "亚马逊官方 CLI；Linux glibc 2.34+ / musl 有官方安装器（2026-12 核实）",
        home_bins: LOCAL_BIN,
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
    fn an_installable_agent_is_looked_for_where_its_installer_puts_it() {
        // F-153. The installers put the command under the session user's
        // home, on no shell's PATH. An entry the panel can install and
        // never looks for there is installed for nothing.
        for a in REGISTRY.iter().filter(|a| !a.install.is_empty()) {
            assert_eq!(a.kind, "cli", "{}", a.id);
            assert!(
                a.home_bins.contains(&creance_vm::toolchain::AGENT_HOME_BIN),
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
        // The audit names one agent by its command; the panel looks for it
        // where the audit does.
        let audited = REGISTRY
            .iter()
            .find(|a| a.launch == creance_vm::toolchain::AGENT)
            .expect("the audited agent is in the registry");
        assert!(
            audited
                .home_bins
                .contains(&creance_vm::toolchain::AGENT_HOME_BIN)
        );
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
        for not_installable in ["codex", "gemini-cli", "aider"] {
            let a = find(not_installable).unwrap();
            assert!(a.install.is_empty(), "{}", a.id);
            assert!(a.note.contains("装不了"), "{}: {}", a.id, a.note);
        }
    }

    #[test]
    fn the_panel_and_the_terminal_go_through_the_registry() {
        // Where the two are wired: a handler that reads the bare fields
        // looks on the channel's PATH again (F-153).
        let production = |source: &str| source.split("#[cfg(test)]").next().unwrap().to_owned();
        let serve = production(include_str!("serve.rs"));
        assert!(serve.contains("launch: agent.start(),"));
        assert!(!serve.contains("agent.launch.to_owned()"));
        assert!(serve.contains("guest_exec(ctx, &agent.detect_script(), GUEST_EXEC_BUDGET)"));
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
        let bare = a_path_with_no_agent_on_it();
        let with_decoys: std::ffi::OsString = {
            let mut path: std::ffi::OsString = decoys.clone().into();
            path.push(":");
            path.push(&bare);
            path
        };
        let entries: Vec<&AgentEntry> = REGISTRY
            .iter()
            .filter(|a| !a.home_bins.is_empty())
            .collect();
        assert!(
            entries.len() >= 8,
            "{} entries have directories of their own",
            entries.len()
        );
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
            ("opencode", ".opencode/bin"),
            ("goose", ".local/bin"),
            ("kiro", ".local/bin"),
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
        for a in REGISTRY.iter().filter(|a| !a.install.is_empty()) {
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
    fn an_installer_that_needs_what_is_missing_says_so_before_it_starts() {
        // F-163, executed. goose's Linux arm64 package is a .tar.bz2; on
        // a real guest without bzip2 the installer died inside tar and the
        // panel blamed the network. The guard stands in for any such
        // installer: on the architectures named, with the tool missing, it
        // says what is missing and nothing runs; otherwise it steps aside.
        let dir = scratch("needs-on");
        let bin = dir.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let stand_in = |name: &str, body: &str| {
            use std::os::unix::fs::PermissionsExt as _;
            let path = bin.join(name);
            std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        };
        let run = |arch: &str, bzip2: bool| {
            stand_in("uname", &format!("echo {arch}"));
            let _ = std::fs::remove_file(bin.join("bzip2"));
            if bzip2 {
                stand_in("bzip2", "exit 0");
            }
            let guarded = needs_on!("bzip2", "aarch64|arm64", "缺 bzip2", "echo ran");
            // Under bash, the way the workbench runs an install: `pipefail`
            // is bash's, and `/bin/sh` on the Linux runner is dash.
            std::process::Command::new("/bin/bash")
                .args(["-c", &format!("set -eo pipefail; {guarded}")])
                .env("PATH", &bin)
                .output()
                .unwrap()
        };
        // Only the stand-ins are on the PATH: the machine running the test
        // has no say in whether bzip2 is there.
        let said = run("aarch64", false);
        assert!(!said.status.success(), "ran without bzip2");
        assert_eq!(String::from_utf8_lossy(&said.stderr), "creance: 缺 bzip2\n");
        assert!(said.stdout.is_empty(), "the installer ran");
        let said = run("arm64", false);
        assert!(!said.status.success(), "ran without bzip2");
        let aside = run("aarch64", true);
        assert!(aside.status.success(), "{:?}", aside.stderr);
        assert_eq!(String::from_utf8_lossy(&aside.stdout), "ran\n");
        let aside = run("x86_64", false);
        assert!(aside.status.success(), "{:?}", aside.stderr);
        assert_eq!(String::from_utf8_lossy(&aside.stdout), "ran\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn goose_is_guarded_where_its_package_needs_bzip2() {
        // F-163. On a real arm64 guest (2026-12-14) goose's installer
        // died inside tar for want of bzip2, and the entry did not say so.
        let goose = find("goose").expect("goose");
        assert!(
            goose
                .install
                .starts_with("case \"$(uname -m)\" in aarch64|arm64) command -v bzip2 "),
            "{}",
            goose.install
        );
        assert!(goose.note.contains("bzip2"), "{}", goose.note);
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
        assert_eq!(fetched_installers.len(), 4, "one per fetched installer");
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
        assert_eq!(fetched.len(), 4, "one per fetched installer");
        for agent in fetched {
            assert_eq!(agent.install.matches("curl ").count(), 1, "{}", agent.id);
            assert!(
                agent.install.contains(
                    "&& curl -q --noproxy '*' -fsSL --connect-timeout 30 -m 120 -o \"$f\" "
                ),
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
            let line = line.replace(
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
