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
for old in harness/tools/r5-race-probe/main.rs harness/tools/r5-race-probe/README.md ui/src/xterm-globals.ts docs/NIGHT-AUDIT-BRIEF-2026-12-13.md \
    docs/NIGHT-AUDIT-BRIEF-2026-12-13-R[56].md docs/NIGHT-AUDIT-BRIEF-2026-12-14-R[78].md \
    docs/NIGHT-AUDIT-BRIEF-2026-12-15-R9.md docs/NIGHT-AUDIT-BRIEF-2026-12-15-R1[0-3].md \
    docs/ui-audit-2026-11-29/04-node-list.png docs/ui-audit-2026-11-29/05-terminal-open.png \
    docs/ui-audit-2026-11-29/p1-pipeline-main.png; do
    if [ -e "$old" ] || [ -L "$old" ]; then
        echo "retired file found: $old" >&2
        exit 1
    fi
done
echo 'Retirement checks passed.'
