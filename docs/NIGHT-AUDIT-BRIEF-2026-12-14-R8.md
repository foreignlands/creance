# 夜审任务书：第 8 轮（2026-12-14 夜）

给执行审计的会话。先读 `harness/OPERATOR-PROMPT.md`（协议全文照旧：仓库只读、工具只进
`harness/tools/`、发现只记录不修复、实机复验走 FRESH setup、诚实），再按本文的范围和
环境执行。两者冲突时以本文为准。

## 钉住的提交

`0750c79`（main）。审计对象是第 7 轮（钉在 `03c4490`）之后进 main 的这五个提交：

| 提交 | 内容 |
|---|---|
| `8c23cc1` | F-147 的后端一半：`/api/status` 多了 `readiness`，盾牌的颜色、文案、推荐动作由 Rust 判定。不碰安全核心，只在它读到闸和工具链的地方顺带看 |
| `0bbd6f7` | F-153：Agent 面板到安装器的落点去找命令；装不了的三项不再提供安装；goose 的安装地址更换。**它改了工具链审计用的脚本**（F-149 的那个面） |
| `353525a` | 宿主连客体的 ssh 以 `-F /dev/null` 开头，不读任何配置文件；另关 agent 转发、X11 转发、本地命令（F-157，加夜审没有列的那一条） |
| `ba25bd7` | F-156：落盘脚本的 `umask 077` 有了执行测试和原文测试。F-158：`up` 末尾的材料同步按脚本退出码判，没接下就重试 |
| `0750c79` | F-158 的第二次：上一条的重试循环按次数算，客体把脚本挂住时 `up` 等了 223 秒；改成按时间封顶 20 秒 |

行号以 `0750c79` 为准，引用前核对符号。它之后 main 上只有文档提交（不含 `harness/`）。
主会话会继续在主工作区改代码，与你无关：你钉在 `0750c79`。

工作位置：worktree `../creance-audit`，分支 `audit/2026-12-14-r8`（从第 7 轮的分支
`audit/2026-12-14-r7` 开出，合入 main）。只提交 `harness/` 下的文件。

## 环境事实（本机 macOS）

- macOS 27.2.1 arm64，**只有 macOS 实机**；Linux 运行时（QEMU、无网卡、vsock）只做静态
  审查，结论里标「未实机验证」。Lima 2.3.0，OpenSSH 10.5。
- Homebrew cargo 1.100.1，没有 rustup，没有 cargo-semver-checks（`scripts/ci.sh` 的这两步
  会跳过）。`ui/node_modules` 若落后于锁文件，先 `npm ci`。
- 网络：git 和 crates.io 时通时断，先走代理 `https_proxy=http://127.0.0.1:7897
  http_proxy=http://127.0.0.1:7897`（端口以 `scutil --proxy` 为准）。可以试自己开一个隔离
  profile 走 FRESH setup（不带订阅）；网络随时会变差，做不成时写明是哪一步做不成。
- 基线：`sh scripts/ci.sh` 在 `0750c79` 上 macOS 绿（日志在本机
  `/tmp/creance-j1-1213/evidence/ci-r10.log`）。**托管 CI（Linux）还没有跑过这三个代码提交**，
  推送要等业主发话。
- **没有订阅就开不了闸。** `gate-open` 要求经配置的代理取到活的出口证据并通过出口策略。
  所以闸开之后的行为在实机上只能靠主会话交来的证据。**不要为了开闸去改出口策略或造一个
  假出口。**
- **`creance up` 不开闸。** 它拉起一个脱离终端的 gate 守护进程（`<可执行文件> gate-daemon …`，
  父进程是 1），**闸是关着的**。开闸是三步：`proxy-start`（环境停过机之后核心不在跑，不做
  这一步 `gate-open` 报「代理控制通道不可达」）→ `serve` → `gate-open`。`/api/status` 的
  `gate.state` 才是闸的状态。
- **数 gate 守护进程不要用 `pgrep -f`**：命令行里带着同样字样的脚本（等待循环、包装壳）也会
  被数进去，主会话因此记错过一次「30 秒没退」。`ps` 的 `comm` 列在 macOS 上只显示 16 个字符，
  按名字匹配也会漏。按可执行文件数：
  `ps -axo pid=,ppid=,command= | awk '$4 == "gate-daemon" && $3 ~ /creance/'`。
