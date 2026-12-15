# 夜审任务书：第 14 轮（2026-12-15）

给执行审计的会话。先读 `harness/OPERATOR-PROMPT.md`（协议全文照旧：仓库只读、工具只进
`harness/tools/`、发现只记录不修复、实机复验走 FRESH setup、诚实），再按本文的范围和
环境执行。两者冲突时以本文为准。

## 钉住的提交

`2531c6a`（main）。审计对象是第 13 轮（钉在 `6cea56c`）之后进 main 的提交：

| 提交 | 内容 |
|---|---|
| `6750b66` | 第 13 轮的后续，三条 S5。**F-184**：每个「已开始或已挂接」的应答由同一个 `accepted(run_id, already_running)` 生成；`/api/stop` 的四种答复收成 `stop_arm(ctx, stop)`，真实停止是参数。**F-185**：`Pty::resize` 折叠 resize 帧——同尺寸不动，挨得比 `RESIZE_MIN_INTERVAL`（50 毫秒）近的并成最后一帧，由一个线程在间隔之后落上去；线程对窗口状态只有 `Weak`。**F-186**：模块自己开的从端描述符都带 `O_CLOEXEC`；`term.rs` 的 `session()` 以 `KillOnDrop` 握着 ssh，流量由 `CloseOnDrop` 关。**不动安全核心**：`crates/creance-vm/src/pty.rs`（宿主侧伪终端，工作区里第二处 `unsafe` 的集中地）、`crates/creance/src/term.rs`、`serve.rs` |
| `e22b705`、`d89f850` | 只动测试（`pty.rs` 的 `#[cfg(test)]`）：折叠的边界用例；两条测试原先抢在自己的证据前面，改成按终端自己的计数读 |
| `2fbd67a`、`daeddc3`（合并提交 `9696856`、`2531c6a`） | 只动测试，是推送之后修托管 CI 的那两批（CHANGELOG「托管 CI」）。和审计有关的四处：**① 只在 Linux 上编译的那条全 crate 源码钉子**（`qemu/mod.rs` 的 `mark_provisioned_is_called_only_from_the_cli_crate`）加了一行 `"pty.rs" => (19, 1)`（18 处 `unsafe` 加模块顶上的 allow 行，1 处 `zeroed`）——请重数；**② `vm.rs` 里夹在生产代码中间的测试模块**并进了文件末尾那一个（那条钉子要求每个文件至多一个 `#[cfg(test)]`）；**③ gate 的 `on_vsock_the_paths_repair_drops_the_bridge_and_sends_the_material_again`** 现在只在非 Linux 的平台上跑（vsock 的替身桥只有桩才允许那样构造）——Linux 上那一形态的派发没有测试；**④ `pty.rs` 的一条测试**用 `F_DUPFD_CLOEXEC` 留主端的副本（原先 `dup` 出来的副本被并发的替身进程继承了） |

行号以 `2531c6a` 为准，引用前核对符号。它之后 main 上只有文档提交。

工作位置：worktree `../creance-audit`，分支 `audit/2026-12-15-r14`（从第 13 轮的分支
`audit/2026-12-15-r13` 开出，合入 main）。只提交 `harness/` 下的文件。findings 从 **187** 起。

## 主会话在做什么

主会话已经交接（`docs/HANDOFF-2026-12-15.md`），这一轮不在机器上跑构建。下一个主会话回到
P1：工作台界面在**另一个工作树**（`/Users/shenyiyu/Documents/devin/creance`）的短期分支
`p1/workbench-shell` 上，不进 main，要等本轮报告之后才合入、才轮到下一轮审。**不要读那个工作树，
它不是审计对象。** `main` 和钉住的提交在你报告之前不会再变。如果你看到机器上有 cargo 在跑，
那是别的会话：你的构建变慢、或者出现时间敏感的偶发失败时，重跑一次再下结论，并在证据里注明。

## 环境事实（本机 macOS）

- macOS 27.2.1 arm64，**只有 macOS 实机**；Linux 运行时只做静态审查，结论里标「未实机验证」。
  Lima 2.3.0，OpenSSH 10.5。
- Homebrew cargo 1.100.1，没有 rustup，没有 cargo-semver-checks（`scripts/ci.sh` 的这两步
  会跳过）。`ui/node_modules` 若落后于锁文件，先 `npm ci`。
