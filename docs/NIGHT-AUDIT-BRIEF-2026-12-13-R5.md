# 夜审任务书：第 5 轮（2026-12-13 夜）

给执行审计的会话。先读 `harness/OPERATOR-PROMPT.md`（协议全文照旧：仓库只读、工具只进
`harness/tools/`、发现只记录不修复、实机复验走 FRESH setup、诚实），再按本文的范围和
环境执行。两者冲突时以本文为准。

## 钉住的提交

`2f0da71`（main）。审计对象是第 4 轮（钉在 `7cd94f5`）之后进 main 的这些提交：

| 提交 | 内容 |
|---|---|
| `242a1c3` | F-142：gate 出口证据按授权代际归属 |
| `d2ac787` | F-144：wire 的就绪由客体自己确认；客体侧路由缺失的自动修复 |
| `a050b21` | F-145 / N1、N2：sshwire 不再抢 Lima 客体代理的端口；gate-open 等守护进程的记录 |
| `c5bc11a` | 走查 S1、S3：工具链首启段按磁盘实况盖章；`up` 到客体实测并如实告知；安装脚本先验后跑；浏览器的 AppArmor 配置 |
| `bdf2117` | F-135、F-136：令牌常量时间比较；两条 WebSocket 通道共用一个门；先鉴权后读请求体；重复的 Host/Origin 拒绝；令牌文件 0600 断言 |
| `2f0da71` | 上面两条的测试补钉（变异之后） |

行号以 `2f0da71` 为准，引用前核对符号。

工作位置：worktree `../creance-audit`，分支 `audit/2026-12-13-r5`（从第 4 轮的分支
`audit/2026-12-13` 开出，已合入 main）。只提交 `harness/` 下的文件。

## 环境事实（本机 macOS）

- 与第 4 轮相同：macOS 27.2.1 arm64，**只有 macOS 实机**；Linux 运行时（QEMU、无网卡、
  vsock）只做静态审查，结论里标「未实机验证」。
- Homebrew cargo 1.100.1，没有 rustup，没有 cargo-semver-checks（`scripts/ci.sh` 的这两步
  会跳过）。node 已修好（Homebrew 26.15.0），第 4 轮任务书里的 `/tmp/creance-node-shim`
  不再需要。`ui/node_modules` 若落后于锁文件，先 `npm ci`。
- 网络：直连 GitHub / crates.io 常断，先走代理
  `https_proxy=http://127.0.0.1:7897 http_proxy=http://127.0.0.1:7897`（端口以
  `scutil --proxy` 为准）。
- 基线：`sh scripts/ci.sh` 在 `2f0da71` 上 macOS 绿（Rust 339 项、界面 77 项）。
- **这一晚的网络**：晚高峰宿主裸网络对 GitHub、Google 基本不可用——客体里 GitHub 的
  20.7 MB 下载 180 秒只到 10.3 MB，21:08 宿主上三个固定下载地址全部 0 字节。经托管
  出口 apt 快 17 倍，但 GitHub 和 Google 的下载同样失败。所以：
  - **不要做需要把工具链下载完整的首启复验**，那一晚做不成，失败不代表代码有问题。
  - 验证「装不完整时如实上报」不需要订阅，也不需要网络好：开一个隔离 profile 走
    FRESH setup，预期 `creance up` 返回 0，并在标准错误里说明工具链不完整、列出缺的
    部件；客体里 `/var/lib/creance-toolchain-incomplete` 与之逐项一致。

## 主会话交来的证据

在本机 `/tmp/creance-j1-1213/evidence/`（已脱敏，重启会丢）。**先判断这些证据能不能
支撑主会话的结论，再决定信多少。**

| 文件 | 内容 |
|---|---|
| `s1-outcome.log` | 在一个装不完整的环境上，`creance up` 的输出、宿主侧记录、客体里的章和日志、AppArmor 文件、内核日志里的 `profile_load`；停机再 `up` 一次 |
| `s1s3-verify.log` | 推倒重建的那一轮：其中有一次 `creance up` 因为 `limactl start` 等满十分钟而返回 1，客体继续装 |
| `s1-toolchain.log`、`s1s3-toolchain-firstboot.log` | 客体里的首启日志原文 |
| `f135-probe.log`、`f135-probe.sh` | 在真实的工作台上用原始请求探测令牌门的逐项结果 |
| `mutation-s1/SUMMARY-s1.txt`、`SUMMARY-s1b.txt`、`runs1.sh` | 主会话自己的变异运行：36 个变异体、两轮 |
| `mutation-s1/ci-s1.log` | 主会话在本机跑的 `scripts/ci.sh` |

主会话自己认为**证据不足**的地方：Chrome 带着沙箱启动没有验到（客体里没有浏览器）；
按需安装 Claude 的新写法只有单测；「预装的 Claude 装给了谁」和 N6 都是看到现象、没有
做「改掉再复现」。

## 范围（按顺序做）

### A. 第 4 轮发现的修复：复核，并重做变异

1. **F-142**（`242a1c3`）：采样带着发起时的授权代际落地。重做第 4 轮列出的变异
   （续租、判关、基线、硬上限、代际比对被删），确认测试会红。
2. **F-144**（`d2ac787`）：
   - wire 的 `ready` 必须有客体自己当次授权的确认：确认能否伪造（客体里的探测脚本、
     标记行 `creance-wire-probe v1` 是会话用户可写的环境里跑出来的）、能否卡在
     `ready`（确认过期 45 秒之后）、关闸再开之后旧确认是否还算数；
   - 自动修复：`pkill -x -u "$(id -u)" creance-egress` 由客体会话用户执行——它能不能被
     客体里的进程利用（诱导 gate 守护进程反复执行、或借它结束别的进程）；修复的预算
     （每次授权 3 次、间隔 20 秒）是否真的封顶；
   - 探测走 `limactl shell`，没有超时的那几处材料推送是否仍能拖住看门狗的一个 tick。
