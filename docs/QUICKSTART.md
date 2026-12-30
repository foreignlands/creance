# creance 快速上手（内部测试版）

Ubuntu 推荐从「显示应用」打开 **Creance**。也可以使用 [AI 安装提示词](../README.md#quick-start) 配好桌面入口，或在首次设置页复制配置提示词。下面同时保留命令行路径，便于排障。

## 0. 安装

**使用本地安装包**。在 Ubuntu x86_64 上，先核实来源并核对随包摘要，再双击 `.deb`，或在文件所在目录执行下列命令。这里使用 0.10.1 作例子。SHA-256 只能核对内容，不能证明发布者身份。已有用户目录版请沿用原渠道更新，避免个人菜单遮住系统安装。

```sh
sha256sum -c creance-v0.10.1-linux-amd64.deb.sha256
sudo apt install ./creance-v0.10.1-linux-amd64.deb
```

**检查更新**。首次设置或工作台中打开「版本与更新」。系统包只查本地 APT 索引，结果可能过期。使用系统包时可以自愿[接入签名更新源](LINUX-FIRST.md#接入稳定源)。请沿用原渠道，先保存工作、确认来源和变更范围，授权升级后退出并重开，核对运行版本。此页不会添加软件源、请求提权或改写来宾磁盘。

**从源码安装**。需要 Rust 和 Cargo，Ubuntu 桌面额外需要 [Tauri Linux 开发依赖](https://v2.tauri.app/start/prerequisites/)。需要管理员权限的操作应先确认。常用依赖命令如下。

```sh
sudo apt install build-essential pkg-config curl file libwebkit2gtk-4.1-dev libssl-dev libxdo-dev libayatana-appindicator3-dev librsvg2-dev
```

```sh
git clone https://github.com/foreignlands/creance.git && cd creance
sh scripts/install.sh
export PATH="$HOME/.local/bin:$PATH"
creance doctor
```

Linux 默认将桌面与 CLI 安装到 `~/.local/bin`，图标和菜单写入 `$XDG_DATA_HOME`，默认 `~/.local/share`。指定绝对路径 `PREFIX` 可更改安装前缀。桌面版复用已有核心或源码目录中已准备的 `target/proxy-core/mihomo`。两者都缺少时下载固定版本并核对压缩包摘要。请只使用可信构建目录。发现自定义菜单或不可用的既有核心时停止，请检查提示中的文件。纯 CLI 用 `sh scripts/install.sh --cli`，macOS 默认只装 CLI。纯 CLI 需要托管代理时，先执行 `sh scripts/fetch-proxy-core.sh` 再安装。

**第一次使用**。打开应用只进入向导。按提示完成检查、选择出口、创建并启动环境。新来宾会准备共享工具链和桌面运行库，工作台按需安装所选 Agent。原有来宾和已安装程序不会因升级宿主应用而被重装。Linux 关闭主窗口会收起应用，再点菜单图标即可恢复同一窗口。要完全退出应用，请用托盘菜单。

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

**Ubuntu 慢网首启**。创建新的 x86_64 来宾时，Creance 会核对同一安装包内的 Linux 网络核心。匹配固定版本的核心随引导盘送入来宾，无需再次访问 GitHub。自定义核心不会被复制。可选的离线介质只覆盖三个固定组件，不包含 Ubuntu 软件源、Claude Desktop 或 Codex 的下载。

慢网时，可在 `init` 之后、`setup` **之前**导入已下载的官方归档。普通用户无需手工准备。安装包使用以下命令，源码目录可用 `sh scripts/import-boot-component.sh`。导入器只会向指定配置的 `state/images/` 新增按摘要命名的已验证文件，不会覆盖旧文件。

```sh
CREANCE_CONFIG=/绝对路径/config.json /usr/lib/creance/import-boot-component /下载目录/chrome-linux64.zip
```

| 官方归档 | 文件名对应的固定摘要 |
|---|---|
| [Node.js 22.14.0](https://nodejs.org/dist/v22.14.0/node-v22.14.0-linux-x64.tar.gz) | `9d942932535988091034dc94cc5f42b6dc8784d6366df3a36c4c9ccb3996f0c2` |
| [Chrome for Testing 158.0.8127.88](https://storage.googleapis.com/chrome-for-testing-public/158.0.8127.88/linux64/chrome-linux64.zip) | `59e3b43f8b3aaa292238fbdcfb36a93127debd53e212510dcdc2cc8812b4b57e` |
| [Mihomo 1.19.34](https://github.com/MetaCubeX/mihomo/releases/download/v1.19.34/mihomo-linux-amd64-v1.19.34.gz) | `223fab877e5795ce780ba39902e5f0b1113c1256ae244a7160f1165e017e9ccc` |

同名文件摘要错误或为符号链接时，创建会停止并保留原件。校验通过的文件在每个新实例的引导盘各占用一份空间。来宾以只读方式挂载引导盘，复核摘要后才安装。缺少的归档由来宾在首启时下载，遇到临时断流可在本次引导的时间预算内续传，最多尝试五次。重启已完成引导的来宾不会重放安装，也不会替换已有磁盘。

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

### 订阅刷新结果

`creance proxy-refresh` 会保留失败来源的已有节点。命令行显示成功数量，并在部分失败、全部失败或没有订阅时给出明确提示。为兼容旧脚本，有来源刷新成功仍退出 0，没有成功项仍退出 2。

自动化请读 `POST /api/proxy/refresh` 的 `status`。四种结果为 `completed`、`partial`、`failed` 和 `no_sources`。HTTP 200 和 `ok: true` 仅表示批次执行完毕。用 `refreshed` 和 `failed` 核对成功数量和失败详情，先处理失败原因，避免重放整个批次。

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

### 进入来宾终端和桌面

首次设置和工作台跟随系统明暗偏好。左侧「来宾终端」通过已有认证通道打开虚拟机内的 Bash，可以直接输入 `pwd` 和 `whoami`。它继承工作台安装命令的搜索路径。已有 CLI 会话时，此入口返回正在运行的终端。点「打开 Bash」切换前先保存工作，当前终端只支持一个前台会话。切页保留会话，结束终端或刷新整个窗口会断开进程。

在桌面或终端点「收起侧栏」可以腾出更多空间，点「显示侧栏」恢复，连接和来宾分辨率保持不变。

「来宾桌面」打开或返回共享画面。初次单独打开时桌面可能没有应用窗口，点「打开应用」选择程序。桌面客户端在来宾 Linux 上运行，画面经 SSH 和嵌入式查看器显示。查看器断开不会关闭来宾应用。点「结束共享桌面会话」则会影响整张桌面。

**只关一个窗口**　先保存工作，点击画面中要关的窗口，然后在查看器点「关闭当前窗口」。确认后，Creance 向来宾当时有焦点的窗口发送 [Alt+F4](https://openbox.org/help/DefaultConfiguration)。请留意应用自己的保存或退出提示。OpenCode Desktop 2.6.7 首次退出若弹出后台运行说明，选 **Quit**。窗口消失后[共享服务仍可能运行](https://github.com/anomalyco/opencode/issues/60983)，其他终端或 MCP 可能正在使用它。仅想离开画面时用「暂停查看」。

**已有环境如何升级显示组件**　升级宿主不会自动写入旧盘。启动来宾后，进入「应用」，看「来宾显示组件」。点「重新检查」会同时读取桌面应用的安装来源和可用版本，不会下载或更新任何东西。

- 看到「更新组件」时，点它并确认。来宾用随宿主提供的源码离线编译，在用户目录内自检和切换，不需要打开网络或输入管理员密码。
- 更新完成后新连接使用新版。已有窗口继续运行。要马上切换画面，在来宾桌面点「暂停查看」再点「恢复查看」。不要点「结束共享桌面会话」，它会关闭来宾窗口。
- 断线、超时或版本变化时，先点「重新检查」。如果已经显示「已是最新」，无需再更新。缺少编译器、头文件或目录不可用时，保留原环境，仍可用终端和原生 OAuth。需要新的系统依赖时，先备份并另建环境。

**画面和输入**　首帧绘出才显示「已连接」。宿主需要 WebCodecs 和 H.264 4:4:4 解码器。Ubuntu 建议安装 `gstreamer1.0-libav`。点击画面后输入，支持物理键位、组合键、功能键和输入法提交的文字。系统拦截的快捷键可能无法传递。剪贴板、拖放和文件传输不通过此通道。共享桌面请避免多人同时操作键鼠。

### 可选的 Magpie 集成

两个入口使用各自所在系统的本地服务，均不要求启用局域网共享。

- **来宾 MCP**。先在来宾中准备独立的 Magpie、Claude Code 或 Codex CLI。核对[路由分配及配置同步的影响](https://usemagpie.ai/docs/zh/mcp-router)，仅授权需要的工具。启用路由后，在「MCP 工具」选择已安装的助手，启动后在助手中检查工具清单。Creance 只在本次启动指定来宾回环地址 `127.0.0.1:3425` 的 `/mcp/magpie/hub/claude` 或 `/mcp/magpie/hub/codex`。Claude 使用严格模式，Codex 合并本次设置，可能保留其他 MCP。请勿复用已有的 `creance_magpie` 名称。结束本次会话后从「应用」启动，不再附加上述参数，已有客户端配置仍然有效。Magpie 自己可能同步配置或提供 `run_code`。路由名称无法隔离来宾内其他进程。不要映射宿主服务或复制宿主凭据。
- **宿主用量**。进入「用量与额度」后点「读取统计」。Creance 仅向本机默认回环网关查询[近七天网关汇总及缓存额度](https://usemagpie.ai/docs/remote)，不发送密钥，不触发主动刷新。仅显示请求数、输入和输出 Token（不含缓存）、订阅窗口已用比例及重置时间。未经过网关的直连会话不计入，宿主的其他应用可能计入。不同订阅分开显示，序号只在当次结果中有效。没有数据、无法连接和接口不匹配分别提示。不会保存用量记录或把宿主统计转发给来宾。

### 从工作台安装 Agent

**刷新后继续工作**。打开「应用」，等组件检查完成。原桌面仍在运行时，点「回到已有桌面」即可连接。操作会再次核对当前来宾，不会重新启动应用或发送消息。无法确认时先重新检查。请在来宾内核实具体窗口、登录和对话记录。若已结束桌面或关闭虚拟机，未保存的窗口无法通过此入口找回。

**旧环境**。安装服务不可用时仍可打开已经安装的应用。旧服务只能安装。Linux 上有两个已确认的旧版可在关机副本上离线升级安装服务，详见源码中 `docs/LINUX-FIRST.md` 的“旧来宾安装服务维护”。没有版本回执的旧应用仍可打开，显示“版本未知”，不会自动替换。显示组件更新只处理显示通道，不会替换系统应用、升级安装服务或重建磁盘。若必须升级来宾基础环境，先核对数据和恢复方式，再决定是否迁移。

工作台集成需带令牌访问 `GET /api/desktop/status`。确认后返回 `instance` 和 `open`，未确认返回 409。组件清单中的 `desktop_open: null` 表示未知，`installer` 为 `current`、`legacy` 或 `unavailable`。

「启动台」首先显示 Claude Desktop 和 ChatGPT 的快捷入口。桌面收到启动回执或命令行连通后，快捷入口显示本次最近使用的应用。刷新页面或切换来宾会清空最近使用，不保存账户、命令或 MCP 授权。切换到「列表」可紧凑浏览全部应用，操作与启动台相同。

「应用」页提供[来宾原生桌面](#来宾原生桌面)和命令行工具。下表中的八个 CLI 支持按需下载和更新。Kiro 仅提供 CLI。

在「网络与环境」中启动环境，按提示点击「连接网络」或「重新联网」，完成出口检查，等网络通路就绪。需要确认地区时，请核对后再授权。工作台建议运行安全检查时，点击「运行安全检查」可查看相应操作记录。在「应用」点对应 CLI 的「打开」，缺少软件时先核对提示，确认后在虚拟机内下载安装，显示“已装”后再点即可启动。已经能找到命令时直接启动。再次点击当前 CLI 会回到现有终端，切换 CLI 前会请你确认断开原会话。登录和授权仍由用户在来宾内完成。不要将宿主密钥目录放进共享工作区。

| Agent | 安装来源与限制 |
|---|---|
| [Claude Code](https://code.claude.com/docs/en/setup) | 官方安装器，面板启动会使用下方隐私默认值。 |
| [Codex CLI](https://github.com/openai/codex#installation) | OpenAI 独立安装器，无需预装 npm。首装时对当前安装器的文件下载最多尝试五次，支持同一来源断点续传。由官方安装器校验，切换来源时重新下载。 |
| [Gemini CLI](https://www.npmjs.com/package/@google/gemini-cli/v/0.74.1) | Node.js 20+。直接下载 Google 的 0.74.1 包，校验固定 SHA-256 后在用户目录发布入口。未附带可选的原生终端和系统钥匙串扩展。 |
| [OpenCode CLI](https://opencode.ai/docs/) | 首次安装使用官方 2.6.7 Linux 平台包。同一次安装中断后自动续传，校验 SHA-512 并验证可运行后才发布到 `~/.opencode/bin`，保留已有入口。后续手动更新使用 `opencode upgrade`。 |
| [Aider](https://aider.chat/docs/install.html) | 官方脚本按需下载 uv、Python 3.12 和依赖，需要额外带宽与磁盘。 |
| [Goose](https://github.com/aaif-goose/goose/releases) | 官方 CLI 下载器。Linux 需要 bzip2，首次启动时配置。 |
| [Kiro CLI](https://kiro.dev/docs/cli/installation/) | 官方 Linux 安装器，仍受平台兼容性约束。 |
| [GitHub Copilot CLI](https://docs.github.com/en/copilot/how-tos/copilot-cli/set-up-copilot-cli/install-copilot-cli) | 首装使用 GitHub 的 Linux [x64](https://www.npmjs.com/package/@github/copilot-linux-x64/v/1.0.129) 或 [arm64](https://www.npmjs.com/package/@github/copilot-linux-arm64/v/1.0.129) 原生包，固定 1.0.129 版并校验 SHA-512。需要 glibc 和 OpenSSL 运行库，无需 npm。 |

工作台只提供注册表内的固定安装入口。网络状态未确认时拒绝发起安装。后台脚本执行前复查已有命令，结束后复查启动路径和原授权。来宾用 `flock` 串行安装。安装卡住或页面刷新后先重新检查，切勿为重试删除已有命令。等待上限为 15 分钟，超时并不代表来宾进程已退出。“已装”只表示在预期路径上找到可执行命令，登录、模型和插件要分别核验。

首段下载只允许 HTTPS 和 HTTPS 重定向。上述 CLI 中，除 Gemini 和 Copilot 外，安装器取自各厂商的动态脚本，脚本头检查只能拦截明显不合格式的响应，不能证明脚本的发布者或约束它继续下载的内容。选择安装意味着信任对应厂商及其依赖。安装器可能修改来宾用户的 shell 配置，例如 Codex 可能添加 PATH。首次建机时的系统组件下载走另一条路径，详见[首启限制](OPEN-ITEMS-2026-12-13.md)。

点击 CLI 旁的**更新**按钮，先复核当前安装及出口，再在原来宾内执行厂商更新命令。工作台显示操作前后的版本。版本未变时仍需核对厂商发布信息。安装与更新共享串行锁。只有用户目录中的 CLI 能通过面板更新。未安装时点击更新不会触发安装。更新前请退出该 Agent 会话（工作台会挡住正在连接的对应终端），更新失败请重新检查状态，不删除已有命令。Goose 的 bzip2 由新环境首启准备；旧磁盘若缺少该依赖，不会自动获取管理员权限。

Gemini 首装仍使用固定 SHA-256。显式更新读取官方 npm HTTPS registry 的 latest 元数据，仅接受固定包名、正式数字版本、精确官方 tarball 地址和 SHA-512 integrity；先验证整个包和新版本运行，再原子切换 Creance 管理的入口，保留旧包，不覆盖个人安装、不降级、不运行 npm 生命周期脚本。这一更新的信任根是 npm registry 的 HTTPS 元数据，而非新版本的独立代码内固定摘要。

Copilot 首装会先在来宾中检查启动版本，再创建 `~/.local/bin/copilot`。已有入口会保留。工作台会排除 [VS Code 附带的同名引导程序](https://github.com/microsoft/vscode/blob/main/copilot_shim/REQUIREMENTS.md)。首次使用时可在来宾终端运行 `copilot`，按提示输入 `/login`。面板更新调用 [`copilot update`](https://docs.github.com/en/copilot/reference/copilot-cli-reference/cli-command-reference)，后续版本由 Copilot 的更新机制管理，首装摘要只覆盖初始安装包。

### 来宾原生桌面

**用本地模型试用 OpenCode**

1. 启动来宾，展开工作台「本地模型」。初次展开只检查状态，不会下载或加载模型。OpenCode CLI 和 Desktop 可分别按需安装。此模式面向 OpenCode 2.6.7，采用[独立配置](examples/opencode-local.json)，只开放文字对话，禁用工具调用。
2. 验证网络出口后选「下载」。Qwen2.5 Instruct 提供 0.5B、1.5B、7B 三档。CPU 环境建议先试 0.5B。没有 Ollama 时，x86_64 Linux 来宾会先下载[固定版本运行时](https://github.com/ollama/ollama/releases/tag/v0.40.26)并校验 SHA-256，为此请在模型之外预留约 5 GiB。慢网中断后刷新状态，再次下载会尝试续传。下载成功后仍使用之前的配置。
3. 保存工作并退出原窗口或终端，点「切换」。已安装模型可离线加载。核对「已选择」及 [Ollama 实际使用的显存](https://docs.ollama.com/api/ps)。来宾能看到受支持的 GPU 时自动加速，普通 KVM 来宾通常使用 CPU。空闲约五分钟后可能卸载，再点「重新加载」即可。CPU 处理长提示可能需要几分钟。
4. 从这里打开 OpenCode Desktop 或 CLI。在新会话核对 **Probe** 和 **Local / coder**，告诉它一个虚构名称。退出后重新打开原会话，追问名称。每个模型有独立的配置和历史，切回原模型可继续。已有进程不会热切换。

所有受管文件保存在来宾的 `~/.local/share/creance/models`。为避免[后台服务端口冲突](https://github.com/anomalyco/opencode/issues/50672)，三个模型各自使用来宾回环端口 21431、21432、21433。Creance 不修改已有的 OpenCode 服务注册，若端口被占用请先查明占用者。独立推理服务只监听来宾 `127.0.0.1:11439`，不连接宿主的模型服务。「恢复原配置」取消对新启动的 OpenCode 的模型选择，保留模型和会话。原配置可能使用在线服务，重开前请确认。若打开失败，请先刷新状态，检查可用内存、磁盘和端口占用，避免重复操作。

**Claude Desktop 登录**。新版来宾会安装 GNOME Keyring。受管 Claude 启动时会为本次进程和它启动的浏览器补上网页与回调链接的处理器，保留用户的默认应用设置。首次启动提示创建或解锁密钥环时，请在来宾桌面自行操作，设置非空口令，不必把口令交给安装助手。请在彻底退出 Claude 后再打开，验证 [登录能否保留](https://code.claude.com/docs/en/desktop-linux)。旧来宾若缺失密钥环，升级宿主程序不会自动补装。请保留原盘和会话。

**按需安装，确认后下载。** 新建的 Ubuntu 24.04 来宾在首启时准备安装服务。确认环境和出口可用后，在「应用」点「安装」。前三款会先请你确认，再在来宾中下载并验证。看到「打开」后，在共享桌面中确认窗口并登录。从桌面点「打开应用」可回到启动台，原窗口保留。启动回执仅说明已发送请求，若回执缺失请先查看现有窗口。

**更新受管应用。** 仅当新版来宾服务可用且有受管版本记录时，Claude Desktop 和 ChatGPT 才会显示「更新」。先保存工作并结束共享桌面会话，再点「更新」并确认。查看版本变化或未变提示。工作台会重新读取安装结果。签名、下载或解包失败时保留原版本，拒绝降级。切换后未能确认结果时，请先重新检查。OpenCode Desktop 固定版本，Antigravity 由你管理，系统安装优先且不由 Creance 更新。

| 面板入口 | 下载来源及限制 |
|---|---|
| [Claude Desktop](https://code.claude.com/docs/en/desktop-linux) | Anthropic 的 Linux 测试版。安装器从签名稳定源选择支持的最新版本，最低 19.56994.1。Cowork 有额外的虚拟化要求。下方 CLI 隐私设置不覆盖桌面应用。 |
| [ChatGPT (Codex)](https://learn.chatgpt.com/docs/linux/linux-app) | OpenAI 的 Linux 预览版。使用签名稳定源，最低 26.1218.42203。打开 ChatGPT 后在应用内选择 Codex。 |
| [OpenCode Desktop](https://github.com/anomalyco/opencode/releases/tag/v2.6.7) | 固定为 v2.6.7，验证 GitHub 不可变版本的签名证明与对应架构的 deb 摘要。新来宾首启提供 X11 键盘库 `libxkbcommon-x11-0`，安装前检查该库。桌面程序与 `~/.opencode/bin` 里的 CLI 独立。 |
| [Antigravity](https://antigravity.google/docs/getting-started/) | 需要在来宾中准备可执行的 `antigravity` 入口。官方压缩包里的程序名为 `Antigravity`，区分大小写。可以在来宾 `~/.local/bin` 中为它建立小写同名链接，保留已有文件。 |

**慢网或断线后如何继续。** 安装器给每轮下载约 12 分钟，分段传输短时停顿会自动重试。工作台断开时，来宾里的安装可能仍在进行。等这轮结束、确认出口可用后，再点同一个应用。面板先检查安装状态，未安装时才发起下一轮。刷新页面不会重新提交安装，关闸后也不会改走直连。

新来宾的安装服务按 2 MiB 分段，最多同时下载 8 段。只有服务器明确确认范围和总长度的响应才能保存进度。每次续传都重新验证签名记录，再按应用、架构、来源、版本、长度和摘要匹配已保存的字节。软件包变更时重新下载，整包校验失败时清除损坏分段。解包或最终改名失败时保留下载，重试仍会校验整包。

**空间与旧环境。** 服务在来宾的 `/var/lib/creance-desktops` 下保留私有的 `.resume-*` 目录，每个应用最多保留一个包的分段（上限 1 GiB）。安装时还需要整包副本和解包空间。正常发布后删除分段。下次取得安装锁后会清理断电遗留的 `.stage-*` 暂存目录。已有安装、登录数据和旧来宾保持原样。旧来宾继续使用原有组件，若要使用新下载器，可另建来宾，或在「版本与更新」展开旧来宾维护步骤，只在关机副本上由管理员操作。重开副本后点击「核验服务」，再实际打开原应用，核对项目和设置。未确认时保留原盘。旧服务、无版本记录的安装都不提供更新按钮。升级显示组件不会升级安装服务。若提示已有目录不完整，请保留现场检查。

**签名与权限。** 来宾会话无需管理员权限。专用低权限服务只接收上述三个固定应用编号，按 amd64 或 arm64 下载。大文件分段获取，整包 SHA-256、长度、包名、架构及版本校验通过后，只提取指定应用目录的普通文件，检查可执行文件和运行库，再在 `/var/lib/creance-desktops` 中发布。首装使用改名，更新使用原子目录交换。不添加系统软件源，不执行 deb 安装脚本。AppArmor 的用户命名空间许可只匹配两款 Electron 客户端在服务目录中的主程序。桌面应用使用普通来宾账号启动。

[来宾组件](../crates/creance-vm/src/desktop)使用系统自带的工具。`setup.sh` 负责首启时配置 systemd 和 AppArmor。`request` 与 `installer.py` 使用 Python 3.11+ 标准库，经 Unix 套接字通信，调用 curl、gpgv、openssl、dpkg、dpkg-deb 和 ldd。无需给宿主安装这些组件。

维护者更新[信任材料](../crates/creance-vm/src/desktop/trust.json)时须从厂商渠道独立核对。Claude 和 ChatGPT 分别固定 [Anthropic 公钥](https://downloads.claude.ai/claude-desktop/key.asc)和 [OpenAI 公钥](https://persistent.oaistatic.com/codex-app-prod/linux/repository-signing-key.gpg)及指纹。安装器验证 Release 签名、日期和可选有效期，再核对 Packages 的 SHA-256 与长度。超过 30 天的索引会被拒绝。OpenCode 固定该次 GitHub 发布证明的签名公钥、签名和声明。升级时按 [GitHub 发布完整性验证说明](https://docs.github.com/en/code-security/how-tos/secure-your-supply-chain/secure-your-dependencies/verify-release-integrity)独立核实发布者、证明链及两种架构的文件，同步更新版本、发布编号、大小和测试。运行时只校验固定证明，不从下载站临时导入新密钥。

**查看桌面**。默认显示完整桌面，画面超出窗口时等比缩小，窗口足够大时保持 100%。点「实际大小」可按 100% 查看文字，拖动滚动条查看其他区域，鼠标滚轮留给来宾应用。点「适应窗口」恢复全局视图。切换显示方式或进入全屏不会改变来宾分辨率。

**在桌面输入中文**。点一下来宾窗口，使用宿主输入法选字后提交。工作台只发送已提交的字符。启动时会保留可用的 UTF-8 语言环境。如果来宾程序只收到英文，请在它的启动环境运行 `locale charmap`，应显示 `UTF-8`。已经运行的程序不会因更新自动重启。连续滚动优化还需要新版来宾显示组件，安装宿主不会改写旧来宾磁盘。

切到其他页签或系统将窗口标为隐藏后，保留约 5 秒连接，随后暂停接收画面。返回时自动重连一次，保留缩放方式。手动点「暂停查看」后需要点「恢复查看」。如果显示已连接但画面停滞或黑屏，点「刷新画面」重建查看器。意外断开时先确认环境，再点「重新连接」。这些操作都不重启来宾应用。要释放虚拟机占用，请先保存工作再停止环境。

新建来宾启动原生应用时不再额外启动浏览器。旧来宾保留原行为。浏览器和这些应用共用一张来宾桌面。同一工作台内一次只接受一个桌面操作。正在打开或关闭时，请等当前请求结束后再点。**结束共享桌面会话**会关闭桌面里的所有窗口，包括其他工作台打开的窗口。请先保存工作。关闭回执不明时请检查实际状态。

`creance oauth` 使用本地回环端口转发到同一张来宾桌面，可用原生 VNC 客户端连接。回车或输入结束只关闭本次转发，桌面及其中的登录会话可能仍然存在。完成授权后请按需退出账户，在工作台打开“浏览器”并确认结束共享桌面。

### 在来宾里试用 GPU 编程

进入 **应用 → GPU 编程试用**。普通对话仍由来宾内的服务处理，GPU 任务单独授权。

1. 选择「检查主机」。目前支持 Linux x86_64、Python 3.11+ 和 NVIDIA。多卡时显示可用显存最多的一张卡。7B 模型建议留出 6 GiB 空闲显存，实际能否加载还取决于驱动和负载。无需 GPU 直通。
2. 已有兼容的 Ollama CUDA 运行时和 Qwen2.5 7B Instruct Q4_K_M 权重时可以直接复用。缺少组件时默认从主机直连。需要代理时勾选「通过本机 HTTP 代理下载」，填写本机 HTTP 代理端口（1–65535），确认框会显示本次连接方式。只连接 `127.0.0.1`，不保存端口，不获取系统代理配置。代理失败会停止下载，不会改走直连。来宾的网络设置不变。
   选择「下载缺少的组件」并确认后，主机向 GitHub 和 Ollama 官方库请求固定文件，分别约 1.76 GB 和 4.68 GB，首次安装建议预留 10 GB。文件保存到 `~/.local/share/creance/gpu/`，不会启动个人 Ollama 服务或改动系统安装。用「检查主机」查看缓存。连接中断后先刷新，确认没有任务在下载再重试。下载完成后校验 SHA256。日常探测检查文件和尺寸，开始推理前重新校验权重。

   想离线确认已有文件时，先点「检查主机」，再点「复核私有权重」。快速检查只看文件和大小，复核会读取 Creance 私有目录中的完整权重并比较 SHA-256。只发现缓存时可以保留到以后再下载。摘要不符时请先核对来源，复核不会覆盖、删除或重新下载文件。个人 Ollama 中的权重仍可在任务开始时按原规则校验和复用。
3. 在来宾安装 OpenCode CLI 2.6.7。要改现有文件时，把文件放在来宾 `~/Creance/`，每行填写一个文件名。最多 4 个 UTF-8 Python 普通文件，每个不超过 8 KiB，合计不超过 16 KiB。文件名以英文字母或数字开头，主体还允许下划线和短横线，含 .py 后缀最多 64 个字符。不接受子目录或链接。留空可以新建 solution.py。
4. 填写任务，例如「修改 cart.py，让 subtotal 只累加正数。修改 vat.py，让 tax 返回金额的 20%。保留两个函数的名字。」核对弹窗中的实例和文件后逐次授权。任务、代码和工具上下文会经 SSH 传给主机的临时推理进程，差异会显示在工作台。请只在可信主机和来宾之间使用，不要提交密钥。未能核对本次进程显存时中止。
5. 逐文件核对差异及完整候选文件 `~/Creance/proposal-编号/`。页面只列实际修改的文件，请确认任务覆盖范围。点「采纳为新副本」只会复制已核对的那一项到 `~/Creance/accepted-编号-原名`。预览后内容改变或同名副本已存在时停止。原件不自动替换，不执行生成代码。要继续编辑过长的副本名，请先在来宾中另取短文件名。
6. 程序只检查工具完成事件、内容变化和 Python 编译。合并前请在独立环境审阅并测试，留意顶层示例和副作用。一个任务最长约三分钟，超时或刷新后先查看来宾目录，避免重复提交。

### Claude Desktop 的隐私边界

2026 年 12 月关于设备检查的[媒体报道](https://thenextweb.com/news/claude-desktop-hidden-device-check-umber-finch-anthropic)和 [Anthropic 工程师的公开回应](https://x.com/addyosmani/status/2137276318526148657)称，部分桌面账号参与过反滥用测试，测试已停止。客户端观察不能直接解释具体账号处置，也不能推导其他平台或版本的行为。

来宾隔离限制应用能够直接访问的宿主资源。应用仍可处理来宾内获授权的信息、共享文件和用户主动发送的内容。使用前检查共享目录、剪贴板和工作区权限。下面的 CLI 设置仅针对 Claude Code；它们不能控制 Desktop 的数据收集。账号问题请核对[官方说明与申诉入口](https://support.claude.com/en/articles/8241253-safeguards-warnings-and-appeals)。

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

- **刷新或等待超时**时，在原标签页点“重新检查”。页面只读取记录。等待回执最多 10 秒，每次读取最多 4 秒，创建环境最长跟踪 135 分钟，启动为 90 分钟，其他操作为 20 分钟。第一分钟每 2 秒查询一次，之后每 10 秒查询一次。停止跟踪不会取消后台任务。超时后仍可继续查询。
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

要释放虚拟机的 CPU 和内存，请先保存来宾中的工作，等待安装或更新结束，在工作台点击「停止环境」并确认。该操作会断开终端和桌面、关闭虚拟机和代理核心，保留配置和磁盘。确认状态已变成停止后再离开。收起主窗口或暂停查看不会停机。

```sh
creance stop                # 关虚拟机，清理闸门并停核心，保留磁盘和配置
creance stop --keep-proxy   # 关虚拟机和本实例的闸门，保留核心
creance proxy-stop          # 只关闸门和核心，虚拟机保持原状态
```

托盘“停止核心”等同于 `creance proxy-stop`。环境停止失败时，程序仍尝试撤销本实例的闸门。无法确认虚拟机停止时保留代理核心。Linux 上如果进程记录无效，或缺失但仍有启动证据，请保留记录和磁盘，核对进程状态后再操作。提示清理失败时，先核对闸门、隧道和代理的状态，不能仅凭窗口关闭认定环境已停。

如果 Linux 主机异常关机后无法启动，请先核对当前环境和工作目录，确认没有其他启动或更新操作，再执行一次 `creance stop --keep-proxy`。只有在启动记录与进程记录配对、进程已不存在、控制套接字未使用且能独占启动锁时，才会清理这对残留记录。停止成功后可重新启动并检查出口。如果仍提示无法核实，请保留原始记录和磁盘，不要删除 PID 文件或重新创建环境。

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
- **首启后桌面缺组件**。首次引导会先下载显示组件的编译依赖，下载失败时再试一次。全部到齐后只安装一次。请在工作台检查组件状态和来宾的 `/var/log/creance-toolchain.log`。缺少编译依赖时，重开工作台不会自动补装，保留原环境仍可使用终端。
- **看不到 Agent 或下载中断**。Claude 和 Codex 均按需安装。先检查出口和应用的实际安装状态，确认上一次任务已结束且应用仍未安装，再决定是否重试。Codex 首装的临时文件只在本次安装中复用。登录和发消息请由本人确认，超时后先回到原会话检查。
- **需要重新开始**时请保留原件，确认停机并另行备份磁盘与工作区，使用独立的新配置目录。