- **做新旧对照**：换一个二进制之前先 `gate-close`，并等到上面这条命令为空（`gate-open` 会复用
  还活着的守护进程）。随附的代理核心按可执行文件所在目录找，要对照的副本放进
  `target/release/`。
- 主会话此刻也在这台机器。它的隔离环境 `/tmp/creance-j1-1213` 带着订阅，**已停机，不要碰**；
  只读它 `evidence/` 下的文件。宿主内存 64 GiB，你最多开一个 VM（不超过 8 GiB）。

## 主会话交来的证据

在本机 `/tmp/creance-j1-1213/evidence/`（已脱敏，重启会丢）。**先判断这些证据能不能支撑
主会话的结论，再决定信多少。** 每份都附了产生它的脚本。

| 文件 | 内容 |
|---|---|
| `after-transport.sh`、`after-transport.log` | **传输层对照**。同一个客体，旧二进制（`creance-main-0bbd6f7`，F-153 合入后那版）和新二进制（`creance-transport`）：A、B 段是旧版（什么都没装；在主目录下种了 7 个命令），C、D 段是新版（同样两件事）。面板检测、工作台终端、裸终端的输出前后一致。F 段：新版 `up` 之后客体里的控制材料是 0600、两行，第一行的端口和宿主 gate 记录里的一致（是这一次 `up` 写进去的，不是以前留下的）；`.creance-wire` 不在（闸关着，应该不在）。G 段：新版上桌面页的连接，`101` 加 `RFB 003.008` |
| `close-timing.sh`、`close-timing-transport.log`、`close-timing-main.log` | **关闸之后守护进程退不退**。新旧二进制各一次：`up` 之后 1 个守护进程，`gate-close` 0 到 1 秒返回，返回后第一次计数就是 0 |
| `lease-timeline.sh`、`lease-timeline-transport.log` | **真出口上开闸，不带负载，一次开闸的全程**。450 秒里闸一直开着，wire 一直就绪，租期每十几秒续一次（续完剩 43 到 59 秒），客体解析域名、经托管核心访问 GitHub 都是通的；`gate-close` 之后 HTTPS 连不上（域名还解析得出，可能是缓存） |
| `bulk-timeline.sh`、`bulk-timeline-ovh100.log` | **真出口上开闸，客体单流下载 100 MB**（18.6 秒，5.6 MB/s）。全程两条反向隧道的 ssh 进程和客体里的出口核心都没有换过，wire 就绪，租期照常续 |
| `load-timeline.sh`、`load-timeline-claude.log` | **真出口上开闸，面板给 Claude Code 装了一回**（37 秒，`{"ok":true}`）。之后闸又开了 5 分多钟，没有异常 |
| `after-install-r11.sh`、`after-install-kiro-opencode-goose.log` | **第一次连装 Kiro、opencode、goose**，每 10 秒采一次状态。Kiro 和 opencode 失败（输出只有最后几行），此时网络是通的；轮到 goose 时 wire 变成 `degraded`，探针判定 `coredown`，闸开着、租期在续，goose 的 curl 报 `SSL_ERROR_SYSCALL`，之后 HTTPS 不通。十几秒后收的闸，**没有看到它恢复** |
| `after-install-r11.sh`、`after-install-kiro-opencode-goose-2.log` | **第二次连装**，加了隧道进程和出口核心的 pid。Kiro（22 秒）、opencode（36 秒）都装成，终端能启动；goose 失败在解包：它的 `.tar.bz2` 要 `bzip2`，客体里没有。全程隧道和核心的 pid 没变，之后又看了 90 秒，wire 就绪 |
| `after-install-terminal-check.log` | 闸关着，从工作台终端启动装好的三个命令：都起来了 |
| `fifo-timing.sh`、`fifo-timing-transport.log`、`fifo-timing-main.log`、`fifo-timing-r11.log` | **客体把落盘挂住时 `up` 等多久**。会话用户在 `~/.creance-gate` 的位置留一个没有读者的命名管道：旧二进制 222 秒，`ba25bd7` 那版 223 秒，都是返回 0；`0750c79` 那版 23 秒。闸全程关着 |
| `gate-timeline-transport.log` | 状态那一列有效（`up` 之后 `gate=closed wire=off`）；**守护进程的计数无效**（`pgrep -f` 的污染），别读 |
| `ci-r10.log` | 主会话在本机跑的 `scripts/ci.sh` |
| `mutation-r10/`（`runs10.sh`、`mutate10.py`、`under-alarm.sh`、`SUMMARY-r10.txt`） | 传输层 7 个、落盘 2 个、重试 4 个：全部红在点名的测试上，干净基线绿。**其中重试那 4 个是对 `ba25bd7` 那版循环做的**，`0750c79` 改写了这个循环 |
| `mutation-r11/`（`runs11.sh`、`mutate11.py`、`drive-r11.sh`、`SUMMARY-r11.txt`） | 对 `0750c79` 的循环：8 个变异体，全部红在点名的测试上，干净基线绿 |