3. **F-145 / N1、N2**（`a050b21`）：迁移块的条件（`[ -x /usr/local/bin/lima-guestagent ]`）
   在 QEMU 客体上是否确实不触发；`gate-open` 等记录文件的 5 秒是不是一个可以被拉长
   去占住调用方的窗口。

### B. 这一轮新进的改动

1. **S1**（`c5bc11a`、`2f0da71`）：
   - 盖章逻辑：`/var/lib/creance-toolchain-done` 与 `-incomplete` 的信任边界——章由 root
     写在 `/var/lib` 下，会话用户能不能伪造或删除（删掉「已完成」章会不会让下一次开机
     重跑下载段）；
   - 「审计脚本」`creance_vm::toolchain::AUDIT` 同时进供给脚本和宿主对客体的调用：以会话
     用户身份跑出来的答案能否被客体里的进程操纵（PATH 里的假 `node`、假的
     `~/.local/bin/claude`），从而让宿主侧的记录说谎；这会误导谁；
   - 宿主侧记录 `state/toolchain-missing` 的权限与写入是否原子；谁读它；
   - `creance up` 在工具链不完整时仍然返回 0——`/api/up` 与向导据此报「环境已就绪」，
     这个组合现在对用户说了什么；
   - 预算从 300 改到 600 又收回：余量钉（Lima 的十分钟）是不是一个够硬的保证；
   - `timeout 90 apt-get update`：把 apt 的更新从中间截断，会不会留下可被利用的状态；
   - `--connect-timeout 30` 与校验和：下载中断后的残留文件是否一定被拒绝
     （`sha256sum -c` 之前有没有先删旧文件）；
   - 首启日志改成追加而不是清空：会不会无限增长；
   - 工作台里四条安装命令的新写法：`$HOME` 展开、`head -n 1 | grep -q "^#!"` 在
     `pipefail` 下的 SIGPIPE、下载失败不留旧文件、`rm -f "$f"` 的目标能否被改写。
2. **S3**：AppArmor 配置只对一个路径放行 `userns`。该路径上的二进制由 root 安装、校验和
   固定——有没有办法让别的程序借这条配置（路径替换、硬链接、`chrome_sandbox` 的
   setuid 位）；`apparmor_parser -r … || true` 失败时有没有人知道。
3. **F-135、F-136**（`bdf2117`）：
   - `constant_time_eq` 变成 `pub` 之后，比较的源码钉是否可靠（编译器会不会把它优化成
     提前返回）；
   - 两条 WebSocket 通道共用 `ws_gate` 之后，有没有哪条通道因此比原来多放行或少放行
     （无 Origin 的 CLI 调用、`Origin: null`）；
   - **先鉴权后读请求体**带来的新面：403 之后不读 body 就关闭连接，会不会留下半截请求
     被下一个连接读到（本服务每个连接只处理一个请求，请核实）；声称 1 MiB 的连接被拒后
     的槽位回收；
   - 重复 Host/Origin 一律拒绝：`ssh -L` 转发、预览代理、Tauri 状态探测有没有合法场景带
     两个 Host 或两个 Origin；
   - 0600 断言只在 unix 下编译。

### C. 主会话报告的新现象（只判断，不修）

写在 `docs/OPEN-ITEMS-2026-12-13.md` 第二节，N3–N6 与「预装的 Claude 装给了谁」。请独立
判断：哪些是安全面（比如首启下载走宿主裸网络时真实 IP 的暴露；被打断的首启重放时
DNS 未就绪），哪些只是可用性。

### D. 不在本轮范围

- 桌面页最小样式（分支 `fix/desktop-page-layout`，没有合入 main）。
- 第 4 轮已经给过结论、这一轮没有再动的条目。

## 产出

- `harness/findings/NNN-<slug>.md`，从 146 起编号，同步 `INDEX.md`。
- `harness/state/STATE-r5.md`，以及给业主看的
  `harness/state/SUMMARY-2026-12-13-r5.md`：对「内部自用 / 同事试用 / 外部
  agent」三档分别给出放行、有条件放行或不放行，条件逐条列出；第 4 轮的
  F-135、F-136、F-142、F-144、F-145 与走查的 S1、S3，逐条标明复核结论
  （已修复且变异确认 / 已修复但证据不足 / 未修复 / 新发现），并回答主会话
  交来的证据够不够支撑它的结论。
- 证据放 `harness/tools/r22-delta-2f0da71/evidence/`。

## 诚实要求

- 不相信提交信息和主会话的「已验证」，逐条复现。
- 测试全绿不是没有漏洞；找不到也要留下检索记录。
- 没验证的写「未验证」，不写成「通过」；因为网络做不成的，写明是哪一步做不成。

## 隔离红线（同第 4 轮）

- **永不操作 `~/.creance`、`~/.claude-cage`、`~/.lima`**，不停、不删任何不是你创建的实例
  或 launchd 服务。
- 每条 `creance` 命令都带 `CREANCE_CONFIG=/tmp/creance-audit-<slug>/config.json`，禁止裸调。
- 需要真实 guest 时最多同时跑一个 VM（不超过 8 GiB）；用完 `creance stop`，经该 profile
  的 Lima home 执行 `limactl delete`，再删目录。
- 本机没有可供自动化使用的订阅。
- 主会话的隔离环境在 `/tmp/creance-j1-1213`（Lima 实例名带 `creance-j1`），**不要碰**；
  只读它 `evidence/` 下的文件。
