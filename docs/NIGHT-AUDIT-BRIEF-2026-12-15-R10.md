# 夜审任务书：第 10 轮（2026-12-15 夜）

给执行审计的会话。先读 `harness/OPERATOR-PROMPT.md`（协议全文照旧：仓库只读、工具只进
`harness/tools/`、发现只记录不修复、实机复验走 FRESH setup、诚实），再按本文的范围和
环境执行。两者冲突时以本文为准。

## 钉住的提交

`748dba2`（main）。审计对象是第 9 轮（钉在 `f1da8a1`）之后进 main 的两个代码提交：

| 提交 | 内容 |
|---|---|
| `3764ff3` | P1：`/api/status` 多了 `environment`（环境名、主机名、规格）和 `exit_drift`，`/api/nodes` 的节点多了 `region`（解析在 `crates/creance-proxy/src/region.rs`）。**不是安全核心**，只做轻审（C.1） |
| `33f8463` | 第 9 轮的 F-165 到 F-172，和实机验证时抓到的一条：停住的核心先 SIGTERM、两秒后 SIGKILL；探针说过一次坏之后换复核形态，分出 `slow`；修复之后的探针从修复那一刻起等；材料重推移出预算、不收闸；收闸幂等，看门狗动手前复核授权；停掉的隧道回收；vsock 形态下放下桥再重推；安装器下载封口。**它改了闸的看门狗、探针脚本、重起脚本、收闸、停隧道** |

行号以 `748dba2` 为准，引用前核对符号。它之后 main 上只有文档提交（不含 `harness/`）。
主会话交完这份文档就停手，不再改代码；它接下来做的是 P1 里不碰安全核心的部分（三个薄封装
端点），在主工作区，不进这个 worktree。

工作位置：worktree `../creance-audit`，分支 `audit/2026-12-15-r10`（从第 9 轮的分支
`audit/2026-12-15-r9` 开出，合入 main）。只提交 `harness/` 下的文件。

## 环境事实（本机 macOS）

- macOS 27.2.1 arm64，**只有 macOS 实机**；Linux 运行时（QEMU、无网卡、vsock）只做静态
  审查，结论里标「未实机验证」。Lima 2.3.0，OpenSSH 10.5。
- Homebrew cargo 1.100.1，没有 rustup，没有 cargo-semver-checks（`scripts/ci.sh` 的这两步
  会跳过）。`ui/node_modules` 若落后于锁文件，先 `npm ci`。
- 网络：git 和 crates.io 时通时断，先走代理 `https_proxy=http://127.0.0.1:7897
  http_proxy=http://127.0.0.1:7897`（端口以 `scutil --proxy` 为准）。可以试自己开一个隔离
  profile 走 FRESH setup（不带订阅）；网络随时会变差，做不成时写明是哪一步做不成。
- 基线：`sh scripts/ci.sh` 在这一批上 macOS 绿（日志在本机
  `/tmp/creance-j1-1213/evidence/ci-r15.log`）。**托管 CI（Linux）还没有跑过 `353525a` 之后的
  七个代码提交**，推送要等业主发话。
- **没有订阅就开不了闸。** `gate-open` 要求经配置的代理取到活的出口证据并通过出口策略。
  所以闸开之后的行为在实机上只能靠主会话交来的证据。**不要为了开闸去改出口策略或造一个
  假出口。**
- **`creance up` 不开闸。** 它拉起一个脱离终端的 gate 守护进程（闸关着）。开闸是三步：
  `proxy-start` → `serve` → `gate-open`。`/api/status` 的 `gate.state` 才是闸的状态。
- **数 gate 守护进程不要用 `pgrep -f`**（等待循环、包装壳也会被数进去）；`ps` 的 `comm`
  列只显示 16 个字符。按可执行文件数：
  `ps -axo pid=,ppid=,command= | awk '$4 == "gate-daemon" && $3 ~ /creance/'`。
- **做新旧对照**：换一个二进制之前先 `gate-close`，并等到上面这条命令为空。随附的代理核心
  按可执行文件所在目录找，要对照的副本放进 `target/release/`。对照用的二进制：
  `creance-n9b`（第 9 轮审的那版代码，格式化之前编的）、`creance-n10a`（第一版形态）、
  `creance-n10b`（第二版形态）、`creance-n10`（最终版，`33f8463`）。
- **wire 的反向隧道是宿主上的一个 ssh 进程**，命令行带 `-N` 和 `-R <端口>:127.0.0.1:<端口>`，
  端口读隔离环境里的 `.wire-synced`（`PORT=…`，不是机密）。按「最老的 `@notty` 会话」找它
  会找错。
