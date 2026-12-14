# 夜审任务书：第 13 轮（2026-12-15）

给执行审计的会话。先读 `harness/OPERATOR-PROMPT.md`（协议全文照旧：仓库只读、工具只进
`harness/tools/`、发现只记录不修复、实机复验走 FRESH setup、诚实），再按本文的范围和
环境执行。两者冲突时以本文为准。

## 钉住的提交

`6cea56c`（main）。审计对象是第 12 轮（钉在 `30ae400`）之后进 main 的三个提交：

| 提交 | 内容 |
|---|---|
| `564bac4` | 第 12 轮的后续。**F-183**：`GET /api/status` 的 `security` 从整份报告换成 `SecurityCheckBrief`（是否通过、计数、时间、每一项的 id、层、结果；没有 detail）。**生命周期请求的接缝**（第 12 轮的伴生事实②，按 A.1 的建议）：`/api/setup`、`/api/up`、`/api/stop`、`/api/security-check` 的第一件事都是 `lifecycle_begin`（拿 `lifecycle_lock`、`lifecycle_wait`、在锁里开始）；停止多了一个 `stop_state`，在自己的请求里运行期间记为进行中，第二个停止挂到它上面（202），这期间的重建、启动、检查一律 409；停止的收尾抽成 `run_stop`，panic 被接住。**不动安全核心**：serve 一层（`crates/creance/src/serve.rs`）、API 类型（`api.rs`）、`readiness.rs` 的一个测试、`ui/src/api/types.gen.ts` |
| `6d96e23` | P1 的终端 resize 控制帧（**不是夜审的后续，是 P1 的头一批**）。终端通道（`crates/creance/src/term.rs`）认一个 Text 控制帧 `{"creance":"resize","cols":C,"rows":R}`；ssh 改为跑在宿主侧的一个伪终端上（新模块 `crates/creance-vm/src/pty.rs`，是工作区里第二处 `unsafe` 的集中地，第一处是 gate）。界面还没有接（`TerminalPane` 是下一步） |
| `31d6a7a` | 只动测试：gate 的两条测试抢在自己的证据前面（一条读已经被别的线程回收的子进程句柄，一条在桥被丢弃之前取计数），改成等证据本身 |

行号以 `6cea56c` 为准，引用前核对符号。它之后 main 上只有文档提交（不含 `harness/`）。

工作位置：worktree `../creance-audit`，分支 `audit/2026-12-15-r13`（从第 12 轮的分支
`audit/2026-12-15-r12` 开出，合入 main）。只提交 `harness/` 下的文件。findings 从 **184** 起。

## 主会话在做什么

主会话合入这一批之后，回到 P1：先出工作台界面的设计稿和截图给业主看（**不写生产组件**，业主看过
之前只有设计稿）。那在**另一个工作树**（`/Users/shenyiyu/Documents/devin/creance`）的短期分支上，
不进 main，要等本轮报告之后才合入、才轮到下一轮审。**不要读那个工作树，它不是审计对象。**
`main` 和钉住的提交在你报告之前不会再变。这台机器上会有一份 cargo 构建在跑；你的构建变慢、
或者出现时间敏感的偶发失败时，重跑一次再下结论，并在证据里注明。

## 环境事实（本机 macOS）

- macOS 27.2.1 arm64，**只有 macOS 实机**；Linux 运行时只做静态审查，结论里标「未实机验证」。
  Lima 2.3.0，OpenSSH 10.5。
- Homebrew cargo 1.100.1，没有 rustup，没有 cargo-semver-checks（`scripts/ci.sh` 的这两步
  会跳过）。`ui/node_modules` 若落后于锁文件，先 `npm ci`。
- 网络：git 和 crates.io 时通时断，先走代理 `https_proxy=http://127.0.0.1:7897
  http_proxy=http://127.0.0.1:7897`（端口以 `scutil --proxy` 为准）。可以试自己开一个隔离
  profile 走 FRESH setup（不带订阅）；网络随时会变差，做不成时写明是哪一步做不成。
- 基线：`sh scripts/ci.sh` 在这一批上 macOS 绿（日志在本机
  `/tmp/creance-j1-1213/evidence/ci-r22.log`：Rust 463、界面 77）。**托管 CI（Linux）还没有跑过
  `353525a` 之后的十二个代码提交**，推送要等业主发话。
