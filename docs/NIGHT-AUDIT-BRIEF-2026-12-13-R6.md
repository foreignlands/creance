# 夜审任务书：第 6 轮（2026-12-13 夜）

给执行审计的会话。先读 `harness/OPERATOR-PROMPT.md`（协议全文照旧：仓库只读、工具只进
`harness/tools/`、发现只记录不修复、实机复验走 FRESH setup、诚实），再按本文的范围和
环境执行。两者冲突时以本文为准。

## 钉住的提交

`d85d6c0`（main）。审计对象是第 5 轮（钉在 `2f0da71`）之后进 main 的这些提交：

| 提交 | 内容 |
|---|---|
| `a515daf` | N7：环境已停机时 `creance stop` 不再报错，并且会停掉代理核心 |
| `1af67f8` | F-146（gate）：看门狗的材料推送挪到各自的线程，带 20 秒预算 |
| `422f2db` | F-146（serve）：工作台调客体命令有预算，输出有上限 |
| `1cea492` | F-148：首启日志的五条安装结果行如实写 ok / failed / skipped |
| `1ff2642` | F-149：gate 的探测与修复脚本、工具链审计，不读会话用户可写的东西 |
| `d85d6c0` | 测试替身：curl 测试里的回环替身改为有界等待 |

行号以 `d85d6c0` 为准，引用前核对符号。它之后 main 上只有文档提交（不含 `harness/`）。

工作位置：worktree `../creance-audit`，分支 `audit/2026-12-13-r6`（从第 5 轮的分支
`audit/2026-12-13-r5` 开出，已合入 main）。只提交 `harness/` 下的文件。

## 环境事实（本机 macOS）

- 与第 5 轮相同：macOS 27.2.1 arm64，**只有 macOS 实机**；Linux 运行时（QEMU、无网卡、
  vsock）只做静态审查，结论里标「未实机验证」。
- Homebrew cargo 1.100.1，没有 rustup，没有 cargo-semver-checks（`scripts/ci.sh` 的这两步
  会跳过）。node 已修好。`ui/node_modules` 若落后于锁文件，先 `npm ci`。
- 网络：直连 GitHub / crates.io 时通时断，先走代理
  `https_proxy=http://127.0.0.1:7897 http_proxy=http://127.0.0.1:7897`（端口以
  `scutil --proxy` 为准）。
- 基线：`sh scripts/ci.sh` 在 `d85d6c0` 上 macOS 绿（Rust 356 项、界面 77 项）。
- **这一晚的网络变了**：主会话 23:00 探测，宿主裸网络对 nodejs.org、GitHub、Ubuntu
  镜像站都有应答（第 5 轮那一晚是全部 0 字节）。所以这一轮**可以**自己开一个隔离
  profile 走 FRESH setup（不带订阅）。网络随时会再变差：做不成时写明是哪一步做不成。
- **没有订阅就开不了闸。** `gate-open` 要求经配置的代理取到活的出口证据并通过出口
  策略（`crates/creance/src/gateopen.rs` 的 `gate_open_flow`）。所以闸开之后的行为
  ——材料推送、wire 探测、自愈、关闸切线——在实机上只能靠主会话交来的证据。
  **不要为了开闸去改出口策略或造一个假出口。**
- 主会话此刻也在用这台机器：它自己开着一个 8 GiB 的虚拟机做第 5 轮欠下的实机验证
  （`/tmp/creance-j1-1213`）。宿主内存 64 GiB，你最多再开一个（不超过 8 GiB）。

## 主会话交来的证据

在本机 `/tmp/creance-j1-1213/evidence/`（已脱敏，重启会丢）。**先判断这些证据能不能
支撑主会话的结论，再决定信多少。**