- **被 SIGSTOP 的进程在两个系统上不一样**：在这台 Mac 上 SIGTERM 照样能杀死它；在客体的
  Linux 上 SIGTERM 会一直挂着，直到 SIGCONT。所以「一个收到信号也不退的核心」只能在客体
  里用 SIGSTOP 造，在 Mac 上要用 `trap '' TERM`。
- **客体的出口核心是系统单元** `/etc/systemd/system/creance-egress.service`（以会话用户运行，
  `Restart=always`、`RestartSec=5`），不是用户单元；旁边的 `creance-egress.path` 盯着
  `~/.creance-wire`，材料变了就重起核心。重起脚本只负责结束进程，换上新核心的是 systemd。
  主会话一度把它记成「用户单元」，是错的。**`systemctl --user show creance-egress` 对一个不存在
  的用户单元照样打印一行默认值**（`Restart=no`、`inactive`），别被它骗了。
- **`/bin/sh` 是 bash 3.2**：双引号里的 `$(...)` 内再写 `\$` 会被它读错，脚本里别这么写。
  `cat -A` 没有，用 `cat -vet`。要在宿主上试客体的脚本，用 `/bin/dash`。
- **curl 经 SOCKS5 代理时的状态码**（curl 8.5 Linux、8.7 macOS）：7 是连不上代理的端口，或
  连接在说上话之前就被切断；97 是代理接了连接却不成事；28 是等到超时。「接了连接立刻切断」
  在 7 和 97 之间看时序，不能当稳定的测试用例。
- **日志里的采样行**：行首的时间是开始采样那一刻，行尾的闸状态要等客体那一半采完才取，晚
  几秒到八秒。读「第几秒收闸」时记住这一点。
- 主会话此刻也在这台机器。它的隔离环境 `/tmp/creance-j1-1213` 带着订阅，交完文档就停机，
  **不要碰**；只读它 `evidence/` 下的文件。宿主内存 64 GiB，你最多开一个 VM（不超过 8 GiB）。

## 主会话交来的证据

在本机 `/tmp/creance-j1-1213/evidence/`（已脱敏，重启会丢）。**先判断这些证据能不能支撑
主会话的结论，再决定信多少。** 每份都附了产生它的脚本。

| 文件 | 内容 |
|---|---|
| `wire-n10.sh` | 闸开着、真出口，每 2 秒采一行（看法同第 9 轮的 `wire-break.sh`：宿主上 wire 那条隧道的 pid 和年龄、客体里探针两步各自的 curl 退出码、出口核心的 pid 与状态、`/api/status` 的闸、wire、租期和计数），另加守护进程名下的僵尸数。六种处境：`freeze`（停住宿主上 wire 的 ssh）、`stallcore`（停住客体的核心 26 秒）、`freezecore`（停住客体的核心不放）、`squeeze`（客体里并发下载，`STREAMS` 路，40 秒后停）、`deletemat`（会话用户一见 `~/.creance-wire` 回来就删）、`restopper`（会话用户一见新核心就停住它，看到闸收或 360 秒） |
| `wire-n10-n10d.log` | **最终版**，一次授权连做前五种，闸全程开着，僵尸全程 0。`freeze`：第 12 秒 `coredown`，第 61 秒的采样已是新隧道，第 72 秒就绪。`stallcore`：第 8 秒 `noroute`，核心放开后复核判 `slow`，第 40 秒就绪，**没有重起**。`freezecore`：第 16 秒 `noroute`，第 48 秒的采样里 `wire_heal_restart: 1`，停住的核心消失，第 56 秒新核心在跑，第 82 秒就绪。`squeeze`（16 路，各 100 MB）：22 行采样全是 `ready`，探针两步都在 5 秒内完成，计数没有变。`deletemat`：删 6 次，10 次 `nomaterial`，5 次重推，闸开着 |
| `wire-n10-restopper.log` | **最终版**，D11：会话用户一秒内停住每个新核心。第 18 秒第一次 `noroute`；三次重起，采样在第 54、99、153 秒依次看到计数变成 1、2、3（每一个新核心都被再停住）；第 207 秒的采样里闸已经收了，原因「客体的网络通路不通，自动修复没有成功；请重新联网，仍未恢复时重启环境」。两次采样是 `wire=unknown`（行首第 144、198 秒）：两次判定之间隔得比 45 秒长。僵尸 0 |
| `core-start.sh`、`core-start-n10c.log` | **最终版**。逐秒采样两轮「停住核心 → 修复」：`ip route get` 走不走 `creance0`、数据面 curl、核心的 pid、年龄、状态。两轮都是：第 16 秒第一次 `noroute`，采样在第 51、52 秒看到重起，停住的核心 3 到 6 秒后消失，再过约 4 秒新核心出现，**出现的第一个采样（年龄 1 到 2 秒）就已经应答**；重起后 25 秒那次探针说通，闸全程开着 |
| `wire-n10-base.log` | **旧版**（`creance-n9b`）。`freezecore`：核心 pid 不变，第 32、56 秒两次「重起」都打在停住的进程上，第 64 秒收闸，关闸后 1 个僵尸。`squeeze`（16 路）：同样没挤出来。`deletemat`：三次重推用完预算，第 4 次 `nomaterial` 收闸 |
| `wire-n10-n10.log`、`wire-n10-n10b.log` | **中途形态，别当最终行为。** 第一版（`creance-n10a`）：数据面只有长等，分不清快慢，修好之后把好的通路报成 `slow`。第二版（`creance-n10b`）：修复之后的探针下一个 tick 就发，`freezecore` 第 95 秒收闸（第二次重起把刚恢复的核心杀掉）。两处都是实机抓到后才改的 |
| `wire-break-n9b.log`、`wire-break-n9b-stall.log`、`wire-break-base*.log` | 第 9 轮交去的那批，没变。旧版的修复时刻从这里读：隧道冻结后第 37 秒重新拉起并就绪；停住 26 秒的核心被顺手重起，第 51 秒就绪 |
| `mutation-r15/`（`runs15.sh`、`mutate15.py`、`drive15.sh`、`SUMMARY-r15.txt`） | 对 `33f8463` 的 48 个变异体：探针 28 个、看门狗 9 个、收闸 3 个、回收 5 个、安装器 3 个，全部红在点名的测试上，干净基线绿。`SUMMARY-r15-first-form.txt`、`SUMMARY-r15-second-form.txt` 是前两种形态那两次（中间形态的汇总，只作对照） |
| `ci-r15.log` | 主会话在本机跑的 `scripts/ci.sh`：Rust 440、界面 77 |