- **没有订阅就开不了闸。** 闸开之后的行为在实机上只能靠主会话交来的证据。**不要为了开闸去改
  出口策略或造一个假出口。**
- **`creance up` 不开闸。** 它拉起一个脱离终端的 gate 守护进程（闸关着）。开闸是三步：
  `proxy-start` → `serve` → `gate-open`。`/api/status` 的 `gate.state` 才是闸的状态。
- **数 gate 守护进程不要用 `pgrep -f`**；按可执行文件数：
  `ps -axo pid=,ppid=,command= | awk '$4 == "gate-daemon" && $3 ~ /creance/'`。
- **做新旧对照**：换一个二进制之前先 `gate-close`，并等到上面这条命令为空。随附的代理核心
  按可执行文件所在目录找，要对照的副本放进 `target/release/`。对照用的二进制：
  `creance-p1r3`（`6d96e23` 的代码，即这一批 F-183 修复之前）、`creance-n13`（`564bac4`，最终版）。
  两者只差 `564bac4` 一个提交。
- **serve 的三个生命周期臂（`/api/setup`、`/api/up`、`/api/stop`）调用的是全局配置路径上的
  真实命令**（`CREANCE_CONFIG`，没设就是 `~/.creance`）。单元测试越过它们的守门就会碰到真实
  的环境，所以主会话没有让任何测试走到它们的第一行之后（见范围 B.6）。你自己做实验时也一样：
  每条命令都带隔离的 `CREANCE_CONFIG`，并且**不要在审计 worktree 里调用 `/api/setup`**。
  `/api/stop` 在这一批上是真的会停掉环境（实机 30 秒）；要试它，用你自己刚建的 profile。
- **实机探测脚本自己出过两次错**（都在 `n13-*` 那几份日志里留了痕，见证据表）：清理步骤挪到
  日志分组外面之后端口变量没有跟着挪（`set -u` 下脚本在收尾处退出，两个 serve 进程留在那儿，
  后来按 pid 杀掉）；收尾那一段用 `>` 覆盖了前面的日志。你写探测脚本时避开这两个坑：分组里
  定义的变量外面看不到；追加用 `>>`。
- **共享的测试 profile 会串**：`serve.rs` 的测试共用 `test_ctx()` 的一个 profile 目录，一个测试
  往里写报告、另一个测试同时在跑真实检查时，报告会在「写」和「读」之间被换掉（主会话撞到过
  一次，4 次里 1 次）。要写 profile 的测试现在用自己的目录（`own_ctx`）。
- **终端通道**：`GET /api/term?token=…&agent=terminal&cols=C&rows=R` 升级成 WebSocket；输入永远
  是 Binary 帧，控制帧是 Text 帧（`{"creance":"output-ack",…}` 和这一批的
  `{"creance":"resize",…}`）。ssh 以 `-tt` 跑在宿主侧的伪终端上，伪终端的从端带着一台普通终端的
  设置（ssh 把它原样交给客体）。**ssh 的逃逸字符在这条通道里一直是生效的**（`-tt` 让 ssh 认为
  自己有终端；不是伪终端带来的）：行首输入 `~.` 会结束会话，`~^Z` 会把 ssh 挂起到关页签为止。
  在 ssh 连上之前的那一瞬敲的键，遇到的是还没切成 raw 的终端。
- **客体里的进程够不着宿主回环上的端口**（主会话量的，`loop-creance-n13.log`；范围：一个端口、
  vz 后端、闸关和闸开两种状态、macOS）。所以「先 `GET /` 拿令牌再读报告」只是宿主本机进程的事。
- **wire 的反向隧道是宿主上的一个 ssh 进程**，命令行带 `-N` 和 `-R <端口>:127.0.0.1:<端口>`，
  端口读隔离环境里的 `.wire-synced`（`PORT=…`，不是机密）。
- **客体的出口核心是系统单元** `/etc/systemd/system/creance-egress.service`（以会话用户运行，
  `Restart=always`、`RestartSec=5`）。探针和会话用户同一个 uid：短的那一步带 `-m 5`，复核形态
  长的那一步带 `-m 20`。
- **被 SIGSTOP 的进程在两个系统上不一样**：这台 Mac 上 SIGTERM 照样能杀死它；客体的 Linux 上
  SIGTERM 会一直挂着，直到 SIGCONT。