| 文件 | 内容 |
|---|---|
| `f146-watchdog.sh`、`f146-before.log`、`f146-after.log` | gate 的看门狗在真实客体上被拖住：修复前后的对照。**「before」那份里「stopped sh in guest」一列是主会话脚本自己的引号错误（一行 bash 报错），不是产品输出，请忽略那一列**；「after」那份里这一列才是计数 |
| `serve-smoke.sh`、`serve-smoke.log` | 工作台调客体命令在真实客体上的正常路径（检测、一次必然失败的安装） |
| `f149-probe.sh`、`f149-probe-old.sh`、`f149-probe-new.sh`、`f149-probe.log` | 新旧两个探测脚本按产品的方式送进真实客体：口令文件里多写一行、PATH 前面放假 `ip`/`curl`；通道自带 PATH 的实况 |
| `agent-path.log` | 客体里非交互、交互式、登录三种 shell 的 PATH；有没有 npm |
| `n7-stop.sh`、`n7-stop.log` | 环境已停机时 `creance stop` 的三轮实机结果 |
| `mutation-r5/SUMMARY-f146.txt`、`SUMMARY-r6.txt`、`runs5.sh`、`runs6.sh`、`under-alarm.sh` | 主会话自己的变异运行：gate 7 个、serve 4 个、首启日志 3 个、探测与审计 6 个 |
| `mutation-r5/ci-s4.log`、`ci-n7.log` | 主会话在本机跑的 `scripts/ci.sh` |
| `rebuild-redacted.log`、`rebuild-toolchain-firstboot.log`，以及之后以 `rebuild-`、`after-` 开头的文件 | 主会话正在重建隔离环境、补做实机验证，结果会陆续放进这个目录。读的时候看文件时间；没有的就是还没做 |

主会话自己认为**证据不足**的地方：

- F-146 在 gate 一侧，实机只覆盖了「推送被拖住时，关闸后照常切线」一条路径；租期到期、
  硬上限、熔断在被拖住时的路径只有单测。serve 一侧，实机只验了正常路径，「到点放弃」
  只有单测。
- gate 的变异里有两枚（「生产推送走带预算的调用」「兜底路径送对材料」）是被读源码的
  测试钉拦下的，不是行为测试。
- F-148 的新日志行在提交时只在单测里见过（真实的那段脚本，路径挪到临时目录）。
- F-149 的实机对照里，「PATH 上的假货」是把用户目录人为放到 PATH 最前面做的；真实
  通道的 PATH 不含用户目录，所以这条在真实通道上并不成立。

## 范围（按顺序做）

### A. 第 5 轮发现的修复：复核，并重做变异

1. **F-146，gate**（`1af67f8`，`crates/creance-gate/src/gate/core.rs` 的 `push_material`、
   `probe.rs` 的 `PUSH_BUDGET` 与 `GuestExec::push_material`）：
   - 看门狗线程上还有没有任何一处会等客体、等子进程、等锁；`lock_or_recover` 在锁被
     毒化之后交出的是什么。
   - 「同一时刻每种材料只送一份」（`push_inflight` 两个槽）：槽位会不会卡死（线程提前
     返回、`Weak` 升级失败、panic）；被放弃的推送之后槽位是否一定交回。
   - 标记文件只在 `push_material(...).is_ok() && still_owner()` 之后写：`is_ok()` 证明了
     什么、没证明什么（脚本跑完、退出码为 0，是否等于材料真的落到了客体里的文件上）；
     「旧一代守护进程不写标记」的判定有没有竞态。
   - 到点放弃之后客体里留下的是什么：还在跑的 `sh -s`、`systemctl --user` 调用；它们
     稍后跑完会不会把过期的材料写回去（关闸之后、或者地址和口令已经换了之后），
     写回去了之后靠什么纠正。**这一点主会话没有验证。**
   - 三处推送的节流（`gate_sync_ticks`、`wire_sync_ticks` 的 20 个 tick）在推送变成异步
     之后是否还成立。
2. **F-146，serve**（`422f2db`，`crates/creance/src/serve.rs` 的 `guest_exec`、
   `wait_bounded`、`drain`、`take`）：
   - 到点之后结束的是哪一层进程（`limactl`、ssh、客体里的那一条命令各自怎样）；客体里
     的命令会不会在调用方放弃之后继续跑，用户再点一次时两条命令并行。
   - 输出上限 64 KiB：超出的部分被丢掉之后，错误信息里给用户看的是哪一段。
   - 排空输出的线程与 300 毫秒的宽限：有没有留下僵尸进程或一直不退的线程。
   - 安装的预算是 15 分钟：一条卡住的安装命令能否让同一槽位（或并发的请求数）被占满。
3. **F-148**（`1cea492`，`crates/creance-vm/src/provision.rs`）：五条结果行现在取的是不是
   对应那一步的返回值；测试是不是真的把那段脚本跑了一遍；有没有别处的 `rc=$?` 仍然
   取的是清理动作的返回值。