**不要读的几份**（无效）：`after-transport.log` 的 E 段（安装器是在闸关着的时候跑的，四个都
因为解析不了域名失败，什么都证明不了）；那份日志的标题写着 F-153、F 段的标题写着
「up opens the gate」，都是写脚本时还没弄清 `up` 不开闸留下的。`after-agents.log` 的 E 段同理。
`after-install-transport.log` 是第一次装四个安装器：Claude 那一步下载进行中客体失去了联网
（`Download failed`），后三个因为解析不了域名失败——那一步没有采状态，是下面范围 C 的第一次，
不能当安装器的证据。`load-timeline-download-403.log` 是一次没做成的负载（下载地址返回 403）。

主会话自己认为**证据不足**的地方：

- **F-158 在 macOS 上看不出修复前后有什么不同**：`up` 之后材料都在，但 gate 守护进程自己也会
  推，旧二进制最后也是这个结果。这条修复要管的是 vsock 形态下控制面来得慢的那一段，没有实机。
- **两个 `ssh -G` 测试依赖 OpenSSH 的打印格式**（关键字小写、转发打成 `端口 [地址]:端口`）。
  只在 OpenSSH 10.5 上跑过。
- **F-153 让工具链审计到 `$HOME/.local/bin/claude` 按路径找**。最坏是会话用户放一个假的
  `~/.local/bin/claude`，审计就不再提醒「没装」。守护它的测试设了临时 `HOME`、PATH 上不放同名
  命令（第一遍测试在 PATH 上放了同名诱饵，变异是绿的，自查时发现并改了）。
- **范围 C 的两件事只量到了现象**，没有查出原因。

## 范围（按顺序做）

### A. 这一批修复：复核，并重做变异

1. **传输层**（`353525a`，`crates/creance-vm/src/vm.rs` 的 `apply_ssh_options`）：
   - `apply_ssh_options` 有八个调用点：`vm.rs` 的 `guest_command`、`tunnel.rs`、`qemu/mod.rs`
     的 `shell`、`qemu/runner.rs`、`serve.rs`、`term.rs`、`desktop.rs`、`cmds/vm.rs`。逐个看
     调用点在它后面追加的参数：有没有谁再加一个 `-F`（`-F` 是后者赢），或者加了什么会把
     配置读回来的东西。有没有不经过它就起 `ssh` 的地方。
   - `-F /dev/null` 去掉的不只是恶意规则。`/etc/ssh/ssh_config` 和它包含的片段里，有没有哪条
     是某个宿主上**连接本来需要**的（企业的 `ProxyCommand` 或 `PKCS11Provider` 之类）。失败的
     方向是不是关死。
   - vsock 形态（Linux）：同一个函数，后面追加 `ProxyCommand=<自己> control-stdio …`。只做
     静态判断：不读配置之后这条路还缺什么。
   - `strip_env` 现在够不够；`ForwardAgent=no` 之后 `SSH_AUTH_SOCK` 还带不带进客体。
   - 两个测试各自守什么：去掉 `-F /dev/null` 两个都红、各去掉一个 `-o` 只有第二个红（主会话
     的变异结果）。第一个测试里那串「必须没有」的关键字够不够全。
2. **F-156**（`ba25bd7`，`crates/creance-gate/src/gate/core.rs` 的 `landing`、`gate/mod.rs` 的
   `control_material` 和 `landing_script`、`gate/tests.rs` 的
   `the_marker_follows_a_push_the_guest_really_took` 和 `material_lands_private_and_only_its_own_write_decides`）：
   脚本原文被钉死了，改一个字符测试就红——请判断这是不是把实现冻住了。`$HOME` 归会话用户
   所有这一层（第 7 轮第 3 点）没有新证据。