- **`/bin/sh` 是 bash 3.2**：双引号里的 `$(...)` 内再写 `\$` 会被它读错。**别拿 `SECONDS`
  当变量名**。`cat -A` 没有，用 `cat -vet`。
- **macOS 的伪终端**：主端在从端没被打开过之前拒绝 `TIOCSWINSZ`（ENOTTY）；没有描述符握着从端的
  时候设的尺寸，之后读回来是 0×0。所以尺寸是在 `spawn` 里、从端的描述符还握着的时候设的。
- **日志里的采样行**：行尾的闸状态在采完之后才取，晚几秒到八秒。
- **测试里留在那儿的替身会占住测试进程的输出管道**：替身放在 kill-on-drop 的护栏后面；测试的
  输出先落文件再 grep。
- 主会话的隔离环境 `/tmp/creance-j1-1213` 带着订阅，**已停机，不要碰**；只读它 `evidence/` 下的
  文件。宿主内存 64 GiB，你最多开一个 VM（不超过 8 GiB）。

## 主会话交来的证据

在本机 `/tmp/creance-j1-1213/evidence/`（已脱敏，重启会丢）。**先判断这些证据能不能支撑
主会话的结论，再决定信多少。** 每份都附了产生它的脚本。日志里只有代码、计数、探针的 id 和产品
自己的话，没有来源名、节点名、地址和令牌。

| 文件 | 内容 |
|---|---|
| `n13.sh`，`n13.py`，`n13-old.log`、`n13-new.log` | **F-183 和停止的记号在实机上做了，新旧各一遍**（`n13-old` 是 `creance-p1r3`，即修复之前；`n13-new` 是 `creance-n13`）。A 段不需要机器：在一个只属于这次探测的 profile 里放一份 0600 的假报告（三类 detail 各一，都是编的），看免令牌的状态里有没有报告的文字、报告接口不带令牌和带令牌各回什么。B 段在 scratch 环境上：检查在跑时发停止；停止进行中（请求发出后 0.1 秒）发检查，新版另发启动和第二个停止；停止之后看报告变成什么样。**`/api/setup` 没有在实机上点**（会重建环境，scratch 里有业主的真实订阅）。脚本出错的那几遍也留着：`n13-old-first.log`、`n13-old-second.log`（读数和最终的一致）、`n13-new-refused.log`（新版没绑上端口）、`n13-old-tailonly.log`、`n13-new-tailonly.log`（日志被收尾覆盖） |
| `loop.sh`，`loop-creance-n13.log` | 客体到宿主回环：宿主只绑 127.0.0.1 起一个监听，客体里经网关地址和 `host.lima.internal` 各发请求，闸关、闸开、再关。三种状态都是超时；监听只收到宿主自己的那次对照请求 |
| `mutation-r19/` | **21 个变异体，全部红在点名的测试上（`a6` 的第一版写坏了、编译不过，修正后重跑才红）**。`SUMMARY-r19.txt` 是汇总，`r19-*.out` 是每个变体的原始输出。变异是精确字面量、每个必须恰好匹配一次；只有红在点名的测试上才算数。摘要里写明了两处**没有**变异体的地方（见范围 B.6） |
| `ci-r22.log` | 这一批的门禁：Rust 463、界面 77，`OK` |
| `p1r3.sh`，`p1r3.py`，`p1r3-p1r3.log`、`p1r3-old.log` | **终端的 resize 在实机上做了，新旧各一遍**（`p1r3-p1r3` 是 `6d96e23`，`p1r3-old` 是它之前的 `a07aa24`）。一个只靠标准库的 WebSocket 小客户端，像 xterm.js 那样驱动 `/api/term`：客体里 `stty size` 和 `tput` 在每一帧之前之后各是多少、出界的帧、交互式 `top` 在 resize 之后的 0.6 秒里重不重画、ssh 的逃逸字符、Claude Code 起来之后 resize 五秒里有没有重画；通道关掉之后宿主上有没有留下 ssh |
| `mutation-r18/` | resize 那批的 15 个变异体，全部红在点名的测试上（`SUMMARY-r18.txt`） |
| `ci-r20.log`，`ci-r21.log` | resize 那批的门禁。`r20` **红**：gate 的两条测试抢在自己的证据前面（和这一批无关的两条老测试，负载高的时候偶发；`31d6a7a` 修的就是它们）；`r21` 绿（Rust 459、界面 77） |
| 二进制 | `target/release/creance-p1r3`、`target/release/creance-n13`（见上） |