- 网络：git 和 crates.io 时通时断，先走代理 `https_proxy=http://127.0.0.1:7897
  http_proxy=http://127.0.0.1:7897`（端口以 `scutil --proxy` 为准）。可以试自己开一个隔离
  profile 走 FRESH setup（不带订阅）；网络随时会变差，做不成时写明是哪一步做不成。
- 基线：`sh scripts/ci.sh` 在这一批上 macOS 绿（日志在本机
  `/tmp/creance-j1-1213/evidence/ci-r24.log`：Rust 470、界面 77）。**托管 CI 在 `2531c6a` 上两个作业
  都绿（运行 `49438338029`）**；在那之前它从 12-14 起一直是红的（七处，全在测试一侧，见 CHANGELOG
  「托管 CI」）。你在自己的环境里跑不了 Linux 的测试，但那条只在 Linux 上编译的源码钉子有一面镜子
  在本机 `/tmp/creance-n10/qemu-pin-sim.py`（照抄它的逻辑，可以在 Mac 上跑）。
- **没有订阅就开不了闸。** 闸开之后的行为在实机上只能靠主会话交来的证据。**不要为了开闸去改
  出口策略或造一个假出口。**
- **`creance up` 不开闸。** 它拉起一个脱离终端的 gate 守护进程（闸关着）。开闸是三步：
  `proxy-start` → `serve` → `gate-open`。`/api/status` 的 `gate.state` 才是闸的状态。
- **数 gate 守护进程不要用 `pgrep -f`**；按可执行文件数：
  `ps -axo pid=,ppid=,command= | awk '$4 == "gate-daemon" && $3 ~ /creance/'`。
- **做新旧对照**：换一个二进制之前先 `gate-close`，并等到上面这条命令为空。随附的代理核心
  按可执行文件所在目录找，要对照的副本放进 `target/release/`。对照用的二进制：
  `creance-p1r3`（`6d96e23` 的代码：有 resize 帧，没有折叠，没有 `O_CLOEXEC`）、`creance-n13`
  （`564bac4`）、`creance-n14`（这一批，最终版）。`creance-p1r3` 和 `creance-n14` 在终端通道上
  只差这一批。
- **serve 的三个生命周期臂（`/api/setup`、`/api/up`、`/api/stop`）调用的是全局配置路径上的
  真实命令**（`CREANCE_CONFIG`，没设就是 `~/.creance`）。`/api/stop` 这一批和上一批一样，在
  请求里真跑停止。你自己做实验时每条命令都带隔离的 `CREANCE_CONFIG`，**不要在审计 worktree 里
  调用 `/api/setup`**。
- **共享的测试 profile 会串**：要写 profile 的测试用自己的目录（`own_ctx`）。
- **终端通道**：`GET /api/term?token=…&agent=terminal&cols=C&rows=R` 升级成 WebSocket；输入永远
  是 Binary 帧，控制帧是 Text 帧（`{"creance":"output-ack",…}` 和 `{"creance":"resize",…}`）。
  ssh 以 `-tt` 跑在宿主侧的伪终端上。**ssh 的逃逸字符在这条通道里一直是生效的**：行首输入 `~.`
  会结束会话，`~^Z` 会把 ssh 挂起到关页签为止。一个只靠标准库的 WebSocket 小客户端在
  `evidence/n14.py`（`Terminal` 类），可以照抄。
- **ssh（OpenSSH 10.5）自己的描述符表**（主会话量的，`n14-ssh-fds.log`）：给它 `0`、`1` 是从端、
  `2` 是 `/dev/null`，它持有的是 `0:从端 1:/dev/null 2:/dev/null 3:socket 4:从端 5:从端
  6:/dev/null`；多给它一个从端描述符，这张表也不变。
- **看子进程拿着哪些描述符，别用 `ls /dev/fd`**：`ls` 自己会开两个描述符、把它们一并列出来。
  用 shell 自己的内建命令按名字问：`exec 9>/dev/null; for n in 3 4 …; do [ -e /dev/fd/$n ] && echo
  held $n; done`（自报一个已知握着的，证明探针看得见）。看别的进程用 `lsof -a -p <pid> -F ftn`。
- **测试别抢在自己的证据前面**：等替身回话的工夫（几十毫秒）可能正好把 50 毫秒的间隔耗掉，
  「本该欠着的帧」已经落出去了。按被测对象自己的计数读，不按替身的回话推时间。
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
- **macOS 的伪终端**：主端在从端没被打开过之前拒绝 `TIOCSWINSZ`（ENOTTY）；没有描述符握着从端
  时候设的尺寸，之后读回来是 0×0。所以尺寸是在 `spawn` 里、从端的描述符还握着的时候设的。
