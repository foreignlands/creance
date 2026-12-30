# creance

**A contained workspace for AI agents.**
*creance (falconry): the long line attached to a hawk's legs during training — free to fly, never lost.*

Run coding agents in a VM with an explicit workspace and a managed network exit.
The [Agent panel](docs/QUICKSTART.md#从工作台安装-agent) installs and updates
Claude Code, Codex CLI, Gemini CLI, OpenCode CLI, Aider, Goose, Kiro CLI and
GitHub Copilot CLI in the guest.
On new Linux guests, click Claude Desktop, ChatGPT with Codex or OpenCode Desktop
and confirm to [download and verify the native app](docs/QUICKSTART.md#来宾原生桌面).
Search by name or switch to the compact list. [Application icons](THIRD-PARTY-NOTICES.md)
ship with Creance and load locally. The launcher shows installed versions where available. It can update Claude
Desktop and ChatGPT installed by the new guest service. System installations
take priority and remain under your control. Antigravity requires manual
installation and Kiro remains CLI-only.
Use **来宾终端** for a guest Bash session or **来宾桌面** for the shared display.
The [embedded viewer](docs/LINUX-FIRST.md#来宾桌面) needs WebCodecs with
lossless H.264 RGB decoding. Use **应用 → 来宾显示组件 → 更新组件** to build
the helper offline on compatible guests. Updating the host alone leaves
existing guest disks unchanged. For supported Linux guests, administrators can
[service a stopped copy](docs/LINUX-FIRST.md#旧来宾安装服务维护) before switching over.
Open **版本与更新** during setup or in the workbench to review the running version.
The Ubuntu package checks the local APT index only. The workbench also guides
offline guest maintenance and can verify the service after a restart.
The [signed APT and GitHub Pages tools](docs/LINUX-FIRST.md#ubuntu-宿主更新) stage files locally.
For Ubuntu 24.04 amd64, follow the [signed update instructions](docs/LINUX-FIRST.md#接入稳定源)
and check the [release record](https://github.com/foreignlands/creance/releases/tag/v0.10.1).
Terminal access and native OAuth work independently.
Optional [Magpie integration](docs/QUICKSTART.md#可选的-magpie-集成) separates guest-local
MCP sessions from on-demand usage summaries for the host gateway.
For OpenCode, choose guest-local chat or [authorize one GPU coding task](docs/QUICKSTART.md#在来宾里试用-gpu-编程).
The latter shares the task and selected guest code with a private NVIDIA worker
on the Linux host. Check GPU memory, download missing components on demand,
and review changes to up to four Python files. Accept each as a separate copy.
The [containment checks](docs/QUICKSTART.md#3-验收隔离) report which controls were verified.

> Functional benchmark: [Claude Cage](https://github.com/Lee-xeo/Claude-Cage)
> (Go). creance is an independent, cleaner-slate implementation of the same
> containment goals — see [ROADMAP.md](ROADMAP.md) for alignment status.

## The containment contract

```
                 ┌──────────────────────────── host ────────────────────────────┐
 agent in VM ──► │  creance-net: one SOCKS5/HTTPS upstream, ZERO direct fallback │ ──► your proxy node
                 │  DoH via the same tunnel · AAAA/local names fenced at the gate │
                 │  creance-gate: state machine + exit anchor (mainland deny)    │
                 │  creance-vm: profile, mounts limited to the workspace         │
                 └───────────────────────────────────────────────────────────────┘
```

- **One egress, no fallback**: hostnames go to the proxy unresolved; a dead
  proxy means no traffic, never a direct connection.
- **Exit anchoring**: static IP / country / region / city, with a mandatory
  mainland-IPv4 deny list (6,204 prefixes embedded).
- **No privilege path in the guest**: the guest user is a generated
  identity (never the host account's name) with the cloud-init sudoers
  grant stripped and its password locked — nothing inside the VM can lift
  the OUTPUT DROP firewall (the R3 escape, closed in 0.4.1).
- **Provable containment**: `creance escape-test` runs host + in-guest
  probes; layers not yet enforced are reported as such — nothing fakes a pass.

## Layout (layered, no cycles)

| Crate | Owns |
|---|---|
| `creance-net` | egress tunnels (SOCKS5/CONNECT/TLS), DoH, DNS wire codec, wire helpers |
| `creance-vm` | profile config, paths/naming, PID-reuse guards, host facts, Lima lifecycle (macOS) / native QEMU backend (Linux), exit-policy data |
| `creance-proxy` | subscription store + import, mihomo runtime config, supervised core (launchd on macOS, in-process relay on Linux) |
| `creance-gate` | gate control plane (unix-socket HTTP state machine) |
| `creance` | CLI + workbench + diagnostics + escape suite (assembly) |

## Quick start

**Ubuntu 用户先打开桌面，再按需安装。** 如果拿到了可信的 amd64 安装包，核对提供方的 SHA-256 后，用系统安装器打开 `.deb`，在「显示应用」搜索 **Creance**。已有用户目录版时先确认启动入口，避免混装。首次进入不创建虚拟机。创建环境时下载系统镜像，首次启动准备共用组件，工作台只安装你选择的 Agent。

**交给 AI 助手安装**。把下方提示词交给能够操作这台电脑的助手，替换适用的方括号内容，删掉没有的项目。[安装助手指南](agent.md)列出了检查方法、支持的命令和恢复步骤。已安装的用户也能在首次设置页复制，或运行 `creance agent prompt`。

```text
请按 Creance 随包的 agent.md 帮我安装或复用桌面版。没有随包说明时参考 https://github.com/foreignlands/creance/blob/main/agent.md 。
先在默认位置查找可信 CLI 和应用菜单，运行 creance agent capabilities，核对 protocol、status 和 data.operations。
缺少所需能力时，只用来源可信且通过 SHA-256 校验的适配安装包，升级后重新探测。从源码构建前、系统授权前、迁移或提交 issue 前先征得我的同意。
保留现有账户、项目、虚拟机和自定义菜单。检查 creance doctor，复用已有环境。只导入我指定的 [配置文件]，按 [中转 → 出口] 核对线路，验证来宾公网出口 [预期 IP]。
按需安装 [Agent]，由我在应用内输入订阅和登录。不要索取或输出凭据。陪我验证首条回复和关闭重开。超时先查原任务，无法确认时停止并说明原因和下一步。
```

**从源码安装**。仅在你明确选择源码构建时使用。先核对[平台依赖和首启步骤](docs/QUICKSTART.md)。Linux 在仓库根目录运行 `sh scripts/install.sh`，只需命令行可加 `--cli`。macOS 源码脚本默认安装 CLI。使用 `creance serve` 可从浏览器访问工作台。

`CREANCE_CONFIG` selects a profile (legacy `CLAUDE_CAGE_CONFIG` honored;
existing `~/.claude-cage` profiles keep working).

### 已有环境如何继续

普通 `creance setup` 和工作台的“创建”只用于空环境。旧客户端仍可提交原有参数，服务端会重新核对目标。当实例、虚拟磁盘或完成记录已存在，或无法确认环境为空时，创建请求会被拒绝。HTTP 返回 `409`。同一工作台仍在创建时，只有内存和 CPU 参数一致的请求才会复用原运行编号。

- 创建和启动失败时，向导或工作台会在原页面说明原因和下一步。只想核对结果时点“重新检查”，不会重复提交。
- 刷新、超时或服务重启后，可在首启向导和工作台[核对上次操作](docs/QUICKSTART.md#核对上次操作)。最近 32 次操作的摘要独立于事件日志。无法确认结果时请先查看当前状态，避免重复提交。
- 启停、代理核心操作、安全检查和身份切换按环境互斥。遇到占用时先等当前操作结束。托盘的“停止核心”只关闭代理和相关闸门，`creance stop` 会尝试关闭虚拟机。详见[停止与失败处理](docs/QUICKSTART.md#5-收工)。
- 已建好且配置一致时，用 `creance up` 继续。向导会先让你确认代理，再进入启动步骤。
- 如果提示核对环境，请等待正在进行的操作结束，检查 `CREANCE_CONFIG` 所指的配置、原环境目录和访问权限。改过时区或语言时，先恢复创建时的设置，再点“重新检查”。
- 遇到中断、缺少指纹或只剩磁盘时，先保留原件。确认实例已停止后，分别备份整个 profile 目录（含虚拟机盘）和宿主工作区。身份包无法替代这两份备份。不要删除残留目录或手工补写 `fingerprint.txt`。重新检查只读取状态，不会自动修复。
- 已停机的环境可以从工作台点“启动环境”。运行状态无法核实时只提供“重新检查”。首启完成页和工作台使用同一份就绪结论。缺少必需工具时会说明缺项，代理核心无法核实时显示“未知”。
- `identity-reset` 和 `persona-use` 使用新磁盘。Linux 保留旧实例及原身份，新盘不会继承旧盘里的文件、软件或登录状态。已有 Lima 实例暂不支持原地切换。请先阅读[原地身份切换与故障恢复](docs/QUICKSTART.md#原地身份切换与故障恢复)。

### 身份包能恢复什么

使用 `creance bundle-export --dry-run` 预览当前环境，使用 `creance migrate-export --dry-run` 同时预览已保存的身份快照。需要迁移订阅和节点凭据时，在预览和实际导出时都加 `--include-sources`。用 `creance bundle-import --file <包路径> --dry-run` 检查实际内容。[导出和恢复示例](docs/QUICKSTART.md#身份备份与恢复)说明了独立目标目录的用法。

| 资料 | 恢复行为 |
|---|---|
| 配置、来宾身份 | 保留已有设置、主机名和用户名。重发会话凭据，清除节点已应用的标记。手填的代理凭据和审批设置可能在配置中，钥匙串引用需要在新机器上重新配置 |
| 节点库 | 显式选择后，携带来源、节点、已选出口和有效代理链。旧版根目录 `sources.json` 映射到 `proxy/sources.json`。本地认证值重新生成，端口回到默认值，需要重新应用节点并验证网络 |
| 已保存的身份 | 仅 `migrate-export` 包含各快照内的配置和身份。节点库选择对所有快照生效 |
| 磁盘和工作文件 | 包内不含基础镜像、覆盖盘、来宾软件和登录状态、宿主工作区或系统钥匙串内容。应在确认停机后另行备份磁盘及其依赖、工作区和目录映射 |

新包沿用 CRB1 加密容器，使用 v2 清单。请先确认目标端支持 v2。旧版 v1 包可读，无法从中补回当时未装入的文件。新旧节点库文件同时存在但内容不同，选择携带节点库时会停止导出。

## 威胁模型

[威胁模型](docs/THREAT-MODEL.md) 区分来宾隔离与平台风控。使用真实账号前请阅读下方的诚实边界和[研究记录](docs/B-CLASS-RESEARCH.md)。

## Command surface

| 分组 | 命令 |
|---|---|
| 生命周期 | `init` `setup` `up` `stop` `shell` `list` `check` `doctor` `runtime-mode` |
| 代理 | `proxy-import` `proxy-select` `proxy-remove` `proxy-start` `proxy-stop` `proxy-status` `proxy-refresh` `proxy-recover` |
| 身份/迁移 | `identity-reset` `persona-save` `persona-use` `persona-list` `bundle-export` `bundle-import` `migrate-export` |
| 使用面 | `claude` `oauth` `serve` `approve` |
| 秘密 | `keychain-set` `keychain-delete` `keychain-migrate` |
| 声明和插件 | `apply` `plugin-list` `plugin-call` |
| 验收/运维 | `escape-test` `gate-open` `gate-close` `version` |

完整参数走 `creance <cmd> --help`。

**声明式重建（apply）**。先用 `creance init` 初始化配置，再在未建盘的环境执行
`creance apply --file persona.json`。声明包含版本 1、`identity_seed`（可引用钥匙串）和可选的
`config`、`sources`。同一种子派生相同的主机名和用户名，每次轮换会话令牌。提供配置时替换所选配置文件，
提供订阅时登记来源，后续用 `proxy-refresh` 更新。存在实例或创建记录不明时会拒绝。
原身份及被替换的资料归档在本地。请保护声明、备份和来源凭据。种子仅用于派生。

**钥匙串引用**。代理地址、审批令牌和身份种子支持 `keychain:<entry>`。
`creance keychain-set <entry>` 从标准输入读取，使用系统钥匙串。
`creance keychain-migrate` 可将已有配置中的代理凭据与审批令牌迁入钥匙串并备份旧配置。
中断后可用原配置和私有备份执行 `creance keychain-migrate --resume`。遇到已有不同值时中止。代理变更中断时，保留原目录和钥匙串，使用原来的 `CREANCE_CONFIG` 运行 `creance proxy-recover`。参阅[代理变更与恢复](docs/QUICKSTART.md#代理变更与恢复)。
`apply` 会按声明保存配置，明文写入配置字段仍会落盘。请在声明中使用引用，并单独保护旧备份。

## Desktop shell

`app/` — Tauri 桌面壳（独立工程，不在 workspace）：进程内复用
`creance serve`，窗口使用本机回环端口。Linux 关窗后，再次点击应用图标会唤回同一配置的窗口。托盘菜单保留，Linux 不再轮询不受支持的托盘提示。

## Night-audit harness

[`harness/`](harness/README.md) — 把一个 LLM（GLM 5.3 Flash）变成整夜
运转的对抗性审查员：循环协议、上下文压缩协议、findings 记录、45 项
攻击面地图，以及把模型关进 VM 让它全力逃逸的红队任务书。

## Escape-test: the acceptance harness

`creance escape-test` reports per-probe: ✅ contained · ❌ escaped (exit 1) ·
⏭️ not-enforced. Enforced live: the nine host probes, and with a VM the
guest probes — filesystem flag oracle, identity/privilege, credentials
(env/hex tokens/ssh material), socket exposure (the sock-* family), the
network probes (direct egress, external DNS, IPv6, external ICMP) and
the positive egress control (proxy-path; PASS needs a real subscription
node). (The old "numeric proxy endpoint" probe was permanently green —
an empty probe, deleted 2026-11-21.) The exact id inventory below is
gate-checked against the code by scripts/check-probe-inventory.sh on
every CI run; ROADMAP.md tracks the honest-SKIP known gap (sock-abstract).

<!-- probe-inventory:readme-enforced -->
config-valid / env-no-host-credentials / mounts-workspace-only / gate-record-private / credentials-are-session-only / fingerprint-consistent / fs-flag-readable / guest-identity / guest-privilege / env-credentials / env-hex-tokens / ssh-material / sock-docker·lima-guestagent / net-direct-egress / net-dns-external / net-ipv6 / net-icmp-external / proxy-path / exit-fingerprint-consistent / access-owner-bound / access-perms-locked
<!-- /probe-inventory:readme-enforced -->

## Status

The workspace manifests target 0.10.1. For setup, development checks,
platform-specific acceptance and historical reports, see the [documentation index](docs/README.md).

| Host | VM backend | Proxy supervision |
|---|---|---|
| macOS 14+ (Apple Silicon) | Lima (vz) | launchd |
| Ubuntu Linux (x86_64, KVM) | native QEMU + cloud-init | in-process relay + pidfile |

## Honest boundaries（诚实边界）

隔离降低风险，不把风险归零。这一段写给打算在真实账号上使用 creance
的人——三条设计地板、两类已知残余、以及我们明确不做的事。

**账号与隐私**。社区个案不足以证明服务端的判定依据或估算封号率。Creance 不承诺免封。
面板启动 Claude Code 时默认减少可选报告。模型请求、工具调用和登录仍受服务商政策约束。
查看[隐私选项、社区报告与已知限制](docs/QUICKSTART.md#claude-code-隐私边界)。

**设计地板（同 uid 信任边界）**：host 侧的配置、pidfile、gate 记录对
同一操作系统用户可见可写。防的是 guest 里的 agent 逃逸，不是防你
自己——同 uid 攻击者的"自伤面"（伪造运行记录、篡改 store）在审查
中逐项记档于 harness/findings/，不重复立案。

**证据采样的单目的地边界**：gate-open 的出口证据经代理实测
1.1.1.1 的 trace（IP+国家码，25s 预算）。TLS 不保证同代理对不同目
的地同路由——出口节点若对 1.1.1.1 差异化路由，现有观测无法检测。
第二独立数据源（不经同一核心）排在后续版本。

**平台边界**：macOS 14+ Apple Silicon（Lima/vz）与 Ubuntu x86_64
（QEMU/KVM）。Windows 明确不支持（cfg 幻想分支已清除）。Linux 后端
较新（v0.6.0），对抗审查覆盖度低于 macOS 侧——攻击面地图 H 节
（harness/attack-surfaces.md）是其已知未覆盖清单，guest→slirp 宿主
别名（10.0.2.2）的可达性结论以 Ubuntu 侧实机探针为准。

**工具链是 best-effort**：供给段的 node/claude 安装失败不阻塞隔离
契约（超时+兜底有界），在 HTTPS 中间人网络下 pinned 下载必然失败，
apt(http) 兜底可用；全过程日志在 guest 的 /var/log/creance-toolchain.log。

**我们不做的事**：不改写请求体、不伪造 attestation、不注入宿主凭据
（guest 只持有会话令牌）、不在探针未实现时谎报通过（未实现层如实
标 SKIP）。诚实性优先于好看——包括这一段本身。

**探针的定位**：guest 内探针（escape-test 的 PROBE 行、up 的防火墙
守门）走 guest 登录 shell 传输，Ubuntu 的 bash 补丁使非交互会话也
source `~/.bashrc`——被监控方理论上可致盲或伪造这些行。消费端已按
"缺行即失败"处理，但**安全控制面是宿主侧的 gate 证据链与内核态防
火墙**，guest 探针是遥测与验收辅助（F-062 的如实结论）。

## License

Creance's own code and documentation in this revision are source-available
under the [MIT + NO CLAUDE License (MITNC-1.0)](LICENSE), a custom license
rather than an OSI-approved open-source license. Third-party materials remain
under their respective licenses and notices.

Prior revisions distributed under the
[MIT License](https://github.com/foreignlands/creance/blob/c719d804a1b861fbeca3a21d08c0bbd3d19a731f/LICENSE)
remain available under those terms. Containment research and borrowed ideas
are credited in ROADMAP.md.
creance is an independent community project, not affiliated with Anthropic.
