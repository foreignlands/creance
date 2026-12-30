#!/bin/sh
# Permanent kill list. Run with sh -x for the literal commands and exit codes.
set -eu
cd "$(dirname "$0")/.."

absent() {
    # Only an exhaustive search with no matches is green. CI images without
    # ripgrep use the same POSIX EREs. The independent reviewer must use rg.
    if command -v rg >/dev/null 2>&1; then
        set -- rg -n --no-ignore --hidden "$@"
    else
        set -- grep -rEn "$@"
    fi
    if "$@"; then
        echo "retired code found: $*" >&2
        exit 1
    else
        status=$?
        [ "$status" = 1 ] || exit "$status"
    fi
}

absent 'CREANCE_AUTOCLICK|wait_for_serve|drop\(listener\)|serve::serve\(' app/src crates/creance/src crates/creance/tests
absent 'config::load\(&config::config_path\(\)\)|^[[:space:]]*&config::config_path\(\),' crates/creance/src/gateopen.rs
absent 'creance_vm::config::config_path\(' crates/creance-proxy/src/service.rs
absent 'save_rotating_revision|let mut relocated = existing\.clone\(|previous = std::fs::read\(.*\)\.ok\(\)|选择已回滚' crates/creance-proxy/src
absent "done:[[:space:]]*'创建完成'|<button className=\"fr__help\"" ui/src/next/FirstRun.tsx
absent 'fn apply(_to)?\(|creance_proxy::load\(.*\)\.unwrap_or_default\(' crates/creance/src/apply.rs
absent '配置已写入，可执行 creance setup' crates/creance/src/cmds/identity.rs
absent '^[[:space:]]*cargo build --release|0755 target/release/creance' scripts/install.sh
absent 'apply::apply\(|Store::import\(|service::start\(profile, &store\)' crates app/src
absent 'fn import\(|\.import\(' crates/creance-proxy/src/store.rs crates/creance/src/cmds/proxy.rs crates/creance/src/serve.rs crates/creance/tests/backup.rs
absent 'let count = store\.count\(\)|std::fs::read\(file\)' crates/creance/src/cmds/proxy.rs
absent 'i \+ 2 < bytes\.len\(\) \+ 1|in_single = data\.get\(' crates/creance-proxy/src
absent 'xterm-globals|FitAddon\.FitAddon|(^|[^[:alnum:]_])(termObj|termWs|fitObj|termForWebgl)([^[:alnum:]_]|$)|wiz-done|scan-name-|onclick="importLocal|fr__feedok|c-spinner|c-rotate|c-button--disabled|rebuilding:|清理旧环境磁盘' ui/src ui/*.html
absent '^[[:space:]]*npm run build|git status --porcelain' scripts/check-ui-dist.sh
absent 'NIGHT-AUDIT-BRIEF-2026-12-(13|14|15-R1[0-3]|15-R9)(-R[5-8])?\.md|04-node-list\.png|05-terminal-open\.png|p1-pipeline-main\.png' ./*.md docs

# Configuration-bound gates, recorded runtime revisions and recoverable proxy changes.
absent 'daemon_serving|retire_stale_record|wait_for_gate_record|GATE_RECORD_WAIT|spawn_daemon|gate::open\(' crates app/src harness/tools
absent '^pub fn open\(' crates/creance-gate/src/gate/client.rs
absent 'normalized\.proxy_revision[[:space:]]*(=|\.clear\()|同理 proxy_revision' crates/creance-vm/src/config.rs
absent 'recorded: Option<Config>|recorded: None|inner\.recorded = Some\(' crates/creance-gate/src/gate
absent 'inner\.recorded\.as_ref\(\)\.unwrap_or|strip_config\(|SyncOutcome|sync_proxy_revision_with|let _ = creance_vm::running::record_running|if command\.action != "close"' crates/creance-gate/src/gate/core.rs
absent 'assign_endpoint\(|commit_revision\(|fn start_managed\(|start_managed\(' crates/creance-proxy/src crates/creance/src
absent 'let _ = client\.sync_proxy_revision\(|println!\("endpoint: \{\}"|fn select_node\(|fn gate_instance_dir\(\)|插件按全局 gate 记录定位' crates/creance/src
absent 'tunnel::ensure\(|gate::GateClient::open\(' crates/creance/src/cmds/vm.rs crates/creance/src/gateopen.rs

absent 'return cmd_proxy_select\(node\)|gate::close_gates\(|start_with_revocation\(profile, path, \|\|' crates/creance/src/cmds/proxy.rs
absent 'fn wait_for<' crates/creance/src/gateopen.rs
absent 'running::record_running\(' crates/creance/src/cmds/vm.rs
absent 'migrate_secrets\(|store\("(proxy_url|approval_bot_token)", &cfg\.|mut store: impl FnMut\(&str, &str\)' crates/creance/src/cmds/identity.rs
absent 'select_and_apply\(|remove_source_and_apply\(' crates app/src harness/tools
absent 'gate::GateClient::open\(' crates/creance/src app/src

absent 'h2_empty_bearer_fail_open|h3_exit_drift_detection_gap|h4_fingerprint_covers_proxy_fields|h4_record_token_rewrite|h3_f043_close|h3_transactional_pieces|gate_record_fixture|after node switch, mutating command still accepted|up 去重放行' harness/tools
absent 'gate daemon unavailable or unverified|No daemon, no record, no answer: the gate is closed' crates/creance/src/serve.rs
absent 'still_owner|self\.call\("GET", "/status", None\)' crates/creance-gate/src/gate
# Recovery, private approval records, transport and guest-only Agent installation.
absent 'cmd_keychain_migrate\(\)|Commands::KeychainMigrate =>|migration_bytes\(' crates/creance/src/cmds/identity.rs crates/creance/src/main.rs
absent 'prune_expired\(|fn grant_valid\(|fn grant_path\(|fn write_grant\(|GRANT_TTL_SECS' crates/creance/src/approve.rs crates/creance-gate/src/gate/plugin.rs
absent 'read_to_string\(|read_dir\(|remove_file\(|ensure_private_dir\(' crates/creance-vm/src/approval.rs
absent 'local,id=host0,path=\{\},security_model=mapped-xattr|joined\.contains\("path=/home/me/ws"\)' crates/creance-vm/src/qemu/runner.rs
absent 'filter\(\|\(k, _\)\| !STRIPPED|for name in STRIPPED' crates/creance-vm/src/vm.rs
absent 'macro_rules! installer |\binstaller!\(|for not_installable in|环境里没有 npm|pip 或 pipx|curl -q --noproxy .+ -fsSL --connect-timeout' crates/creance/src/agents.rs
absent 'set -eo pipefail; \{\}", agent\.install|\(_, WireState::Ready\) => NetworkNow::WireUp|\.map\(\|l\| l\.chars\(\)\.take\(160\)' crates/creance/src/serve.rs
absent "^[[:space:]]+await j\\('/api/agents/install'" ui/src/legacy/workbench-app.js
absent 'needs_on!|macro_rules! needs_on|arm64 的环境里没有 bzip2' crates/creance/src/agents.rs
absent 'let _ = crate::toolchain::refresh|crate::toolchain::forget\(' crates/creance/src/cmds/vm.rs crates/creance/src/serve.rs
# Native clients must not be mistaken for a directory or an unconfirmed dispatch.
absent 'test -d /opt/antigravity|& echo launched|which (chatgpt|claude-desktop)|status\.trim\(\)\.ends_with\("up"\)|^[[:space:]]*desktop_close\(ctx\);' crates/creance/src
absent "a\.kind !== 'cli'|if \(!d\.installed\) \{ log\(a\.name| 在桌面中|已在 guest 桌面启动|^[[:space:]]*openDesk\(a\);" ui/src/legacy/workbench-app.js
absent 'oauth channel torn down|X 桌面、浏览器全部回收|creance-oauth[[:space:]]+stop|oauth_started_desktop' crates/creance/src/cmds/vm.rs
absent 'let mut stdin_open = true|stdin_open = false' crates/creance/src/desktop.rs
absent 'pendingAgents\.has\(a\.id\)|pendingAgents\.add\(a\.id\)' ui/src/legacy/workbench-app.js
absent 'crate::agents::find\(id\)' crates/creance/src/readiness.rs
absent 'test -L "\$desktop_exec" && test -f "\$desktop_exec" && test -x "\$desktop_exec"' crates/creance/src/agents.rs
absent 'cat > "\$dir/request"|chmod 755 "\$dir/request"' crates/creance-vm/src/desktop/setup.sh
absent 'download\(pkg.url, deb, pkg.size or LIMIT\)|pkg.size is None or deb.stat' crates/creance-vm/src/desktop/installer.py
absent 'codex-launcher" && test -f "/usr/share/applications|/usr/bin/opencode" && \{ grep|echo .(来宾缺少桌面安装组件|未确认桌面安装结果)' crates/creance/src/agents.rs
absent 'sys.exit\(reply.decode|sys.exit\("来宾安装服务' crates/creance-vm/src/desktop/request
# The installer is embedded in the sh -c bootstrap.
absent "^[[:space:]]*#.*'" crates/creance-vm/src/desktop/installer.py
# The package cache is independent of disposable staging. Retry exact missing bytes.
absent '\*CURL, "--max-time"' crates/creance-vm/src/desktop/installer.py
absent '^[[:space:]]{12}shutil\.rmtree\(cache\)$' crates/creance-vm/src/desktop/installer.py
absent 'def fetch_package\(|def download\(url, path, limit, start=None\)|\.with_suffix\(f"\.part-|--retry-all-errors|fetch_package\(pkg, deb\)|pool\.map\(fetch, range\(0, pkg.size, chunk\)\)' crates/creance-vm/src/desktop/installer.py
# Signed desktop installation. Retain manual Antigravity and existing system packages.
absent 'panel_only_installs_the_supported_clis|a\.install\.is_empty\(\) && a\.update\.is_empty\(\)|来宾需已安装 (Claude Desktop|含 Codex|OpenCode 官方)' crates/creance/src
absent '桌面入口只启动已准备好的原生应用|面板不会修改系统软件源、自动安装桌面包|are already installed in the VM' README.md docs/QUICKSTART.md
absent '(^|[^a-z])sudo[[:space:]]|--no-sandbox|--disable-setuid-sandbox|apt-key|dpkg -i |--allow-unauthenticated|--ignore-time-conflict|--skip-verify|userns=0|User=root|apt-get (update|install)' crates/creance-vm/src/desktop
for old in ui/src/vendor/novnc.d.ts ui/dist/assets/desktop-BhOtdKws.js harness/tools/r5-race-probe/main.rs harness/tools/r5-race-probe/README.md ui/src/xterm-globals.ts docs/NIGHT-AUDIT-BRIEF-2026-12-13.md \
    docs/BRIEF-2026-12-02-vz-native.md docs/SPIKE-BRIEF-2026-11-29-native-ui.md \
    docs/CLEANUP-REVIEW-2026-12-07.md docs/RELEASE-PLAN-2026-12-07.md \
    docs/NIGHT-AUDIT-BRIEF-2026-12-13-R[56].md docs/NIGHT-AUDIT-BRIEF-2026-12-14-R[78].md \
    docs/NIGHT-AUDIT-BRIEF-2026-12-15-R9.md docs/NIGHT-AUDIT-BRIEF-2026-12-15-R1[0-3].md \
    docs/ui-audit-2026-11-29/04-node-list.png docs/ui-audit-2026-11-29/05-terminal-open.png \
    docs/ui-audit-2026-11-29/p1-pipeline-main.png; do
    if [ -e "$old" ] || [ -L "$old" ]; then
        echo "retired file found: $old" >&2
        exit 1
    fi
done
# Desktop viewer must switch scale modes and recreate its own disconnected client.
absent 'const rfb = new RFB\(screenEl, url, \{\}\)|\.scaleViewport = true;|连接中断——桌面未在运行|detail\?\.reason' ui/src/desktop.ts
# Desktop: no per-writer TCP clones or split writes, no default shrink or stale one-minute viewer.
absent 'ws::write_frame\(&mut (socket|stream),|let writer = stream\.try_clone\(|pump_frames\(mut socket: TcpStream' crates/creance/src/desktop.rs
absent 'let fit = true|60_000|idle === undefined|\.resizeSession = true' ui/src/desktop.ts
absent 'with no automatic reattach|vi\.advanceTimersByTime\(59_000\)' ui/src/__tests__/desktop-viewer.test.ts
absent '持续隐藏约一分钟后也会暂停' docs/QUICKSTART.md
# Optional agents: no implicit root installation or Claude-only readiness.
absent 'creance-claude-install[.]sh|claude[.]ai/install[.]sh|command -v claude\b|claude installer' crates/creance-vm/src/provision.rs
absent 'pub const AGENT:|creance-egress claude|[.]agents\b|\b(toolchain|guest)::AGENT\b|未安装的 Agent|还没有安装 ' crates/creance-vm/src/toolchain.rs crates/creance/src/agents.rs crates/creance/src/toolchain.rs crates/creance/src/readiness.rs crates/creance/src/serve.rs
absent 'OpenAgents|open_agents|可选 Agent 未安装' crates/creance/src ui/src
absent 'AGENT_HOME_BIN' crates/creance-vm/src
# Linux application entry, activation, and first-boot observation.
absent 'status_get\(|set_tooltip\(|\.tooltip\(|GET /api/status|Err\(e\) => std::process::exit\(lifecycle::exit_code\(Err\(e\)\)\)' app/src/main.rs
absent 'next: creance init && creance doctor|install -m 0755 .*release/creance" "\$BIN_DIR/creance"' scripts/install.sh
absent 'applications/creance\.desktop' scripts/package-installers.sh
absent 'MAX_WAIT_MS|已等待 20 分钟|10–20 分钟' ui/src/api/operations.ts ui/src/next/FirstRun.tsx
# Native apps don't need a maximized browser, but OAuth may join the X session.
absent "j\\('/api/desktop/open', \\{\\}\\)" ui/src/legacy/workbench-app.js
absent 'set_desktop\(ctx, (true|false)\)|open_session\(&ctx.profile, &instance\)' crates/creance/src/serve.rs
absent 'oauth channel already up' crates/creance-vm/src/provision.rs
absent 'after="\$\("\$agent" --version\)"' crates/creance/src/agents.rs
absent 'if \[ ! -e "\$prefix/proxy-core/mihomo" \]|if \[ ! -x "\$prefix/proxy-core/mihomo" \]' scripts/install.sh
# The launcher asks before installing, and doesn't substitute one generic glyph per kind.
absent '安装与使用说明|打开或安装|尝试打开|class="glyph" aria-hidden="true"' ui/src/legacy/workbench-app.js ui/src/design-mock/launcher.tsx ui/src/workbench/launcher.ts
absent '打开或安装|尝试打开|在隔离环境中打开应用。首次使用时按需安装' docs/QUICKSTART.md ui/index.html ui/dist/index.html ui/dist/assets/main-*.js
absent '(^|[[:space:]])\.wb \.glyph|\.entry \.glyph' ui/src/workbench/launcher.css
absent '#1a6fe0|#ececf0|#f0f0f4|#1b1b1f' ui/src/ui/tokens.css
# A menu always belongs to the desktop user's search path.
absent 'XDG_DATA_HOME:-"\$prefix/share"' scripts/install.sh
absent '^[[:space:]]*closeTerm\(\);|updating && activeTerminal\?\.agentId' ui/src/legacy/workbench-app.js
absent "recommendation = \\['start_environment', 'refresh_status'\\]" ui/src/legacy/workbench-app.js
absent '\bprovision\(|Math.min\(POLL_INTERVAL_MS, remaining\(\)\)' ui/src
absent 'run cage stop|cage (instance directory|profile record|configuration|JSON configuration|timezone)|Cage 代理配置无效|请在网络与代理设置中确认出口地区|尚未绑定出口规则，请在设置中' crates/creance-vm/src/running.rs crates/creance-vm/src/config.rs crates/creance-vm/src/exit_policy.rs crates/creance-proxy/src/store.rs
absent '^TOOLCHAIN_BUDGET=300$|^  timeout 90 apt-get update|^    nat_allows: &\[&str\],' crates/creance-vm/src/provision.rs
absent 'Duration::from_secs\(1200\)|agent installer|First boots download nothing' crates/creance-vm/src/qemu/mod.rs
absent 'script.contains\("-m 120"\)' crates/creance-vm/src/lima.rs
absent 'std::fs::write\(&file, "12345|no such process running' crates/creance-vm/src/pidfile.rs
absent 'invalid cage JSON|cannot read cage configuration|run cage stop' crates/creance/src crates/creance/tests ui/src
# First run, workbench, and viewer share one palette and external-only script policy.
absent 'strict_scripts|legacy transitional CSP|script-src .self. .unsafe-inline.' crates/creance/src/serve.rs
absent 'wizardShouldShow|openWizard|closeWizard|renderWizard|wizNext|wiz-dismissed|wiz-hostdl|wizard-mask|KIND_COLOR|scrollIntoView|contained workspace|height:560px|height:380px|onclick=' ui/src/legacy ui/index.html ui/src/workbench/__tests__/readiness.test.ts
absent 'next shell static ok|creance booting|next shell</title>|background:#000' ui/next.html ui/src/next/boot.tsx
absent 'prefers-color-scheme|#[0-9A-Fa-f]{6}|rgba?\(' ui/src/legacy/workbench.css
absent 'launch: agent\.start\(\),|path\.starts_with\("/api/term"\)' crates/creance/src/serve.rs
absent 'WHITELIST_DIRS' ui/src/ui/__tests__/token-discipline.test.ts
absent "^import .* from '@xterm/" ui/src/legacy/workbench-app.js
absent 'fr__brand|className="fr__mark"|<Boxes size=|right column floats|width: 360px' ui/src/next/FirstRun.tsx ui/src/next/first-run.css
absent 'st-tz.*timezone \|\|' ui/src/legacy/workbench-app.js
absent '第一次点会自动安装|未安装的点击即安装|安装完成后自动打开|装好直接打开|hint="点击安装"' ui/src/design-mock ui/src/dev-kit docs/DESIGN-SPEC-0.10.md
absent '(@novnc/novnc|noVNC|scaleViewport|resizeSession|\bRFB\b)' ui/src ui/dist ui/vite.config.ts ui/package.json ui/package-lock.json crates/creance/src/desktop.rs
absent '127\.0\.0\.1:5900|"-W"|RFB frames' crates/creance/src/desktop.rs
absent 'noVNC|novnc' crates/creance/src/serve.rs crates/creance-vm/src/provision.rs crates/creance/src/cmds/vm.rs
absent 'path\.starts_with\("/api/desktop-ws"\)' crates/creance/src/serve.rs
absent 'if \(!ready\) pointer_position|poll\(fds,2,125\)' crates/creance-vm/src/display/display.c
absent '来宾桌面通道已打开|viewer\.scaleViewport|sentText' ui/src/display ui/src/desktop.ts ui/src/legacy/workbench-app.js
absent 'const AUDIT_END: .*audit v1|strip_suffix\("missing claude' crates/creance/src/toolchain.rs
absent 'header\[3\] > 5|"exec /usr/local/bin/creance-display",' crates/creance/src/desktop.rs
absent 'kind >= 1 && kind <= 3 && \(shown \|\|' ui/src/display/session.ts
absent 'DISPLAY=:99 LANG="\$SESSION_LOCALE"' crates/creance-vm/src/provision.rs
absent '^DISPLAY=:99 /usr/bin/setsid \{\}|^ +"export TERM=xterm-256color; stty rows' crates/creance/src/agents.rs crates/creance/src/term.rs
absent '\b(shortcuts|catalog)\(' ui/src/design-mock/launcher.tsx ui/src/workbench/__tests__/launcher.test.ts
absent 'function shortcuts\(|function catalog\(|pick-arrow' ui/src/workbench/launcher.ts ui/src/workbench/launcher.css ui/src/legacy/workbench-app.js
absent '再次点击启动|if \(updating && !a\.updatable\) return' ui/src/legacy/workbench-app.js ui/src/workbench/__tests__/readiness.test.ts
absent 'def install\(name, root\):|name = request\[:-1\]\.decode|def publish\(staged, live\):' crates/creance-vm/src/desktop/installer.py
absent 'every_installable_cli_has_an_explicit_update_and_non_agents_do_not|assert!\(a\.update\.is_empty\(\)\)' crates/creance/src/agents.rs
absent 'exec /usr/local/bin/creance-display|/usr/local/bin/creance-display --check' crates/creance/src/desktop.rs
absent 'display_build_is_first_boot_only|First boot only\. Input comes from' crates/creance-vm/src/provision.rs crates/creance-vm/src/display
absent 'if agent.kind == "desktop" \{' crates/creance/src/serve.rs
absent "which antigravity|需要你先在来宾中安装" crates/creance/src/agents.rs
absent "the_question_is_the_first_boot_audit_closed_by_the_last_line|a\[.updatable.\], cli\);" crates/creance/src/toolchain.rs crates/creance/src/serve.rs
absent "如需桌面，请先备份磁盘和工作区" crates/creance/src/readiness.rs crates/creance/src/toolchain.rs
absent '^[[:space:]]*curl .*creance-(node|mihomo|chrome)|/tmp/creance-(node[.]tar[.]gz|mihomo[.]gz|chrome[.]zip)' crates/creance-vm/src/provision.rs
absent 'seed::build\(std::path::Path::new\(&dir\), &user_data, &meta_data\)\?' crates/creance-vm/src/qemu/mod.rs
absent 'xdg-desktop-portal-gtk libsecret-1-0 libxtst6|dbus-update-activation-environment .*--all' crates/creance-vm/src/provision.rs
absent '^[{]utf8[}]DISPLAY=:99 /usr/bin/setsid [{][}] 9|--password-store=basic.*9<&-' crates/creance/src/agents.rs
absent "gnome-keyring-daemon.*then set -- --password-store" crates/creance/src/agents.rs
absent "^[ ]*secret_store = if self.id ==|xdg-mime default|xdg-settings set" crates/creance/src/agents.rs crates/creance/src/claude-session.sh
absent 'shell_installer!\([[:space:]]*"https://chatgpt\.com/codex/install\.sh"[[:space:]]*\)' crates/creance/src/agents.rs
absent 'if /usr/bin/env .*apt-get install .*--no-install-recommends gcc' crates/creance-vm/src/provision.rs
absent '首启后 .*claude.* 没装上|下载与 claude 安装必然失败' docs/QUICKSTART.md
absent 'const ready = status[.]onboarding_complete|const first_run = [(]await readWithTimeout<StatusResponse>' ui/src/next/boot.tsx ui/src/next/FirstRun.tsx
absent 'let fit = false|fitted = false|Math\.min\(viewport\.clientWidth / canvas\.width|starts at one guest pixel per CSS pixel|disabled>适应窗口' ui/src/desktop.ts ui/src/display/session.ts ui/src/__tests__/desktop-viewer.test.ts ui/desktop.html
# Physical keys and the window shortcut share the same evdev encoder. The
# viewer must never turn a window request into a shared-session shutdown.
absent 'function key\(e: KeyboardEvent\)|return \{ cursor, position, close \}' ui/src/display/controls.ts
absent '/api/desktop/close|window\.close\(' ui/src/desktop.ts ui/src/display/session.ts ui/src/display/controls.ts
absent 'disabled=[{]busy[^}]*[}] onClick=[{](importSubscription|importPaste|scanLocal|refreshProxy|[(][)] => importLocal)' ui/src/next/FirstRun.tsx
absent 'check_pid\(' crates/creance/src/cmds/stop.rs
absent 'libc::flock|IntoRawFd::into_raw_fd|flock\(&guard, FlockOperation|flock\(&file, FlockOperation::NonBlockingLockShared' crates/creance-vm/src/qemu/mod.rs
absent 'signal_alive\(' crates/creance-vm/src/pidfile.rs
absent '"qemu/mod.rs" => [(]4, 0[)]' crates/creance-vm/src/qemu/mod.rs
absent 'opencode[.]ai/(v2/)?install|官方 CLI 安装器，优先使用' crates/creance/src/agents.rs
# Guest command tests must not use the home itself as PATH or the generic
# installer fixture (which stubs flock with unconditional success).
absent 'asked\(.*&home, home\.as_os_str\(\)|scratch\("opencode-resume"\)|find\("opencode"\)\.unwrap\(\)\.install_script\(\)\.replace\(' crates/creance/src/agents.rs
# Skipped probes cannot be the reason for a failed operation. Never set process-wide umask in tests.
absent 'no environment, so the guest probes are not enforced|\bumask\(' crates/creance/src/serve.rs
# Local models: no blind dispatch, browser-to-Ollama traffic, or unverified runtime installers.
absent 'if self.id == "claude-desktop" \{|\{privacy\}exec \{\}' crates/creance/src/agents.rs
absent 'localhost:11434|127[.]0[.]0[.]1:11434|/api/(pull|tags|ps)|fetch\(' ui/src/workbench/local-models.ts
absent 'ollama[.]com/install[.]sh|releases/latest|curl.*\| *(sh|bash)|systemctl|sudo ' crates/creance/src/local-model-runtime.sh
absent '0[.]0[.]0[.]0|host[.]docker[.]internal|11434|shell=True' crates/creance/src/local-models.py
absent 'from_value::<api::LocalModelRequest>' crates/creance/src/serve.rs
absent 'Creance 不会自动安装模型|OLLAMA_HOST=127[.]0[.]0[.]1:11434' docs/QUICKSTART.md
absent 'models-restore.*models[?][.]selected|models-restore.*hidden = !selected;' ui/src/legacy/workbench-app.js
absent 'max-time 240 |timeout=1800\)' crates/creance/src/local-model-runtime.sh crates/creance/src/local-models.py
absent '正在准备 .+可能需要几分钟' ui/src/legacy/workbench-app.js
absent 'profile\(root, name, template\)|49374|state/opencode/service[.]json' crates/creance/src/local-models.py
absent 'OLLAMA_NOPRUNE="0"|OLLAMA_MODELS=str\(root / "library"\)' crates/creance/src/local-models.py
absent 'if curl -q --noproxy|--retry-all-errors' crates/creance/src/local-model-runtime.sh
absent '自动使用来宾可用的 GPU。宿主显卡不会自动直通。' ui/index.html ui/src/workbench ui/src/design-mock/launcher.tsx
absent 'shell=True|os[.]system\(|0[.]0[.]0[.]0|11434|--dangerously|--yolo|--auto-approve|host[.]docker[.]internal' crates/creance/src/gpu-guest.py crates/creance/src/gpu-host.py
absent 'os[.]replace\(|[.]run\(.*solution[.]py' crates/creance/src/gpu-guest.py
absent 'RemoteForward|"-R"|"-L"|11434|0[.]0[.]0[.]0' crates/creance/src/serve/local_code.rs
absent 'localCode\(\{\s*(file\s*,\s*task|task\s*,\s*file)\s*\}\)|LocalCodeRequest = \{ file: string, task: string, \}' ui/src/legacy/workbench-app.js ui/src/api/types.gen.ts
absent 'version[.]stdout[.]strip\(\) != b"2[.]6[.]7"|\["filePath"\]|"--title", "Creance", prompt' crates/creance/src/gpu-guest.py
absent 'typed_action::<api::LocalCodeRequest>\(body, \|req\| local_code::run' crates/creance/src/serve.rs
absent 'if hashlib[.]sha256\(raw\)[.]hexdigest\(\) != digest:' crates/creance/src/local-models.py
# GPU coding accepts a bounded file set, checks each change, and only adopts a new copy.
absent 'code-file\b|Python 单文件|localCode\(\{instance, file, task\}\)|LocalCodeRequest = \{ instance: string, file: string|LocalCodeResponse = \{ file: string' ui/index.html ui/src/legacy/workbench-app.js ui/src/api/types.gen.ts ui/src/workbench ui/src/design-mock/launcher.tsx
absent 'data[.]file.*proposal-|[.]diff.*innerHTML|innerHTML.*[.]diff' ui/src/workbench/local-models.ts ui/src/legacy/workbench-app.js
absent 'req[.]file\b|r[.]file\b|only_validated_receipts_confirm_edits|local_code_only_accepts_one_guest_python_file' crates/creance/src/serve/local_code.rs crates/creance/src/serve.rs
absent 'task\["file"\]|Read and modify solution[.]py|part\["state"\]\["input"\]\["path"\].*== work / "solution[.]py"|def publish\(directory, content\)' crates/creance/src/gpu-guest.py
absent 'weight = home / "[.]ollama/models/blobs"|libs = \[home / "[.]local/lib/ollama' crates/creance/src/gpu-host.py
absent 'first == \{"ready": True\}|"Edited solution[.]py \("|set\(message\) == \{"file", "edits"\}|if count < 5|range\(6\)|root = private_root\(installing\)' crates/creance/src/gpu-host.py
absent 'relay[.]turns >= 5|server[.]turns >= 5|emit\(\{"ready": True\}\)' crates/creance/src/gpu-guest.py
absent '需提前在运行 Creance 的主机用户下备好|本功能不会自动下载主机文件|任务限五轮模型请求' docs/QUICKSTART.md
# Local app artwork and launcher. Never take image URLs or SVG paths from guest data.
absent 'const symbols: Record|function mark\(|app-mark mark-|[.]iconUrl|[.]icon_url|<path d=.*path' ui/src/workbench/launcher.ts
absent 'mark-(clay|sage|sky|ink|plum|gold|claude-code|claude-desktop|opencode|codex|kiro|chatgpt|goose)|app-mark svg|#shortcuts\[hidden\] \+ #agent-list' ui/src/workbench/launcher.css ui/src/ui/tokens.css
absent 'wordmark"><(Shield|svg)|<Shield size=\{24\}' ui/index.html ui/src/next/FirstRun.tsx ui/src/design-mock/launcher.tsx
absent 'host\(install: bool\)|local_code::host\(path\.ends_with|host/status" \| "/api/local-models/host/install|主机模型操作不接受参数' crates/creance/src/serve.rs crates/creance/src/serve/local_code.rs
absent 'install_weight\(part, final\)|len\(sys\.argv\) == 3 and sys\.argv\[1\] == "install"|"-q", "--noproxy", "\*", "-fsL"' crates/creance/src/gpu-host.py
absent 'curl -q --noproxy|--proxy-user|--location-trusted|--insecure' crates/creance/src/local-model-runtime.sh crates/creance/src/gpu-host.py
absent "'/api/local-models/host/' \+ action, \{\}" ui/src/workbench/local-models.ts
absent 'hostNote[.]textContent = .*65535|id="host-port"[^>]*maxlength' ui/index.html ui/src/legacy/workbench-app.js
# Full-bleed app artwork and read-only private model verification.
absent 'app/icons/icon[.]png|wordmark::before.*border-radius' ui/src/ui/components/base.css ui/vite.config.ts
absent 'default_window_icon\(\)[.]unwrap\(\)[.]clone\(' app/src/main.rs
absent 'share/pixmaps|512 1024|sips -z (256|512)' scripts/package-installers.sh scripts/build-local-app.sh
absent 'valid_weight\(|return hashlib[.]file_digest\(stream, "sha256"\)[.]hexdigest\(\) == WEIGHT' crates/creance/src/gpu-host.py
absent "host-weight.*未校验|host-weight.*data[.]weight [\?] '已找到' :" ui/src/legacy/workbench-app.js
# AI-assisted installation and live guest desktop recovery.
absent '没有安装包时，使用我可访问的仓库|按 docs/QUICKSTART[.]md 核对依赖后，在源码根目录运行' README.md
absent 'const setupPrompt|请帮我完成本机 Creance 的首次配置' ui/src/next/FirstRun.tsx
absent 'DESKTOP_OPEN|Last confirmed request only' crates/creance/src
absent "const label = installed === false [?] [(]a[.]installable [?] '安装' : '检查'[)]" ui/src/legacy/workbench-app.js
absent 'docs/LINUX-FIRST[.]md#本地模型与-gpu-编程[)]' CHANGELOG.md
absent 'if outcome[.]refreshed > 0 [{] 0 [}] else [{] 2 [}]' crates/creance/src/cmds/proxy.rs
absent 'guestprofile::Profile::load_or_create\(' crates/creance-vm/src/vm.rs crates/creance-vm/src/qemu/mod.rs
absent 'Profile::load_or_create\(&profile\)[.]ok\(\)|&guest[.]map\(.+username\)[.]unwrap_or_default\(' crates/creance/src/cmds/vm.rs
absent 'guestprofile::Profile::load_or_create\(profile\)' crates/creance/src/escape.rs
absent 'run_bridge\(raw, &key, &ctx[.]profile\)|set_desktop\(ctx, (None|Some)|/api/agents/launch-desktop.*api::AgentIdRequest' crates/creance/src/serve.rs
absent "src = 'desktop[.]html'|desktop/close', [{][}]|launch-desktop', [{]id: a[.]id[}]|desktop/open'.*'desktop'[}]" ui/src/legacy/workbench-app.js
absent 'desktop-ws[?]token=.*token\(\)\)[}]`' ui/src/desktop.ts

# One source for first boot and offline servicing. No rerunning setup on a
# populated disk, no desktop or identity writes, no execution of guest files.
absent '旧版安装服务仅支持安装。请保留现有应用，升级显示组件不会更新安装服务' ui/src/workbench/launcher.ts
absent 'subprocess|os[.](system|popen|exec)|/var/lib/creance-desktops|guest-profile[.]json|[.]creance-version|/home/' crates/creance-vm/src/desktop/maintenance.py
absent 'let desktop_setup = include_str!' crates/creance-vm/src/provision.rs
absent 'def build\(deb, fingerprint, destination\)|len\(sys.argv\) != 4|packages\(root, deb\)' scripts/build-apt-repository.py
absent 'b"\[a-z_\]\[a-z0-9_-\]\{0,31\}"|rename\(live, slot\)' crates/creance-vm/src/desktop/maintenance.py crates/creance-vm/src/desktop/service_read.py
absent '/bin/bash' crates/creance-vm/src/desktop/maintenance.py crates/creance-vm/src/desktop/service_read.py
absent 'sudo|pkexec|apt-get (update|install)|--allow-downgrades|--reinstall' scripts/plan-apt-upgrade.sh
absent 'plan = self[.]command\("apt-get"' scripts/test-apt-repository.py
# Host update preview has no install route. Guest verification sends no install command.
absent 'DesktopCloseRequest|/api/updates/install' crates/creance/src/api.rs ui/src/api/types.gen.ts ui/src/legacy/workbench-app.js
absent 'shutil|renameat2|os[.](system|popen|exec)|shell=True|/var/lib/creance-desktops|/home/|[.]creance-version|sudo|pkexec|apt-get' crates/creance-vm/src/desktop/service_read.py
absent 'if len\(sys.argv\) != 5:|def build\(deb, expected_sha256, fingerprint, destination\):' scripts/build-apt-repository.py
absent 'copytree|--export-secret|git push|curl |wget |os[.](system|popen)' scripts/prepare-apt-pages.py
absent 'exec apt-get|sudo|pkexec|apt-key|--allow-unauthenticated' scripts/plan-apt-upgrade.sh crates/creance/src/serve/updates.rs
absent 'DesktopCloseRequest|\("POST", "/api/updates/install"\)' crates/creance/src/serve.rs
# Installer verification must refresh inventory even for same-name guest restarts.
absent "result[.]textContent = state === 'current'" ui/src/legacy/workbench-app.js
absent 'exe[.]as_deref[(][)][.]and_then[(][|]p[|] p[.]to_str[(][)][)],' crates/creance/src/serve/updates.rs
# A local renewal may change InRelease only, never fetch signing code or pass secrets as arguments.
absent 'shell=True|git push|--export-secret|--passphrase"|--allow-unauthenticated|--insecure|--no-check-certificate|sudo |apt-get ' scripts/renew-apt.py scripts/build-apt-repository.py
absent 'Pin-Priority: (500|99[0-9]|1[0-9]{3})|Trusted: yes|trusted=yes' scripts/prepare-apt-pages.py
absent '^ {8,}return pending$|^ {8,}record\(pin, pending\)$' scripts/renew-apt.py
echo 'Retirement checks passed.'