3. **F-158**（`ba25bd7`、`0750c79`，`crates/creance/src/cmds/vm.rs` 的 `sync_guest_gate`、
   `until_taken`、`gate_material_taken`、`gate_material_landing`，常量 `GATE_SYNC_BUDGET`、
   `GATE_SYNC_WINDOW`）：
   - 循环现在按时间封顶 20 秒，每次带 5 秒预算、间隔半秒，跑在 `up` 里、持有生命周期的锁。
     客体把落盘挂住时最多等 20 秒出头（实机 23 秒），会话用户自己就能做到。这 20 秒里别的
     `creance` 命令是什么样；20 秒够不够长；这个封顶值该由谁定。
   - 结果被丢掉（`sync_guest_gate(&profile, &instance, &instance_dir);`）：接不下时 `up` 照样
     返回 0。主会话认为可以接受（守护进程会继续推、闸关着没有东西消费它）。请判断。
   - `until_taken` 的判定是 `Instant::now() < until`：一次 `taken()` 最多占掉一个预算，所以
     实际最长是「窗口取整到预算」再加一次。行为测试里那一段用的是真的 `sleep`（60 毫秒），
     在慢机器上会不会假红。
   - `landing_script("", file, write, ":")`：`up` 用的脚本和看门狗推的是同一段，少了重启转发器
     那一步。两边分叉的风险。
4. **F-153 对工具链审计的改动**（`0bbd6f7`，`crates/creance-vm/src/toolchain.rs` 的 `AUDIT`、
   `crates/creance/src/toolchain.rs`）：审计走哪条通道、以谁的身份、`$HOME` 是谁的。会话用户
   能不能让「没装」这句话消失，或者反过来让审计说「装了」一个假的东西。可信 PATH 没有变，
   请核对。
5. **F-153 的其余部分**（`crates/creance/src/agents.rs`）：`path_assignment` 把安装器的落点排到
   PATH 最前面；工作台终端和裸终端都带。会话用户自己放的程序遮住系统的——影响面。goose 的
   地址（`https://github.com/aaif-goose/goose/releases/latest/download/download_cli.sh`）能取到，
   但在 arm64 客体上装不成（见范围 D）。

### B. 第 7 轮记下、这一轮没有动的

- 「到点放弃的推送之后，客体里的脚本之后跑完，会不会把过期的材料写回去」：主会话**仍然没有
  验证**。
- F-146 的租期、硬上限、熔断在被拖住时的路径；工作台到点放弃：仍只有单测。
- F-152 的预算值没有变。
- 浏览器的 AppArmor 配置加载失败时没有人知道；serve 的令牌整个生命期不轮换（只判断有没有
  变化）。

### C. wire 和闸的租期（主会话今晚量到的，没有修，不在这一批里）

**wire 在下载中途断掉。** 真出口、闸开着，从面板连着装几个 Agent，四次多步的运行里有两次客体
在某个安装器下载进行中失去了联网，随后域名解析不了；另两次和一次单流的 100 MB 下载都正常。
采到状态的那一次：`gate=open`、租期照常续、`wire=degraded`、探针判定 `coredown`；闸没有关，
客体里的出口核心进程也没有重启（事后去看，它是 23:13 启动的，断掉在 23:34）。读
`crates/creance-gate/src/gate/probe.rs` 的 `PROBE_SCRIPT`、`tick`，和 `core.rs` 看门狗循环里管
隧道的几段，请独立判断：

- 探针的两步各只有 5 秒（经 TUN 一次、经隧道绕过 TUN 一次），都失败就判 `coredown`。
  `coredown` **没有任何修复动作**（只有 `noroute` 会重起核心、`nomaterial` 会重推材料）。
  断掉之后靠什么回来、要多久——主会话两次都在断掉后十几秒内收了闸，没有看到。
- 所有 ssh 都带 `ServerAliveInterval=5`、`ServerAliveCountMax=3`，两条反向隧道也在内：15 秒
  收不到应答客户端就退出，然后由看门狗重新拉起。下载把连接挤满时要不要得了，没有量。
- `noroute` 的修复是「结束出口核心进程，由 systemd 重起」。下载把探针挤超时、判成 `noroute`
  时，这个修复会不会正好打断一次正常的下载。
- 这算安全设计（断了就断，不自己接）还是可用性缺陷（agent 一下载就断网），还是两者都是。