主会话自己认为**证据不足、或者没有做**的：

- **「挤」在实机上没有复现过。** 8 路、16 路并发下载，探针两步都在 5 秒内完成。`slow` 只有
  测试里的证据。所以 F-170 的前提（下载把探针挤超时）至今没有实机支持；12-14 晚那两次
  「下载中途断网」回看是通路真的断了（安装器报 SSL 连接错误，随后域名解析不了），不是挤，
  原因仍然没有查清。
- **挤得久的时候闸照样会收**：探针不再把它当坏，但出口采样（预算 10 秒）会失败，租期续不上
  （`Err(_) => ev.streak = 0`）。这一条主会话没有动，参数归业主（D10）。F-170 改的只是探针
  这一条路。
- **`notunnel` 在实机上没有出现过**（同第 9 轮）。
- **F-171 只有分派的测试**（桥是替身）；vsock 形态到不了（`hw_cid` 写死为 0），Linux 实机没有。
- **探针回答不了（`Unreachable`）仍然没有任何动作。**
- **D11**：会话用户不停地停住每个新核心，三次重起之后闸仍然会收（约三分半）。留给业主定。
- **回收线程和别的 `waitpid` 抢同一个子进程**：测试里出过一次（`watchdog_fused_gate_cuts_the_wire`
  的 `try_wait` 得到 ECHILD，门禁红过一次），改成按 pid 看进程在不在。生产里 `pidfile::entry_alive`
  也有 `waitpid`——两处会不会抢，主会话没有细看。
- **重起脚本靠 systemd 换上新核心**。会话用户不能不让 systemd 换（没有 root），这是读单元文件
  得出的，没有实测「会话用户试图阻止」。
- 现在的版本还没有在真实的断网（12-14 那一种）上看过。

## 范围（按顺序做）

### A. 这一批修复：复核，并重做变异

1. **F-167 和「修复之后的等待」**（`probe.rs` 的 `RESTART_SCRIPT`；`ProbePolicy::after_restart`、
   `after_heal`；`tick` 里两处 `self.ticks = 0`）：
   - 重起脚本：`pkill -x -u "$(id -u)"`（SIGTERM），`sleep 2`，再 `pkill -KILL`。`-x`、`-u`
     够不够：会话用户自己起的同名进程会跟着被结束（它自己的进程）；别的用户、系统的进程碰不到？
     两秒对不对；SIGKILL 之后 systemd 5 秒换新的，新核心一起来就应答，25 秒的等待够不够，
     客体很慢的时候呢。
   - **这个缺陷是实机抓到的，第 9 轮没有立**：修复之后的下一次探针在下一个 tick 就发（节拍数
     的是「上一次发射以来」的 tick，一次慢探针落地时早已过了期限），落在新的核心还没起来的
     窗口里。第 8 轮的修复里就有，那时探针快，碰不上。修法是修复时 `self.ticks = 0`。请看：
     还有哪里的节拍是从「上一次发射」数而不是从「上一次事件」数的；`after_heal` 10 秒对重新
     拉起隧道、重推材料够不够（实机够）。