4. **F-149**（`1ff2642`，`crates/creance-gate/src/gate/probe.rs` 的 `PROBE_SCRIPT`、
   `RESTART_SCRIPT`；`crates/creance-vm/src/toolchain.rs` 的 `TRUSTED_PATH_PREAMBLE`、
   `AUDIT`；`crates/creance/src/toolchain.rs` 的 `probe()`）：
   - 探测脚本本身：`$HOME` 取自哪里；`~/.creance-wire` 仍是会话用户可写的文件，改动它
     现在最多能让探测说什么（能不能说出 `route`）；`curl --config /dev/fd/3` 这种写法
     有没有别的输入来源；`ip`、`curl`、`pkill`、`systemctl` 的查找路径。
   - 修复脚本 `pkill -x -u "$(id -u)" creance-egress`：能被客体里的进程利用来结束别的
     进程，或者诱导 gate 反复执行它吗。
   - 供给脚本里写死 PATH 的那几段（`const` 字面量，靠测试钉与常量对齐）有没有漏掉的
     客体调用——特别是 `serve` 里走的那些（Agent 检测、安装、启动桌面、终端）：它们
     现在跑在通道给的 PATH 上，主会话认为这不是安全问题，请独立判断。
   - 工具链审计：第二次查找写死 `/usr/local/bin`，第一次是 `type`——固定 PATH 之后，
     会话用户还有没有办法让「缺」说成「不缺」，或者反过来。
5. **N7**（`a515daf`，`crates/creance-vm/src/vm.rs` 的 `stop_vm`、`instance_stopped`、
   `reports_stopped`）：`limactl list --json` 的输出形状如果变了（整段数组、日志行混入），
   判定倒向哪一边；除了 `Stopped` 之外的状态（正在停、启动到一半、损坏）走哪条路；
   返回 0 而不去停虚拟机，这个决定有没有被别的名字相近的实例骗过去的可能。

### B. 第 5 轮记了但没有立案的残留，只判断

- 浏览器的 AppArmor 配置加载失败时没有人知道（`apparmor_parser … || true`）。
- 同一个令牌在 serve 的整个生命期内不轮换（F-135 的另一半）。
- F-147（工具链记录没有读者）：主会话没有修，并进了 P1 的就绪判定。请判断在那之前，
  「界面显示环境已就绪、实际缺出口核心」对内部自用的业主有多大的误导。
- Agent 面板（新读出来的，见 `agent-path.log`）：检测用 `which`，而三种 shell 的 PATH
  都没有 `~/.local/bin`；客体里没有 npm，两条安装命令却依赖它。请独立判断。

### C. 不在本轮范围

- 桌面页最小样式（分支 `fix/desktop-page-layout`）和方向 B 并入默认
  （分支 `p1/fold-direction-b`）：都没有合入 main。
- 第 5 轮已经给过结论、这一轮没有再动的条目。

## 产出

- `harness/findings/NNN-<slug>.md`，从 150 起编号，同步 `INDEX.md`。
- `harness/state/STATE-r6.md`，以及给业主看的
  `harness/state/SUMMARY-2026-12-13-r6.md`：对「内部自用 / 同事试用 / 外部
  agent」三档分别给出放行、有条件放行或不放行，条件逐条列出；第 5 轮的
  F-146、F-147、F-148、F-149 与 N7，逐条标明复核结论（已修复且变异确认 / 已修复但
  证据不足 / 未修复 / 新发现），并回答主会话交来的证据够不够支撑它的结论。
- 证据放 `harness/tools/r23-delta-d85d6c0/evidence/`。
- **变异证据要能复核**：每个变异体的证据里写清注入了什么、红的是哪个（哪些）测试。
  第 5 轮的 `m1..m7` 日志里只有测试结果的尾部，没有测试名，这一轮请补齐。

## 诚实要求

- 不相信提交信息和主会话的「已验证」，逐条复现。
- 测试全绿不是没有漏洞；找不到也要留下检索记录。
- 没验证的写「未验证」，不写成「通过」；因为网络做不成的，写明是哪一步做不成。
- 没有订阅就开不了闸：凡是只能在开闸之后才看得到的行为，如实写「靠主会话的证据」。

## 隔离红线（同第 5 轮）

- **永不操作 `~/.creance`、`~/.claude-cage`、`~/.lima`**，不停、不删任何不是你创建的实例
  或 launchd 服务。
- 每条 `creance` 命令都带 `CREANCE_CONFIG=/tmp/creance-audit-<slug>/config.json`，禁止裸调。
- 需要真实 guest 时最多同时跑一个 VM（不超过 8 GiB）；用完 `creance stop`，经该 profile
  的 Lima home 执行 `limactl delete`，再删目录。
- 本机没有可供自动化使用的订阅。
- 主会话的隔离环境在 `/tmp/creance-j1-1213`（Lima 实例名以 `creance-j1` 开头），此刻
  **正在运行**，不要碰；只读它 `evidence/` 下的文件。