## 范围

### A. F-183 的修复够不够（`serve.rs` 的 `status_json`、`api.rs` 的 `SecurityCheckBrief`）

1. **报告的文字还有没有第三个免令牌的读口。** 这一批摘的是 `status_json.security`；上一批关门的是
   `GET /api/security-check`。请把所有读 `load_report`、构造 `SecurityCheckReport`、把它的内容
   写进任何响应、事件、日志或stderr 的地方都找一遍：`/api/events` 的 value、`readiness` 里的
   detail、`GET /api/doctor`、`/api/setup-progress`、终端通道的输出（安全检查在 serve 里跑的时候
   它的 stdout 去哪儿）、CLI 的 `escape-test` 输出。
2. **摘要里的 id 和层能不能被客体写入文字。** 主会话的判断：宿主侧探针的 id 和层是常量；客体回答
   的行由 `escape::collect_guest_probe_items` 过滤，不认识的 id 进冲突、不进报告；冲突和「无法运行
   guest 内探针」落进一个固定 id 的项的 **detail**。所以客体写得出的文字只在 detail 里。请核对这个
   判断，尤其是 `transport_escape_item` 的 id 和层。
3. **`GET /` 免令牌而页面 meta 里是活令牌**（第 12 轮的伴生事实①，这一批**没有**收，记成了给业主
   的 D12）。主会话量到客体够不着宿主回环，所以把它定性为「宿主本机的其他 uid」。这个定性站不站得住？
   威胁模型「明确不防的」一表里只写了「以业主 uid 运行的恶意进程」。如果你认为它应该是发现而不是
   决定，请立案。
4. **`/api/status` 其余字段的信息面**（第 12 轮说没有逐项过）：`exit`（出口证据）、`gate.reason`、
   `wire.detail`、`config_error`、`environment`、`runtime`。哪些会让本机的另一个进程知道业主不想让
   它知道的事？这一轮可以只定性，不必实测。

### B. 生命周期请求的接缝（`serve.rs` 的 `lifecycle_begin`、`Lifecycle::waits_for`、`run_stop`）

1. **16 格话**：`Lifecycle::waits_for` 里每一对「谁在问、谁在进行中」的话和次序；两样同时在的时候
   先叫到排在前面的那一样。有没有哪一对该等而没等，或者话把业主引向错的动作（文案术语表的口径）。
2. **停止的记号**：`lifecycle_begin` 在锁里 `begin_job(&ctx.stop_state)`，锁放开之后 `run_stop` 才
   跑真正的停止。锁放开到 `run_stop` 开始之间有没有窗？`run_stop` 里 `catch_unwind` 的范围够不够
   （`cli_json` 之外还有没有会 panic 的地方）？停止的请求线程在客户端断开时会怎样（`handle()` 是
   否把 `route` 跑完）？进程退出时正在进行的停止呢？
3. **第二个停止挂到进行中的那次上**（202、`already_running: true`、同一个 run_id）：挂上的客户端
   能不能知道那次停止什么时候结束（事件里有 run_id）？这个契约对不对，还是应该回 409？目前没有任何
   界面调用 `/api/stop`。
4. **检查排在停止之后**：停止结束之后才来的检查，探针够不到客体，报告如实写「环境未运行，guest
   内探针未执行」、`passed: false`。这是旧行为，主会话认为如实；请判断它会不会把盾牌带成红的、
   而业主没有办法从界面看出来「这是一次对着停掉的环境跑的检查」（报告上没有「环境后来变过」的标记）。
5. **变异 `r19` 的 l1 到 l19**：请在干净的 `6cea56c` 上独立重做其中至少五个（l1 丢锁、l2 问了
   照做、l9 停止不标、l11 不结束运行、l4 检查不等停止），加上你认为主会话没想到的形状。
6. **测试的盲区**：主会话自己写明了两处没有变异体的地方——`/api/stop` 分支里接缝之后的真实工作
   （没有单元测试能不跑真实命令就走到那里，只有源码钉的「真实工作在接缝的三种答复之后」和实机
   上那次停止真的停了环境），以及 `/api/setup`、`/api/up` 两个分支的接线（只有源码钉）。请判断
   源码钉按字面切源码这个弱点（第 12 轮 A.1 的第 2 点）现在还剩多少；有没有比注入假命令更便宜的
   办法把这两处也变成行为钉。