2. **F-170**（`PROBE_SCRIPT` 的复核形态、`probe_script`、`GuestVerdict::Slow`、`fault_of`、
   `wire_health`、`confirming()`、`Flight::written_off`、`CONFIRM_BUDGET`）：
   - `slow` 的判据：短等（5 秒）不成、长等（20 秒）成。一条每一步都要六秒的通路永远是 `slow`：
     永远「退化」，不修，也不收闸——对不对。长等也等不到才修，于是真故障的修复晚 20 到 25 秒。
   - 复核形态只在「上一次判定是 `noroute` 或 `notunnel`/`coredown`」之后发一次。会话用户能不能
     利用它：让普通探针失败、复核探针成功（比如按时间停住和放开核心），让通路永远「慢」而闸
     一直开着？这样它得到了什么、失去了什么。
   - 复核探针最长 50 秒（`CONFIRM_BUDGET` 60 秒）。两次判定之间可能隔四五十秒，超过
     `fresh` 45 秒的那几秒状态是「未知」（实机见到了）。影响是什么。
   - 被写弃的时刻从 `2 × confirm_wait` 改成 `4 × confirm_wait`：对不对，会不会把一次还在飞的
     复核当成写弃。
   - 长的挤压下闸仍然会因为租期续不上而收掉（上面）。F-170 的说明有没有说过头。
3. **F-166**（`may_repush`、`repushed`、`repush_epoch`、`last_repush`；材料臂里没有 `give_up`）：
   - 重推不占预算、不收闸。代价：会话用户可以每 20 秒让守护进程做一次 ssh exec。有无别的方式
     让它更快（删文件的时机）；`PushKind::Wire` 的落地脚本 `rm -f "$HOME/.creance-vsock";
     systemctl --user stop creance-wire …` 每次重推都跑一遍，对不对。
   - **D11 请给意见**：剩下的一条是「会话用户不停地停住每个新核心 → 三次重起之后收闸」。业主
     二选一：接受，或者把「核心是被停住的」也移出预算（只按间隔重起、不收闸）。主会话建议后者。
4. **F-168**（`mod.rs` 的 `close()`、`open_under`；`core.rs` 看门狗里的 `if !inner.open_under(epoch)
   { continue; }`）：
   - `close()` 幂等之后，第二个关闭不再更新原因。有没有调用方靠「再关一次」改原因（用户的
     `gate-close` 落在看门狗收闸之后，状态里留的是看门狗的原因——对不对）。
   - `continue` 跳过了那一 tick 后面的全部动作，包括出口证据采样那一段。有没有问题。
   - 代际、`closed` 计数、收闸那一刻还在飞的探针和修复线程；`gate-open` 之后能不能正常重开。
5. **F-169**（`crates/creance-vm/src/pidfile.rs` 的 `signal`、`reap_later`；`tunnel.rs` 的
   `stop_now`、`stop_named`）：
   - `signal()` 先按启动时间令牌确认是自己的进程再发信号；`reap_later` 每 50 毫秒 `waitpid`
     一次，最多 5 分钟。和 `entry_alive` 里的 `waitpid` 抢不抢；pid 被复用的时候会不会等错
     进程；一次停很多隧道会起很多线程吗（谁能让它停）。
   - `pidfile::stop`（通用那一个）没有回收：别的调用方（代理核心、QEMU runner）会不会也留僵尸。
   - `stop_named` 现在只对 pid 文件证明是自己的进程发 SIGTERM，之前的做法差在哪。
6. **F-171**（`core.rs` 的 `host_facts()`、`let repush = tick.repush || (tick.retunnel && on_vsock);`
   和按形态分派那一段）：
   - `host_facts()` 去掉了 `hw_cid != 0 &&`，「桥在就是 vsock 形态」——和原来等不等价。
   - 放下桥之后下一个 tick 重新起（`VsockBridge::start`）；材料重推之后客体的转发器重起。
     只有分派有测试。
7. **F-172**（`crates/creance/src/agents.rs` 的 `installer!` 下载那一行）：`-q --noproxy '*'`。
   外层封了；安装器脚本内部自己再下载时读不读会话用户的文件，这里管不到——边界说清楚了吗。