- **日志里的采样行**：行尾的闸状态在采完之后才取，晚几秒到八秒。
- **测试里留在那儿的替身会占住测试进程的输出管道**：替身放在 kill-on-drop 的护栏后面；测试的
  输出先落文件再 grep。
- 主会话的隔离环境 `/tmp/creance-j1-1213` 带着订阅，**已停机，不要碰**；只读它 `evidence/` 下的
  文件。宿主内存 64 GiB，你最多开一个 VM（不超过 8 GiB）。

## 主会话交来的证据

在本机 `/tmp/creance-j1-1213/evidence/`（已脱敏，重启会丢）。**先判断这些证据能不能支撑
主会话的结论，再决定信多少。** 每份都附了产生它的脚本。日志里只有代码、计数、尺寸和运行编号，
没有来源名、节点名、地址和令牌。

| 文件 | 内容 |
|---|---|
| `n14.sh`，`n14.py`，`n14-old.log`、`n14-new.log` | **洪泛在实机上做了，新旧各一遍**（`n14-old` 是 `creance-p1r3`，`n14-new` 是 `creance-n14`）。像 xterm.js 那样开终端通道，客体 shell 里数自己被告知了多少次窗口变化，然后 2.2 秒里发 301 个 resize 帧：**270 次对 41 次**，通道回给页面的输出 269 帧 25017 字节对 40 帧 3720 字节；两版最后的尺寸都是 41 137、终端照常应答、之后单发的一帧立刻落地。同一个脚本还按旧办法数了 ssh 在从端上的描述符（两版都是 `0,4,5`——这个读数**没有**支撑主会话原来的预期，见下面两份） |
| `n14.py` 的 `fds` 段，`n14-oldF.log`、`n14-newF.log` | ssh 的描述符表逐个列出，类型和类别，不带路径。两版一模一样：`0:从端 1:/dev/null 2:/dev/null 3:socket 4:从端 5:从端 6:/dev/null`；ssh 下面没有子进程 |
| `n14-ssh-fds.py`，`n14-ssh-fds.log` | **追下去**：从工作台的 ssh 那里取到命令行（不打印），手工在一个只给 `0`、`1` 的伪终端上跑同一条命令——同样的表；多塞一个从端描述符再跑——表还是不变。所以 `4`、`5` 是 ssh 自己拷的 |
| `n14-newB.log` | **F-184 在实机上**：第一个停止发出 3 秒后发第二个，202、`already_running: true`、带运行编号；第一个 6.2 秒后 200；`/api/events` 里那次停止的事件是同一个编号、`ok: true` |
| `mutation-r20/` | **20 个变异体，全部红在点名的测试上**（`SUMMARY-r20.txt` 是汇总，`r20-*.out` 是原始输出）。第一轮里 `p1`（去掉同尺寸判断）活着——是测试抢在自己的证据前面，改测试之后重跑才红。变异是精确字面量、每个必须恰好匹配一次。摘要里写明了两处**没有**变异体的地方（见范围 C.1、C.4） |
| `ci-r23.log`，`ci-r24.log` | 这一批的门禁：`r23` 在 `6750b66` 上（Rust 469、界面 77），`r24` 在合入之前的分支末尾（Rust 470、界面 77），都是 `OK` |
| `ci-r25.log`，`ci-r26.log` | 托管 CI 那两批（只动测试）合入前的门禁：Rust 470、界面 77，都是 `OK` |
| `n13.sh`，`n13.py`，`n13-old.log`、`n13-new.log`，`loop.sh`，`loop-creance-n13.log`，`mutation-r19/`，`ci-r22.log` | 上一批（`564bac4`）的证据，第 13 轮已经核过，照旧留着 |
| `p1r3.sh`，`p1r3.py`，`p1r3-p1r3.log`、`p1r3-old.log`，`mutation-r18/` | resize 那批（`6d96e23`）的证据 |
| 二进制 | `target/release/creance-p1r3`、`creance-n13`、`creance-n14`（见上） |

## 范围

### A. F-184 的修复够不够（`serve.rs` 的 `accepted`、`stop_arm`）