7. **命令行和 serve 之间没有互斥**（旧行为）：`creance up`、`setup`、`stop`、`escape-test` 同时
   跑的时候，serve 的记号看不见它们。只定性。

### C. P1 的终端 resize（`term.rs`、`creance-vm/src/pty.rs`；不是安全核心，但是新的宿主侧表面）

1. **边界**：`parse_resize` 的上下限（列 1–500、行 1–200）和握手里 `serve.rs` 的 `num(…)` 是否同
   一套数；出界的帧、负数、小数、字符串、超大 JSON；握手里出界的值。
2. **洪泛**：一个页面每秒发几千个 resize 帧，每个帧一次 `TIOCSWINSZ` 加一次 `SIGWINCH`。ssh 和客体
   受不受得住？通道里有没有节流？这是不是只影响它自己那条会话？
3. **伪终端模块的 `unsafe`**：`posix_openpt`、`grantpt`、`unlockpt`、`ptsname`（全局锁护着它的
   缓冲区）、`fcntl` 的 FD_CLOEXEC、`tcsetattr`、`kill`。每一条的不变式是什么、有没有被违反的路。
   `Pty::open` 失败的时候描述符会不会漏。
4. **父进程在 spawn 之后不保留从端的描述符**（ssh 退出时读它的线程才到头）；`Stdio::from(OwnedFd)`
   留在 `Command` 里这件事是怎么处理的；`try_clone` 出来的主端在泵线程里的生命周期。
5. **伪终端的设置**：`plain_terminal` 钉了波特率、`ixany`、`imaxbel`、`echok` 四项（macOS 和 Linux
   的默认值不一样的四处），其余沿用宿主的默认值。ssh 把宿主终端的设置原样交给客体——宿主默认值
   里有没有不该带进客体的？
6. **逃逸字符和连接窗口**（主会话记下的两件事，没有动）：行首 `~.` 结束会话、`~^Z` 挂起 ssh 到关
   页签；ssh 连上之前敲的键遇到的是还没 raw 的终端。做成界面之后这两件各会表现成什么？要不要在
   服务端处理（比如自己认逃逸序列、或连接窗口里丢掉输入）？
7. **会话的收尾**：`session()` 在流断了或伪终端读错了时杀 ssh；`KillOnDrop`；泵线程 join。有没有
   留下 ssh 或伪终端的路。

### D. 第 12 轮想验证而没有验证的，照旧挂着

FRESH setup 的实机一轮；F-179 的「探针挂死→Unknown 压制点名」（要开闸）；到点放弃的推送之后客体
脚本把过期材料写回；闸开着但隧道拉不起来；12-14 断网的原因；客体 sshd 没有 `ClientAliveInterval`；
F-146 租期、硬上限、熔断被拖住的路径；F-152 预算值；AppArmor 加载失败无人知；serve 的令牌整个
生命期不轮换；`/api/proxy/remove` 的 `running()` 快照在库锁之前；托管 CI（Linux）。哪一件这一轮
能做就做，做不成照旧写明。

## 要回答的问题（写进总结）

1. A.1：接缝这样开，第 12 轮说的「源码钉按字面切源码」的弱点还剩多少？`/api/setup`、`/api/up`
   两个分支的接线只有源码钉，够不够？
2. A.2：摘要里保留每一项的 id、层、结果（去掉 detail），还是整个 `security` 字段都摘掉更好？
   界面现在没有读者；盾牌只读「过没过」和「什么时候」。
3. A.3：D12 的定性（宿主本机的其他 uid，不是客体）站不站得住？
4. B.3：第二个停止回 202 挂接，还是回 409？
5. 对 D11 的意见（照旧）。
6. 三档判词照旧：内部自用、同事试用、外部 agent。

## 交付

照协议：findings 从 **184** 起，写进 `harness/findings/`；总结写 `harness/state/SUMMARY-2026-12-15-r13.md`
和本轮的 `STATE`；工具和证据放 `harness/tools/r30-delta-<钉住的提交的前七位>/`。总结里照旧要有
「三档判词」「逐条复核」「主会话证据够不够」「想验证而没有验证的诚实清单」。**发现只记录不修复。**
在审计分支上提交，不推送。
