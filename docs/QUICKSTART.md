# creance 快速上手（内部测试版）

从零到"一个被隔离的 agent 工作区"。推荐走 `creance serve` 的首启向导；下文同时保留 CLI 路径，便于排障与自动化。应用安装在用户目录，系统依赖可能需要管理员权限。

## 0. 安装

```sh
git clone https://github.com/foreignlands/creance.git && cd creance
sh scripts/fetch-proxy-core.sh   # 下载随附代理核心（首次）
sh scripts/install.sh            # 构建并安装 ~/.local/bin/creance
export PATH="$HOME/.local/bin:$PATH"
creance doctor                   # 自检：工具链/核心/磁盘/内存
```

平台要求：

- **macOS 14+ Apple Silicon**：VM 走 Lima(vz)，需 `limactl`
  （`brew install lima`，仅 VM 功能需要）。工具链可以完全用仓库内
  `.toolchain/`，不污染全局——首次自建（一次性）：

  ```sh
  mkdir -p .toolchain && cd .toolchain
  curl -fsSL https://static.rust-lang.org/rustup/dist/$( \
    uname -m)-apple-darwin/rustup-init -o rustup-init && chmod +x rustup-init
  CARGO_HOME=$PWD/cargo RUSTUP_HOME=$PWD/rustup ./rustup-init \
    -y --no-modify-path --profile minimal
  cd .. && export CARGO_HOME=$PWD/.toolchain/cargo RUSTUP_HOME=$PWD/.toolchain/rustup
  export PATH="$CARGO_HOME/bin:$PATH"     # 之后 cargo/ci.sh 全走仓库内工具链
  ```
- **Ubuntu Linux (x86_64)**：VM 走原生 QEMU + cloud-init（无 Lima、无
  root）。需 `sudo apt install qemu-system-x86 qemu-utils openssh-client
  curl`，以及可写的 `/dev/kvm`（BIOS 开虚拟化 + `sudo usermod -aG kvm
  $USER` 后重新登录）。`creance doctor` 会逐项检查。首次 `creance
  setup` 下载并校验 Ubuntu 24.04 云镜像（~600 MB，每 profile 一次）。

## 1. 配置代理

首次导入时托管代理还不存在；`--host-download` 表示只用主机网络下载订阅文本，不把环境流量直连。导入后的 agent 流量仍走托管出口。

```sh
export CREANCE_CONFIG=~/.creance/config.json   # 默认即此，可省
creance init
creance proxy-import --name 我的订阅 --url https://example.com/sub.yaml --host-download
creance proxy-select "香港-01"     # 按名字或 ID
creance proxy-start                # 启动托管核心（macOS: launchd；Linux: 进程内守护，幂等）
creance check                      # 验证传输：失败也不回退直连
```

旧 Claude Cage 用户：`CLAUDE_CAGE_CONFIG` 与 `~/.claude-cage` 原样兼容。

### 代理变更与恢复

- 复用闸门守护进程时，会核对配置所在目录、文件名、运行记录和实际监听端点。不同环境请用独立目录。同一目录下两个同内容配置仍共用来源文件，不能借用对方的闸门。旧版活动记录缺少配置归属时，先保存工作，用原配置正常停止，再启动。不要手工删运行记录。若闸门状态显示未知，程序无法确认通路是否断开，请核对所选配置与运行记录后重新检查。
- 选点和实际重启代理会轮换版本，旧授权随之失效。运行指纹包含 `proxy_revision`，创建磁盘时的指纹保持不变。选点后执行 `creance proxy-start`，核对 `creance proxy-status`，环境启动后重新执行 `creance gate-open` 检测出口。运行记录同步失败时保持关闸，先核对配置、端口和目录写入权限。无需重建虚拟机磁盘。
- 若代理变更期间中断，保留整个环境特别是 `proxy/pending-revision/`。它含变更前的配置与来源原件，可能含明文凭据。停止其他写入，确认 `CREANCE_CONFIG` 指向当时的同一个配置文件，再执行 `creance proxy-recover`。它只核对本地记录和必要的钥匙串引用，能够确认完整的新状态就保留，能证明可以回退就恢复原文件。它不会写钥匙串、重新选点、重启服务或重新开闸。没有未决记录时不会创建环境。
- 若文件另有变动、钥匙串不可读或无法确认旧值，恢复会中止。请先保留私有副本，核对原配置路径、来源文件、钥匙串和备份。不要删除记录、把凭据发到日志或反复尝试原操作。确认恢复结果后再决定是否启动代理。
- `keychain-migrate` 使用单独的 `.pre-keychain-bak` 私有备份。已有同值条目会复用，异值条目不会覆盖。迁移中断时先停止其他写入，保留原配置和私有备份。用原来的 `CREANCE_CONFIG` 执行 `creance keychain-migrate --resume`。仅在当前配置与备份逐字节相同时补齐缺项。若已发布迁移结果，只核对，缺项也不会重建。两者均不匹配、发现链接、备份不私有或内容改变时停止。代理恢复命令不会处理这类迁移。不同目录的配置如果共用同一钥匙串名称，请避免并发改写。