1. **应答体现在是不是全有行为钉。** 四个臂（`/api/setup`、`/api/up`、`/api/stop`、
   `/api/security-check`）的 202 都走 `accepted()`；`stop_arm` 的三条路各有替身测试。**剩下的源码
   钉**：setup/up/check 三个臂在接缝之后的真实工作（开线程、调 `cmd_setup`、`cmd_up`、
   `run_security_check`）仍然只有文本钉——主会话没把它们也做成闭包参数，因为它们开的是线程、结果
   不经过请求。请造变异判断这个盲区里有没有「应答错了、线程没开、或者开了两个，而测试全绿」的形状。
2. **`/api/events` 免令牌而带 `run_id`**：本机任意进程由此知道什么时候有一次停止或检查在跑，以及
   它的编号。信息面够不够小？
3. **两个界面同时点停止**：挂接的应答把进行中那次停止的 `run_id` 给了第二个请求者。将来界面接
   `/api/stop` 时该盯事件还是盯请求的返回？

### B. resize 的折叠（`crates/creance-vm/src/pty.rs` 的 `resize`、`apply`、`drain`；`term.rs` 的 `control`）

1. **每条分支推一遍**：`just_now`（距上次落地不到间隔）和 `draining`（已有线程在等）两个条件的
   四种组合，有没有永远推迟、或者一次都不落地的路？会话刚开始的头 50 毫秒里来的帧都被推迟，对不对？
2. **欠着的尺寸在会话结束时作废**：线程持有的是 `Weak<Mutex<Window>>`，最后一个 `Pty` 句柄放开之后
   `upgrade()` 失败、线程直接退出。请核对：（a）句柄的数目——`session()` 的 `pty` 和泵线程的
   `reader`（`try_clone` 出来的）；（b）有没有哪条路让线程在主端已经关了之后还去按路径 `open`
   从端（设备号此时可能已经归了别人）；（c）测试
   `a_size_owed_when_the_terminal_is_let_go_of_is_not_given_afterwards` 用主端描述符的一份拷贝把
   设备留在原地——这个替身是否忠实。
3. **晚到的信号**：间隔之后线程 `kill(pid, SIGWINCH)`，`pid` 是帧带来的 ssh 的 pid。会话结束、
   pid 被回收再分配给别的进程的窗口有多大（macOS 的 pid 顺序分配、到 99999 回绕）？值得防吗？
4. **`apply` 只在落到终端之后记账**，没落到的下一次同样的尺寸会再试。`set_size` 每次按路径
   `open` 从端、`TIOCSWINSZ`、close。Linux 上主端关掉之后 pts 节点会消失——同一份代码在 Linux
   上有没有不同的失败形状？（静态审查，标「未实机验证」。）
5. **线程开不出来的时候**（`std::thread::Builder::spawn` 返回 `Err`）：尺寸立刻落出去。这条分支
   没有测试（没法让线程创建确定地失败）。请判断它对不对。
6. **不变式**：两次落地之间至少 50 毫秒；最后一帧总会落地。请在干净树上独立复核，或者给出反例。
   主会话的实机读数是每秒 20 次上下（2.2 秒 301 帧 → 41 次）。

### C. 子进程的描述符和会话的护栏（`pty.rs`、`term.rs`）

0. **先看一眼 `2fbd67a` 改了什么**（见「钉住的提交」里那一行的四处）。它合在你要审的提交之后、
   本来就是为你的平台做的：那条全 crate 的源码钉子认不认识 `pty.rs`，请你亲手数。
1. **`O_CLOEXEC` 覆盖全了吗**：`open_slave`（`spawn`、`size`、测试用的 `test_slave`）和 `set_size`
   里的 `open`。`Command` 把从端拷到 0 和 1 上，内核在 exec 时关掉带 CLOEXEC 的原件。变异 `p6`
   （去掉 `open_slave` 的标志）红在 `the_child_keeps_only_the_slave_it_was_given` 上。`set_size`
   那一次的标志没有变异体。
2. **产品真正的子进程是 ssh，它的描述符表不因这一批而变**（见证据表）。主会话的结论：F-186 在
   产品这一层今天没有可观察的变化，修掉的是模块自己的漏（审计探针用的 `sh` 子进程那一种）和
   一句不实的文档；ssh 多带的两个从端副本没有后果，因为 ssh 在这条通道里没有子进程。**请独立
   判断**这个结论，以及 ssh 自己的副本值不值得管——主会话对此没有判断。