**闸的租期余量。** 租期 60 秒（`OPEN_LEASE`），续租要连续两个出口采样通过，采样名义上每 15 秒
一次（`EVIDENCE_EVERY_TICKS`）、预算 10 秒，注释写的是「容忍漏掉两个样本」。实机量到续租大约
每 16 到 18 秒一次。请算：一次采样失败之后多久恢复续租，和租期的余量比是多少；连着两次呢。
今晚十来次开闸（最长 450 秒）没有一次是因为租期到期关的闸，所以这只是读代码的担心。

### D. 面板的安装器（主会话今晚量到的，没有修）

真出口、闸开着、客体是 aarch64：Claude Code、Kiro、opencode 从面板装成了；**goose 装不了**——
`download_cli.sh` 在 arm64 Linux 上下载 `.tar.bz2`，解包要 `bzip2`，客体里没有、会话用户也装
不了。面板现在还提供这一项。另外安装器失败时面板只带回输出的最后几行，看不出原因。请判断：
goose 这一项目前的呈现算不算又一条「面板的话不能当事实」；失败的呈现够不够一个人自己弄明白
下一步做什么。

### E. 第 7 轮留给外部 agent 那一档的条件

第 7 轮要求「带真出口 + 钩子的 gate-open → 材料推送 → wire 探测 → 自愈 → 关闸切线全链」。
今晚主会话交来的是**不带钩子**的那一半：真出口上开闸、材料落盘（0600）、wire 就绪、关闸切线。
「真出口 + 钩子」那一半仍然欠着，要业主在场。请判断现在这一半够不够改变第 7 轮的判词。

### F. 不在本轮范围

- 桌面页最小样式（分支 `fix/desktop-page-layout`）和方向 B 并入默认
  （分支 `p1/fold-direction-b`）：都没有合入 main，等业主看图。
- `docs/DESIGN-2026-12-13-DISK-TEMPLATE.md`：只是设计提案，没有代码。
- 第 7 轮已经给过结论、这一轮没有再动的条目。

## 产出

- `harness/findings/NNN-<slug>.md`，从 159 起编号，同步 `INDEX.md`。
- `harness/state/STATE-r8.md`，以及给业主看的 `harness/state/SUMMARY-2026-12-14-r8.md`：对
  「内部自用 / 同事试用 / 外部 agent」三档分别给出放行、有条件放行或不放行，条件逐条列出；
  第 7 轮的 F-156、F-157、F-158 逐条标明复核结论（已修复且变异确认 / 已修复但证据不足 /
  未修复 / 新发现），并回答主会话交来的证据够不够支撑它的结论。范围 C、D 两条请立案并给出
  你的判断，定级和排序等业主看过。
- 证据放 `harness/tools/r25-delta-0750c79/evidence/`。
- **变异证据要能复核**：每个变异体的证据里写清注入了什么、红的是哪个（哪些）测试。主会话的
  结果在 `mutation-r10/SUMMARY-r10.txt` 和 `mutation-r11/SUMMARY-r11.txt` 里有测试名，可以
  对照，也可以另起。

## 诚实要求

- 不相信提交信息和主会话的「已验证」，逐条复现。
- 测试全绿不是没有漏洞；找不到也要留下检索记录。
- 没验证的写「未验证」，不写成「通过」；因为网络做不成的，写明是哪一步做不成。
- 没有订阅就开不了闸：凡是只能在开闸之后才看得到的行为，如实写「靠主会话的证据」。
- 主会话今晚又错了三次才量对：把 `up` 当成会开闸；用 `pgrep -f` 数守护进程；用 `ps` 的
  `comm` 列匹配长路径。它的证据是改对之后重做的；请判断改得对不对，而不是只看结论。

## 隔离红线（同第 5 到 7 轮）

- **永不操作 `~/.creance`、`~/.claude-cage`、`~/.lima`**，不停、不删任何不是你创建的实例
  或 launchd 服务。
- 每条 `creance` 命令都带 `CREANCE_CONFIG=/tmp/creance-audit-<slug>/config.json`，禁止裸调。
- 需要真实 guest 时最多同时跑一个 VM（不超过 8 GiB）；用完 `creance stop`，经该 profile
  的 Lima home 执行 `limactl delete`，再删目录。
- 本机没有可供自动化使用的订阅。
- 主会话的隔离环境在 `/tmp/creance-j1-1213`（Lima 实例名以 `creance-j1` 开头），**已停机**
  （闸关着，没有守护进程），不要启动它、不要在里面跑命令；只读它 `evidence/` 下的文件。