## 2. 起环境（Ubuntu 24.04 VM）

```sh
creance setup        # 创建实例（macOS: Lima 配置；Linux: 镜像校验 + cloud-init 种子 + qcow2 覆盖盘）
creance up           # 启动；guest 时区/语言自动对齐 profile
creance shell bash   # 进去干活（装 claude code、跑任务）
```

### 出口锚定（gate-open 前必读）

0.5 起，`creance gate-open` 需要**实测出口证据**：出口 IP 经代理实测、
比对锚定规则 + 强制中国大陆网段拒绝。默认配置（`dynamic`/`country` 且
未绑定国家）会被如实拒绝。根据需要选择下列三种方式之一，编辑 config.json 的 `exit_policy`：

```jsonc
// 方案 A：不锚国家，但出口落在中国大陆仍会被拒绝（最宽松）
{ "mode": "dynamic", "scope": "any" }

// 方案 B：锚定国家（出口实测国家必须一致）
{ "mode": "dynamic", "scope": "country", "country_code": "US" }

// 方案 C：锚定固定出口 IP
{ "mode": "static", "ip": "203.0.113.7" }
```

`region`/`city` 锚定暂无诚实的实测数据源（观测源只有 IP+国家码），
会以 Unknown 如实拒绝——待 GeoIP 数据源接入后放开。

## 3. 验收隔离

```sh
creance gate-open     # 出口证据通过后开闸（60s 租期，每 15s 采样续期；单次授权 30 分钟硬上限）
creance escape-test
```

输出 ✅（已强制层全过）/ ❌（逃逸，exit 1）/ ⏭️（未实现层如实标注）。
宿主 6 项探针与 guest 的文件系统旗标、身份/权限、凭据（环境变量/hex 令牌/
ssh 材料）、socket 暴露（sock-* 家族，参数化发射，门禁看守其发射点）与
网络（直连、外部 DNS、IPv6、外部 ICMP）探针均已强制；出口正向
控制（proxy-path）需真实订阅节点；sock-abstract（unix abstract socket）为
已知缺口、探针在场如实 ⏭️（ROADMAP 待做清单跟踪；清单与代码由
scripts/check-probe-inventory.sh 双向差集门禁看守）。
（原"数值端点"探针是永久绿 的空探针，2026-11-21 删除。）

## 4. 工作台（可选）

```sh
creance serve --port 5173    # 浏览器打开 http://127.0.0.1:5173
```

首启向导会串联前置检查、代理接入、环境创建、启动与出口验证；完成后的
工作台提供状态面板、agent 入口、终端/桌面通道、订阅导入、节点切换与
出口检查。服务仅监听回环。

CLI、工作台和桌面使用启动时指定的配置。初始化请使用独立的配置目录，例如 `CREANCE_CONFIG=/绝对路径/测试环境/custom.json`。仅指定文件名时，`init` 会拒绝把当前目录变成私有环境。更换配置后请用对应目录重新打开入口。

### 从工作台安装 Agent