3. **`KillOnDrop`**：`session()` 按值持有；`end()` 是 `take` 加 `kill` 加 `wait`；`Drop` 调
   `end()`。主会话的说法：恐慌退栈现在经过它；`run()` 在 `pty.spawn` 成功到包进护栏之间没有会
   失败的步骤。请核对。`std::process::Child::wait` 在 `kill` 之后的行为（进程已退出、僵尸、被别
   处收尸）。
4. **`CloseOnDrop`**：流量在会话怎么出去时都关。它没有测试——今天没有任何输入能让 `session()`
   panic（`ws::read_frame` 返回 `Option`，里面没有 unwrap）。请判断：没有测试的护栏留不留，还是
   删掉它、把注释改成如实的「panic 时不保证」？
5. **会话会不会挂住**（主会话新看到的，没有立案）：`stream` 只取消了读超时，写没有超时；服务端
   不发 ping。浏览器进程被挂起（不读也不关）时，泵线程卡在 `write_frame`，`session()` 的主循环
   卡在 `read_frame`——会话和 ssh 都一直留着，直到浏览器回来或者内核收掉连接。回环上这件事多
   不多见、要不要服务端心跳或写超时，请定性，该立案就立案。
6. **ssh 的逃逸字符**（第 13 轮没有回答）：行首 `~.`、`~^Z`。做成界面之后各会表现成什么？要不要
   在服务端处理（自己认逃逸序列，或者连接窗口里丢掉输入）？

### D. `escape-test` 不取生命周期的文件锁（第 13 轮的更正里点出的剩余缺口；旧行为，不重复立案）

`cmd_setup`、`cmd_up`、`cmd_stop` 都先取 profile 的 OS 文件锁（`lifecycle.rs`），serve 的同名请求
走同一条路径；`run_security_check`（命令行 `escape-test` 和 `/api/security-check` 都调它）不取。
命令行的 setup/up/stop 进行期间，serve 侧的检查照跑，探针够不到客体就写一项 transport escape 覆盖
真报告。请判断：（a）把 `run_security_check` 也放进 `lifecycle.lock` 对不对——检查要跑分钟级，
期间它握着锁，命令行的 `up`/`stop` 会被挡多久？锁住期间界面上的状态是什么？（b）还有没有别的
入口绕过。（c）要不要立案、什么严重度。

### E. 第 13 轮想验证而没有验证的，照旧挂着

serve 被 kill 时进行中的停止（记号随进程死，`limactl` 继续跑完）；别的 uid 的两步取令牌没有真
上机；pty 的 Linux 侧；FRESH setup 的实机一轮；F-179 的「探针挂死→Unknown 压制点名」（要开
闸）；到点放弃的推送之后客体脚本把过期材料写回；闸开着但隧道拉不起来；12-14 断网的原因；客体
sshd 没有 `ClientAliveInterval`；F-146 租期、硬上限、熔断被拖住的路径；F-152 预算值；AppArmor
加载失败无人知；serve 的令牌整个生命期不轮换；`/api/proxy/remove` 的 `running()` 快照在库锁之前；
托管 CI（Linux）。哪一件这一轮能做就做，做不成照旧写明。

## 要回答的问题（写进总结）

1. A.1：三个开线程的臂要不要也把真实工作做成闭包参数？盲区里有没有「错了而测试全绿」的形状？
2. B.1 到 B.3：每条分支对不对？欠着的尺寸作废的做法站得住吗？晚到的 `SIGWINCH` 要不要防？
3. C.2：ssh 自己多带的两个从端副本，产品这一层要不要管？
4. C.4 和 C.5：没有测试的 `CloseOnDrop` 留不留？挂住的浏览器要不要服务端心跳或写超时？
5. D：`run_security_check` 进不进 `lifecycle.lock`？
6. 对 D11 的意见（照旧）。
7. 三档判词照旧：内部自用、同事试用、外部 agent。

## 交付

照协议：findings 从 **187** 起，写进 `harness/findings/`；总结写
`harness/state/SUMMARY-<实际日期>-r14.md` 和本轮的 `STATE`；工具和证据放
`harness/tools/r31-delta-2531c6a/`。总结里照旧要有「三档判词」「逐条复核」「主会话证据够不够」
「想验证而没有验证的诚实清单」。**发现只记录不修复。** 在审计分支上提交，不推送（推送等业主
发话）。