8. **F-165**：接受现状，注释写了上限，测试钉着。请复核这个上限对不对（不会更早确认，也不会凭
   一次判定）。

### B. 第 9 轮记下、这一轮仍然没有动的

- 「到点放弃的推送之后，客体里的脚本之后跑完，会不会把过期的材料写回去」：**仍然没有验证**。
- 闸开着但隧道拉不起来 / 材料推不进客体：闸开到硬上限。
- 12-14 晚断网的原因。
- 客体 sshd 没有配 `ClientAliveInterval`。
- F-146 的租期、硬上限、熔断在被拖住时的路径；F-152 的预算值；浏览器的 AppArmor 配置加载
  失败时没有人知道；serve 的令牌整个生命期不轮换。
- 第 9 轮总结里「同事试用」的第 1 条（删 `~/.creance-wire` 或停住核心会把闸收掉）：前一半
  现在改了，后一半还有（D11）。请在结论里改过来。

### C. 轻审，和不在本轮范围

1. **`3764ff3`（不是安全核心）**：
   - `region::of` 解析订阅里的节点名（不可信输入）：切片都在 `find` 的边界上，主会话看过一遍，
     没有发现能 panic 的地方；请再看一眼，顺便看有没有灾难性回溯（没有用正则）。
   - `environment` 的环境名来自 `config.json`（业主自己写的），`hostname` 和规格来自 Lima 的
     文件；`Profile::load` 读哪些文件、以谁的身份读。界面那边渲染它们的地方有没有
     `dangerouslySetInnerHTML` 一类的口子。
   - 字段缺失或读不出来时，接口是如实缺着，还是装绿。
2. 其余同第 9 轮：桌面页最小样式和方向 B 并入默认（两个没合入的分支）、磁盘模板的设计提案、
   前几轮已经给过结论而这一轮没有再动的条目。

## 产出

- `harness/findings/NNN-<slug>.md`，从 173 起编号，同步 `INDEX.md`。
- `harness/state/STATE-r10.md`，以及给业主看的 `harness/state/SUMMARY-2026-12-15-r10.md`：对
  「内部自用 / 同事试用 / 外部 agent」三档分别给出放行、有条件放行或不放行，条件逐条列出；
  第 9 轮的 F-165 到 F-172 逐条标明复核结论（已修复且变异确认 / 已修复但证据不足 /
  未修复 / 新发现），并回答主会话交来的证据够不够支撑它的结论；D11 给意见。
- 证据放 `harness/tools/r27-delta-f1da8a1/evidence/`。
- **变异证据要能复核**：每个变异体的证据里写清注入了什么、红的是哪个（哪些）测试。主会话的
  结果在 `mutation-r15/SUMMARY-r15.txt` 里有测试名，可以对照，也可以另起。

## 诚实要求

- 不相信提交信息和主会话的「已验证」，逐条复现。
- 测试全绿不是没有漏洞；找不到也要留下检索记录。
- 没验证的写「未验证」，不写成「通过」；因为网络做不成的，写明是哪一步做不成。
- 没有订阅就开不了闸：凡是只能在开闸之后才看得到的行为，如实写「靠主会话的证据」。
- 主会话这一轮又是改了几次才对：探针的第一种形态在实机上把好的通路报成 `slow`，第二种形态
  暴露了「修复之后立刻探针」；变异汇总一开始把所有红都判成「不在点名的测试上」（测试名带
  模块前缀）；一个变异体是空操作，另有两个活着（补了断言和一个测试才红）；门禁红过一次
  （测试里 `try_wait` 和新的回收线程抢同一个子进程）。它的证据是改对之后重做的；请判断改得
  对不对，而不是只看结论。「挤」没有复现，也请如实写进结论。

## 隔离红线（同第 5 到 9 轮）

- **永不操作 `~/.creance`、`~/.claude-cage`、`~/.lima`**，不停、不删任何不是你创建的实例
  或 launchd 服务。
- 每条 `creance` 命令都带 `CREANCE_CONFIG=/tmp/creance-audit-<slug>/config.json`，禁止裸调。
- 需要真实 guest 时最多同时跑一个 VM（不超过 8 GiB）；用完 `creance stop`，经该 profile
  的 Lima home 执行 `limactl delete`，再删目录。
- 本机没有可供自动化使用的订阅。
- 主会话的隔离环境在 `/tmp/creance-j1-1213`（Lima 实例名以 `creance-j1` 开头），交完文档后
  **停机**（闸关着，没有守护进程），不要启动它、不要在里面跑命令；只读它 `evidence/` 下的
  文件。宿主上如果看到 `creance-stopper`、`creance-squeeze` 之类的进程名，不是你的，别动。