左侧面板先列出[来宾原生桌面](#来宾原生桌面)，再列出命令行工具。下表中的七个 CLI 支持按需下载和更新。Kiro 仅提供 CLI。

启动环境并完成出口检查，等网络通路就绪。点左侧 CLI 名称，未安装时会在虚拟机内下载安装，显示“已装”后再点即可启动。已经能找到命令时直接启动。登录和授权仍由用户在来宾内完成。不要将宿主密钥目录放进共享工作区。

| Agent | 安装来源与限制 |
|---|---|
| [Claude Code](https://code.claude.com/docs/en/setup) | 官方安装器，面板启动会使用下方隐私默认值。 |
| [Codex CLI](https://github.com/openai/codex#installation) | OpenAI 独立安装器，无需预装 npm。 |
| [Gemini CLI](https://www.npmjs.com/package/@google/gemini-cli/v/0.74.1) | Node.js 20+。直接下载 Google 的 0.74.1 包，校验固定 SHA-256 后在用户目录发布入口。未附带可选的原生终端和系统钥匙串扩展。 |
| [OpenCode](https://opencode.ai/docs/) | 官方脚本，优先查找 `~/.opencode/bin`。 |
| [Aider](https://aider.chat/docs/install.html) | 官方脚本按需下载 uv、Python 3.12 和依赖，需要额外带宽与磁盘。 |
| [Goose](https://github.com/aaif-goose/goose/releases) | 官方 CLI 下载器。Linux 需要 bzip2，首次启动时配置。 |
| [Kiro CLI](https://kiro.dev/docs/cli/installation/) | 官方 Linux 安装器，仍受平台兼容性约束。 |

工作台只提供注册表内的固定安装入口。网络状态未确认时拒绝发起安装。后台脚本执行前复查已有命令，结束后复查启动路径和原授权。来宾用 `flock` 串行安装。安装卡住或页面刷新后先重新检查，切勿为重试删除已有命令。等待上限为 15 分钟，超时并不代表来宾进程已退出。“已装”只表示在预期路径上找到可执行命令，登录、模型和插件要分别核验。

首段下载只允许 HTTPS 和 HTTPS 重定向。上述 CLI 中，除 Gemini 外，安装器取自各厂商的动态脚本，脚本头检查只能拦截明显不合格式的响应，不能证明脚本的发布者或约束它继续下载的内容。选择安装意味着信任对应厂商及其依赖。安装器可能修改来宾用户的 shell 配置，例如 Codex 可能添加 PATH。首次建机时的系统组件下载走另一条路径，详见[首启限制](OPEN-ITEMS-2026-12-13.md)。

点击 CLI 旁的**更新**按钮，先复核当前安装及出口，再在原来宾内执行厂商更新命令。工作台显示操作前后的版本。版本未变时仍需核对厂商发布信息。安装与更新共享串行锁。只有用户目录中的 CLI 能通过面板更新。未安装时点击更新不会触发安装。更新前请退出该 Agent 会话（工作台会挡住正在连接的对应终端），更新失败请重新检查状态，不删除已有命令。Goose 的 bzip2 由新环境首启准备；旧磁盘若缺少该依赖，不会自动获取管理员权限。

Gemini 首装仍使用固定 SHA-256。显式更新读取官方 npm HTTPS registry 的 latest 元数据，仅接受固定包名、正式数字版本、精确官方 tarball 地址和 SHA-512 integrity；先验证整个包和新版本运行，再原子切换 Creance 管理的入口，保留旧包，不覆盖个人安装、不降级、不运行 npm 生命周期脚本。这一更新的信任根是 npm registry 的 HTTPS 元数据，而非新版本的独立代码内固定摘要。

### 来宾原生桌面

**首次点击安装，再次点击启动。** 新建的 Ubuntu 24.04 来宾在首启时准备安装服务。确认环境和出口可用后，在工作台点击应用名称。工作台先检查现有安装。已安装的应用直接打开，未安装的前三款会在来宾中下载并验证。安装完成后再次点击名称，在共享桌面里确认窗口并登录。启动回执只代表发出了请求，若回执缺失请先查看现有窗口。

| 面板入口 | 下载来源及限制 |
|---|---|
| [Claude Desktop](https://code.claude.com/docs/en/desktop-linux) | Anthropic 的 Linux 测试版。安装器从签名稳定源选择支持的最新版本，最低 19.56994.1。Cowork 有额外的虚拟化要求。下方 CLI 隐私设置不覆盖桌面应用。 |
| [ChatGPT (Codex)](https://learn.chatgpt.com/docs/linux/linux-app) | OpenAI 的 Linux 预览版。使用签名稳定源，最低 26.1218.42203。打开 ChatGPT 后在应用内选择 Codex。 |
| [OpenCode Desktop](https://github.com/anomalyco/opencode/releases/tag/v2.6.7) | 固定为 v2.6.7，验证 GitHub 不可变版本的签名证明与对应架构的 deb 摘要。新来宾首启提供 X11 键盘库 `libxkbcommon-x11-0`，安装前检查该库。桌面程序与 `~/.opencode/bin` 里的 CLI 独立。 |
| [Antigravity](https://antigravity.google/docs/getting-started/) | 需要在来宾中准备可执行的 `antigravity` 入口。官方压缩包里的程序名为 `Antigravity`，区分大小写。可以在来宾 `~/.local/bin` 中为它建立小写同名链接，保留已有文件。 |

**慢网或断线后如何继续。** 安装器给每轮下载约 12 分钟，分段传输短时停顿会自动重试。工作台断开时，来宾里的安装可能仍在进行。等这轮结束、确认出口可用后，再点同一个应用。面板先检查安装状态，未安装时才发起下一轮。刷新页面不会重新提交安装，关闸后也不会改走直连。

新来宾的安装服务按 2 MiB 分段，最多同时下载 8 段。只有服务器明确确认范围和总长度的响应才能保存进度。每次续传都重新验证签名记录，再按应用、架构、来源、版本、长度和摘要匹配已保存的字节。软件包变更时重新下载，整包校验失败时清除损坏分段。解包或最终改名失败时保留下载，重试仍会校验整包。

**空间与旧环境。** 服务在来宾的 `/var/lib/creance-desktops` 下保留私有的 `.resume-*` 目录，每个应用最多保留一个包的分段（上限 1 GiB）。安装时还需要整包副本和解包空间。正常发布后删除分段。下次取得安装锁后会清理断电遗留的 `.stage-*` 暂存目录。已有安装、登录数据和旧来宾保持原样。旧来宾继续使用原有组件，若要使用新下载器，请另建来宾。工作台不覆盖已有目录，不自动更新桌面应用。若提示已有目录不完整，请保留现场检查。

**签名与权限。** 来宾会话无需管理员权限。专用低权限服务只接收上述三个固定应用编号，按 amd64 或 arm64 下载。大文件分段获取，整包 SHA-256、长度、包名、架构及版本校验通过后，只提取指定应用目录的普通文件，检查可执行文件和运行库，再在 `/var/lib/creance-desktops` 中一次改名发布。不添加系统软件源，不执行 deb 安装脚本。AppArmor 的用户命名空间许可只匹配两款 Electron 客户端在服务目录中的主程序。桌面应用使用普通来宾账号启动。

[来宾组件](../crates/creance-vm/src/desktop)使用系统自带的工具。`setup.sh` 负责首启时配置 systemd 和 AppArmor。`request` 与 `installer.py` 使用 Python 3.11+ 标准库，经 Unix 套接字通信，调用 curl、gpgv、openssl、dpkg、dpkg-deb 和 ldd。无需给宿主安装这些组件。

维护者更新[信任材料](../crates/creance-vm/src/desktop/trust.json)时须从厂商渠道独立核对。Claude 和 ChatGPT 分别固定 [Anthropic 公钥](https://downloads.claude.ai/claude-desktop/key.asc)和 [OpenAI 公钥](https://persistent.oaistatic.com/codex-app-prod/linux/repository-signing-key.gpg)及指纹。安装器验证 Release 签名、日期和可选有效期，再核对 Packages 的 SHA-256 与长度。超过 30 天的索引会被拒绝。OpenCode 固定该次 GitHub 发布证明的签名公钥、签名和声明。升级时按 [GitHub 发布完整性验证说明](https://docs.github.com/en/code-security/how-tos/secure-your-supply-chain/secure-your-dependencies/verify-release-integrity)独立核实发布者、证明链及两种架构的文件，同步更新版本、发布编号、大小和测试。运行时只校验固定证明，不从下载站临时导入新密钥。

浏览器和这些应用共用一张来宾桌面。同一工作台内一次只接受一个桌面操作。正在打开或关闭时，请等当前请求结束后再点。**结束共享桌面会话**会关闭桌面里的所有窗口，包括其他工作台打开的窗口。请先保存工作。关闭回执不明时请检查实际状态。

`creance oauth` 使用本地回环端口转发到同一张来宾桌面，可用原生 VNC 客户端连接。回车或输入结束只关闭本次转发，桌面及其中的登录会话可能仍然存在。完成授权后请按需退出账户，在工作台打开“浏览器”并确认结束共享桌面。

### Claude Code 隐私边界

面板启动的 Claude Code CLI 进程默认设置 `DISABLE_TELEMETRY=1`、`DISABLE_ERROR_REPORTING=1`、`DISABLE_FEEDBACK_COMMAND=1`、`CLAUDE_CODE_DISABLE_FEEDBACK_SURVEY=1` 和 `CLAUDE_CODE_DISABLE_OFFICIAL_MARKETPLACE_AUTOINSTALL=1`。这些设置减少可选指标、错误报告、反馈和自动安装。其他 Agent 与手动打开的终端不继承这组启动参数。Creance 保留安全预检和自动更新，不改已有设置文件。项目设置和组织策略可能影响最终行为，参见[厂商数据说明](https://code.claude.com/docs/en/data-usage)和[配置优先级](https://code.claude.com/docs/en/settings)。

| 关切 | 可核实的边界与建议 |
|---|---|
| [社区对 WebFetch 的报告](https://github.com/anthropics/claude-code/issues/6166) | 官方确认安全预检会发送目标主机名。不要在任务中引用敏感内部域名。 |
| [粘贴内容与本地副本](https://github.com/anthropics/claude-code/issues/90301) | 官方确认存在本地明文会话记录。社区列出的每一处副本未逐版本核实。不要粘贴密钥，也不要把来宾历史自动带到其他环境。 |
| [关闭遥测后的功能差异](https://github.com/anthropics/claude-code/issues/73320) | 官方说明关闭遥测会影响功能开关，Remote Control 可能不可用。单个版本的界面现象不能推断为所有版本通用。 |
| [组织自建 OpenTelemetry](https://code.claude.com/docs/en/monitoring-usage) | 依组织配置可能记录提示或工具内容。Creance 从虚拟机和 SSH 子进程环境过滤宿主 `OTEL_*`，来宾内部、MCP 和插件仍需各自审核。 |

模型推理需要向服务端发送输入。以上设置不会改变账户的数据保留或训练偏好，也不会阻止用户主动发送数据。账户识别方式和处罚原因无法由这些报告推定。

### 工作区与审批

Linux QEMU 工作区必须是绝对路径且不含单引号或逗号。旧记录若不符合这一要求仍可查询和停机，启动时会拒绝。保留原盘和目录并先备份，避免直接编辑实例记录。

审批按环境和动作区分，有效期 10 分钟。环境目录应属于当前用户且不允许组或其他用户写入，`.approvals` 为 0700，批条为单链接普通文件 0600。过期后需重新审批。异常文件会保留，查询不会清扫其他文件。没有配置审批通道时普通身份操作沿用原规则，要求审批的插件仍拒绝运行。

### 核对上次操作

创建和启动时，请等页面显示本次操作结果。重复点击不会重新提交。同一服务仍在执行时，相同请求会跟随原任务，创建参数不同时会被拒绝。刷新、关闭页面或停止等待都不会取消后台任务。

- **刷新或等待超时**时，在原标签页点“重新检查”。页面只读取记录。等待回执最多 10 秒，每次读取最多 4 秒，跟踪后台任务最多 20 分钟。超时后仍可继续查询。
- **服务重启**后，原页面的访问令牌会失效。刷新页面，或打开新端口的工作台，展开“近期操作记录”，用动作、编号和时间核对。点击“重新读取记录”可更新列表。
- **没收到编号或显示待核对**时，请勿直接重试。最近一次成功可能属于其他请求。点击“查看当前状态”退出本次核对，再检查配置、磁盘和实际运行状态。没有收到编号、新开标签页、禁用浏览器存储或更换端口时，页面可能无法自动找回对应编号。

每个环境目录的 `state/operations.json` 保留最近受理的 32 次工作台操作，超过上限时移除最早的记录。只展示当前配置对应的条目。记录只保存编号、配置路径摘要、动作、时间、结果和失败分类。身份切换时随原身份归档，切换失败回滚时一并恢复。切换记录未决时暂停历史查询，应急停止不会改动原记录。

如果提示无法保存操作记录且请求尚未执行，先保留原文件并检查权限与磁盘空间。确需停止时，核对 `CREANCE_CONFIG` 后可使用 `creance stop`。如果提示操作可能已经生效，请先核对现状。CLI 不依赖这份历史文件。

<details>
<summary>本地 HTTP 接口与兼容行为</summary>

- `GET /api/operations` 按受理先后从新到旧返回摘要。`GET /api/operations/{action}/{run_id}` 查询单次操作。`action` 可为 `setup`、`up`、`stop` 或 `security-check`。两者都需要当前服务的 `x-creance-token`。请勿在日志中打印令牌。
- 异步请求返回 `202` 和正整数 `run_id`。附着原任务时另有 `already_running: true`。同步停止返回 `200`、`ok: true` 和编号，随后应重新读取当前状态。停止失败返回 `409` 并带编号。受理前拒绝没有编号。同步停止已执行但结果无法保存时返回带编号的 `503`。
- 单次查询的 `200` 仅说明查到了记录。状态为 `running`、`succeeded`、`failed` 或 `unknown`。只有同一环境、动作和编号的 `succeeded` 能确认那次操作成功。服务重启或由另一个进程查询尚未落盘的终态时，返回 `unknown`。没有匹配记录返回 `404`，历史不可读返回 `503`。
- `/api/events` 保留最近 64 条内存事件，`/api/setup-progress` 仍提供阶段提示。两者都不能单独证明某次操作成功。读取记录不会重放请求。

</details>

## 5. 收工

```sh
creance stop                # 关虚拟机，清理闸门并停核心，保留磁盘和配置
creance stop --keep-proxy   # 关虚拟机和本实例的闸门，保留核心
creance proxy-stop          # 只关闸门和核心，虚拟机保持原状态
```

托盘“停止核心”等同于 `creance proxy-stop`。环境停止失败时，程序仍尝试撤销本实例的闸门。无法确认虚拟机停止时保留代理核心。Linux 上如果进程记录无效，或缺失但仍有启动证据，请保留记录和磁盘，核对进程状态后再操作。提示清理失败时，先核对闸门、隧道和代理的状态，不能仅凭窗口关闭认定环境已停。

## 在线冒烟（开发者）

无需自备节点——本地 mihomo 以 `direct` 节点出真网：

```sh
mkdir -p /tmp/creance-smoke
cat > /tmp/creance-smoke/config.yaml <<'YAML'
mixed-port: 7891
bind-address: 127.0.0.1
allow-lan: false
mode: rule
ipv6: false
dns: {enable: true, ipv6: false, default-nameserver: [https://1.1.1.1/dns-query], nameserver: [https://1.1.1.1/dns-query]}
proxies: [{name: D, type: direct}]
proxy-groups: [{name: S, type: select, proxies: [D]}]
rules: ['MATCH,S']
YAML
target/proxy-core/mihomo -d /tmp/creance-smoke -f /tmp/creance-smoke/config.yaml &
sleep 2
CAGE_ONLINE_PROXY=socks5://127.0.0.1:7891 cargo test --release -p creance-net --test egress_loopback -- --ignored --nocapture
kill %1
```

两行 `ok`（trace + DoH 真实出网往返）即冒烟通过。

## 身份备份与恢复

先确认 `CREANCE_CONFIG` 指向要备份的配置。下面的示例在当前目录创建一个新包，恢复到独立目录。真实导出和读取加密包都需要预先通过环境变量 `CREANCE_BUNDLE_PASSWORD` 配置主密码或已有的 `keychain:` 引用。不要把密码写进命令参数或脚本。

```sh
# 预览不写包。只迁移当前身份时，把 migrate-export 换为 bundle-export。
creance migrate-export --dry-run
# 如果确实需要订阅地址和节点凭据，预览和实际导出时都加 --include-sources。
creance migrate-export --include-sources --dry-run
creance migrate-export --include-sources --file "$PWD/move.crb"

# 阅读清单，核对每项标为包含、缺失或未选择。此步不会写入目标。
creance bundle-import --file "$PWD/move.crb" --dry-run

# 目标的父目录必须存在。不要提前创建 restored，也不要先运行 init。
CREANCE_CONFIG="$PWD/restored/config.json" creance bundle-import --file "$PWD/move.crb"
```

如果不带节点库，实际导出时省略 `--include-sources`。身份包中的配置仍可能包含手填凭据。恢复完成后，使用同一个新 `CREANCE_CONFIG` 路径核对配置、补齐钥匙串引用、重新应用节点并验证网络。导入不会启动虚拟机。新程序能读 v1 和 v2 清单，旧程序不能读取 v2。

程序拒绝替换同名导出文件、已有恢复目录（即便是空目录）或同名身份快照。导入在目标旁边临时写入，逐项读取验证后再一次性发布。文件系统不支持独占发布时会报错。身份包不包含虚拟机盘或宿主工作区，缺失的数据必须从其他备份取回。

### 本机身份与审批

- `creance persona-save us1` 保存在本机的私有文件中，未加密。需要保存节点凭据时加 `--include-sources`。使用新的快照名保存下一版。
- `creance persona-use us1` 用快照里的身份建新盘。`creance identity-reset` 生成另一套来宾身份并建新盘。两者都不恢复快照保存那天的磁盘内容。
- 配置审批通道后，身份操作需要有效批条。身份 us1 的保存和切换使用 `creance approve persona-use-us1`，重置使用 `creance approve identity-reset`。
- 配置修复的 `.corrupt-*` 和钥匙串迁移的 `.pre-keychain-bak` 各自只保存一份原配置。它们可能含明文凭据，需单独保管。普通迁移遇到同名备份会中止。

### 原地身份切换与故障恢复

**操作前**请确认 `CREANCE_CONFIG` 使用目标配置的绝对路径。先停机，单独备份完整环境目录和宿主工作区，预留新覆盖盘的增长空间。旧盘里的文件、软件和登录状态留在旧盘上。已有节点库与快照不一致时会拒绝覆盖。

切换与创建、启动、停止、安全检查及代理核心启停共用环境锁。切换期间请等待操作结束再修改配置。退出时若留有未完成的切换记录，仍可尝试停止环境。

Linux 会检查停机证据、来宾身份和旧盘引用的基础镜像。新盘在私有目录中生成，验证格式、容量、基础镜像路径和一致性。切换时还会重新检查目标及审批。已有 Lima 实例暂不支持安全的原地换盘，命令会保留原实例并报错。可将身份包恢复到独立新目录。

| 结果 | 处理方法 |
|---|---|
| 成功 | 记下命令输出的归档路径。原配置、来宾身份和整个旧实例目录位于 `state/identity-backups/<编号>/previous/` 下，按原相对路径排列。新实例尚未启动。核对节点设置后再启动并重新验证网络。旧的就绪标记、工具清单、出口和安全检查记录不会沿用 |
| 准备新盘失败 | 原盘和身份仍在原位置。按报错核对工具、空间、原镜像和权限。不要用下载的新镜像替换旧盘依赖的基础镜像 |
| 切换过程中返回错误 | 程序按相反次序撤销本次移动。若提示原身份已保留，可先重新核对原环境。未启用的新资料可能留在 `state/identity-backups/failed-<编号>/` |
| 提示切换未完成 | 暂停写入。保留整个环境、工作区和 `state/identity-switch/`，包括其中的 `previous/` 和 `next/`。保留现场副本后，在副本里核对实例记录、盘、基础镜像路径、来宾身份、配置和创建戳是否属于同一次切换。无法确认时从切换前的完整备份恢复。不要删掉切换目录、补写戳或强制重建 |

这些归档未加密，含私有配置、来宾密钥和磁盘数据，且不会自动清理。旧盘和新盘共用 `state/images/` 中的基础镜像，覆盖盘记录绝对路径。不要单独移动或替换基础镜像。归档不含工作区副本、整套节点库和系统钥匙串。程序不会在下次启动时自动回放中断的切换。

## 常见问题

- **`proxy-start` 报端口占用**：若已有闸门占用原绑定，先保存工作并正常停止原环境，再启动托管代理，由程序分配可用端口。不要手改来源文件或终止未知监听者。
- **VM 起不来**时先运行 `creance doctor`。仅在确认没有已有实例和残留磁盘后重试创建。
- **首启后 `node`/`claude` 没装上**：工具链腿是 best-effort（不阻塞隔离
  契约）。在 HTTPS 中间人网络（自签证书劫持直连）下，guest 的 pinned
  下载与 claude 安装必然失败，apt(http) 后备仍可装 nodejs。全过程日志在
  guest 的 `/var/log/creance-toolchain.log`。宿主代理凭证按设计**永不**进
  guest。
- **需要重新开始**时请保留原件，确认停机并另行备份磁盘与工作区，使用独立的新配置目录。
