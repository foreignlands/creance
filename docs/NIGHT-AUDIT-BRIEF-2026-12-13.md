# 夜审任务书：第 4 轮（2026-12-13）

给执行审计的会话。先读 `harness/OPERATOR-PROMPT.md`（协议全文照旧：仓库只读、
工具只进 `harness/tools/`、发现只记录不修复、实机复验走 FRESH setup、诚实），
再按本文的范围和环境执行。两者冲突时以本文为准。

## 钉住的提交

`7cd94f5`（main）。审计对象是 2026-11-30 第三轮夜审之后进 main 的 93 个提交，
重点是动到安全核心路径的约 36 个。行号以 `7cd94f5` 为准，引用前核对符号。

工作位置：worktree `../creance-audit`，分支 `audit/2026-12-13`（已合入
`audit/2026-11-29` 的三轮记录和 r19/r20 工具）。只提交 `harness/` 下的文件。

## 环境事实（本机 macOS）

- macOS 27.2.1 arm64。**只有 macOS 实机**：Linux 运行时（QEMU、无网卡、vsock）
  无法实机验证，Linux-only 代码只做静态审查，结论里标「未实机验证」。
- Homebrew cargo 1.100.1；没有 rustup（`scripts/ci.sh` 的 MSRV 步骤会跳过），
  没有 cargo-semver-checks。
- node：若 `node --version` 启动即崩，用
  `PATH=/tmp/creance-node-shim:$PATH`（Homebrew 的 node 链接的 llhttp 被升级过）。
- 网络：直连 GitHub / crates.io 常断，先走代理
  `https_proxy=http://127.0.0.1:7897 http_proxy=http://127.0.0.1:7897`。
- 基线：`sh scripts/ci.sh` 在 `7cd94f5` 上 macOS 绿（Rust 278 项、界面 29 项）。

## 隔离红线（覆盖 OPERATOR-PROMPT 里较松的旧写法）

- **永不操作 `~/.creance`、`~/.claude-cage`、`~/.lima`**，不停、不删任何不是你
  创建的实例或 launchd 服务。
- 每条 `creance` 命令都带
  `CREANCE_CONFIG=/tmp/creance-audit-<slug>/config.json`，禁止裸调。
- 需要真实 guest 时最多同时跑一个 VM（不超过 8 GiB）；用完 `creance stop`，
  经该 profile 的 Lima home 执行 `limactl delete`，再删目录。
- 本机没有可供自动化使用的订阅：VM 相关的正路径只能验到「无出口时如实失败」。
- 这台 Mac 上另有一个主会话在跑首启验证，它会占用 `/tmp/creance-j1-1213`
  和 Lima 实例名带 `creance-j1` 的实例，不要碰。

## 范围（按顺序做）

### A. 第三轮留下的残留，先复核现状

1. **F-135** 令牌比较不是常量时间（`crates/creance/src/serve.rs` 三处比较）。
2. **F-136** 预认证阶段先读 1 MiB body；64 个半开连接占满槽位（本机自伤）。
3. **F-130** Tauri 壳（`app/src/main.rs`）：IPC 命令对外部来源窗口不可达、是死
   代码；托盘「退出」直接 `app.exit(0)`，没有清理；CSP 对外部来源窗口不生效；
   `CREANCE_AUTOCLICK` 和 `CREANCE_WEB_URL` 两个环境变量钩子进了生产二进制；
   PATH 的 `unsafe set_var`。
4. **F-124/125/127 租期重做**（`22101b3`）：提交说修了，但没有人复核过。重做
   第三轮的变异实验（采样失败也续约、定罪后续约、删基线门、关闸不清证据），
   确认测试会红；加一段不少于 5 分钟的浸泡。
5. **F-137** 真实桌面的端到端：需要真实 guest。主会话的首启验证会产出证据，
   入口是 `harness/tools/r21-delta-7cd94f5/evidence/j1-desktop-*`；本轮只判断
   该证据能否支撑「真实 Xvnc + RFB 首帧 + noVNC 已连接」这个结论。

### B. 11-30 之后未审过的改动

1. **租期与 gate**：`22101b3`、`4c1a38b`（wire 就绪证据）、`af9f648`（首次同步
   去 10 秒延迟）、`cf41bd5`（端点改派后重建 daemon）。wire 的 ready 证据能否被
   伪造或卡在 ready。
2. **serve 首启端点**：init、setup、up、stop、doctor、events、setup-progress、
   config-reset、network-verify。令牌门和 Host/Origin 门是否覆盖每一个；events
   环是否泄露令牌、路径、订阅信息；config-reset 的备份文件权限；异步 run 的
   竞态（重复点击、serve 重启、CLI 并发）；生命周期锁是否真的跨进程。
3. **运行时**：无网卡、vsock 控制、seal/reboot、boot contract、runtime-mode
   （`344ae36`…`9a5e46f`）。Linux-only 代码静态审；在 macOS 上请求
   `runtime-mode none` 是否确实 fail-fast。
4. **供给代数 2/3**：`creance-sshwire.service` 开机自启且以非 root 运行、
   needrestart override、resolved 全局 drop-in、`chrome_sandbox` 被设为
   root-setuid（属主与权限模式是否正确）。
5. **代理端口改派**（`d939b64`）：会不会接管或误连别人的监听；跨文件写入中途
   失败时 revision 与 endpoint 不一致是否 fail-closed。
6. **终端背压**（`e48ada9`）：credit 协议能否被滥用（ACK 超发、负数、超大值）；
   桌面桥（`desktop.rs`）没有流控。
7. **逃逸探针白名单**（`01bb083`）：`serve-token-<port>` 工件的放行条件能否被
   夹带材料绕过。
8. **界面管线**：首启页的 CSP、令牌 meta 注入、dist 新鲜度门禁。

### C. 其余

`harness/attack-surfaces.md` 里仍是「未覆盖 / 可加深」的条目，按
OPERATOR-PROMPT 的优先级继续。

## 产出

- `harness/findings/NNN-<slug>.md`，从 142 起编号，同步 `INDEX.md`。
- `harness/state/STATE-r4.md`，以及给业主看的
  `harness/state/SUMMARY-2026-12-13-r4.md`：对「内部自用 / 同事试用 / 外部
  agent」三档分别给出放行、有条件放行或不放行，条件逐条列出；每条发现标明
  已修复待复核、未修复或新发现。
- 证据放 `harness/tools/r21-delta-7cd94f5/evidence/`。

## 诚实要求

- 不相信提交信息里的「已修复」，逐条复现。
- 测试全绿不是没有漏洞；找不到也要留下检索记录。
- 没验证的写「未验证」，不写成「通过」。
