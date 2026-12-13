# 夜审任务书：第 7 轮（2026-12-14 凌晨）

给执行审计的会话。先读 `harness/OPERATOR-PROMPT.md`（协议全文照旧：仓库只读、工具只进
`harness/tools/`、发现只记录不修复、实机复验走 FRESH setup、诚实），再按本文的范围和
环境执行。两者冲突时以本文为准。

## 钉住的提交

`03c4490`（main）。审计对象是第 6 轮（钉在 `d85d6c0`）之后进 main 的这三个提交：

| 提交 | 内容 |
|---|---|
| `fd37b6f` | N8 第一版：通道归 root 所有（sshd 配置片段、root 持有的钥匙文件、登录 shell 改 `/bin/sh`）；逃逸测试和闸门材料同步有了预算；判定行互相矛盾时不确认 |
| `084e1ca` | N8 第二版 + F-150、F-152、F-154、F-155：macOS 上客体调用改走直连 ssh；九处调用有了预算，`limactl list` 也有时限并计入预算；退出码随输出回来，送材料的脚本落盘后回读；工作台「到点放弃」变成错误；安装脚本每次用独立的一次性下载文件 |
| `03c4490` | `creance up` 的防线探针里，TCP 测试的 `bash -c` 改成 `--norc` 并清掉 `BASH_ENV` |

行号以 `03c4490` 为准，引用前核对符号。它之后 main 上只有文档提交（不含 `harness/`）。
主会话会继续在主工作区改代码（就绪判定），与你无关：你钉在 `03c4490`。

工作位置：worktree `../creance-audit`，分支 `audit/2026-12-14-r7`（从第 6 轮的分支
`audit/2026-12-13-r6` 开出，合入 main）。只提交 `harness/` 下的文件。

## 环境事实（本机 macOS）

- macOS 27.2.1 arm64，**只有 macOS 实机**；Linux 运行时（QEMU、无网卡、vsock）只做静态
  审查，结论里标「未实机验证」。Lima 2.3.0。
- Homebrew cargo 1.100.1，没有 rustup，没有 cargo-semver-checks（`scripts/ci.sh` 的这两步
  会跳过）。node 已修好。`ui/node_modules` 若落后于锁文件，先 `npm ci`。
- 网络：git 和 crates.io 时通时断，先走代理 `https_proxy=http://127.0.0.1:7897
  http_proxy=http://127.0.0.1:7897`（端口以 `scutil --proxy` 为准）。**12-14 01:08 宿主的
  裸网络对 GitHub、nodejs.org、Google、Ubuntu 镜像站都有应答**（2 秒内）；12-13 23:38
  客体首启时 GitHub 连不上（30 秒超时）。所以这一轮**可以试**自己开一个隔离 profile 走
  FRESH setup（不带订阅）。网络随时会变差：做不成时写明是哪一步做不成。
- 基线：`sh scripts/ci.sh` 在 `03c4490` 上 macOS 绿（Rust 370 项、界面 77 项），日志在本机
  `/tmp/creance-j1-1213/evidence/ci-n8.log`。
- **没有订阅就开不了闸。** `gate-open` 要求经配置的代理取到活的出口证据并通过出口策略。
  所以闸开之后的行为——材料推送、wire 探测、自愈、关闸切线——在实机上只能靠主会话交来的
  证据。**不要为了开闸去改出口策略或造一个假出口。**
- **做新旧对照时有两件事必须先做**，主会话都在这上面错过一次：
  1. `gate-open` 会拉起一个脱离终端的 gate 守护进程（`<可执行文件> gate-daemon …`，父进程
     是 1），它比 `gate-open` 和 `serve` 活得久；之后的 `gate-open` 只要代理端口没变就
     **复用**它。换一个二进制之前先 `gate-close`，并等到 `pgrep -f "gate-daemon <profile>"`
     为空。
  2. 随附的代理核心是按可执行文件所在目录找的。把二进制复制到别处运行，`proxy-start` 会报
     「随附代理核心缺失」，随后的 `gate-open` 一律拒绝。要对照的副本放进 `target/release/`。
- 主会话此刻也在这台机器。它的隔离环境 `/tmp/creance-j1-1213` **已停机**，不要碰；只读它
  `evidence/` 下的文件。宿主内存 64 GiB，你最多开一个 VM（不超过 8 GiB）。

## 主会话交来的证据

在本机 `/tmp/creance-j1-1213/evidence/`（已脱敏，重启会丢）。**先判断这些证据能不能支撑
主会话的结论，再决定信多少。**

| 文件 | 内容 |
|---|---|
| `after-channel-v2.sh`、`after-channel-v2.log` | **通道**。同一个客体，会话用户种下三个钩子（`~/.bashrc`、`~/.ssh/rc`、钥匙行上的 `command=`），新旧两个二进制先后跑 `creance up`、工作台检测 Agent、带钩子停机再开机。第一版 `up` 返回 1 并把环境停掉；第二版返回 0，输出与没种钩子时一字不差 |
| `after-watchdog-ab2.sh`、`after-watchdog-ab2.log` | **看门狗**。开着闸，种着 `~/.bashrc` 和 `~/.ssh/rc`，每轮记下在跑的守护进程是哪个二进制。第一版的守护进程报「就绪 — 客体已确认请求经托管核心出网」、`gate-open` 返回 0；客体里其实没有出口核心。第二版报「退化」，与没种钩子时一致 |
| `after-landing.sh`、`after-landing.log` | **F-150 端到端**（第 6 轮没做到的那条）。材料文件是指向 `/dev/null` 的软链时：第一版照样写了「已同步」标记，客体里什么都没有；第二版不写标记，文件恢复后 7 秒内落盘、标记才写 |
| `after-chrome.log` | S3：Chrome 按产品的方式启动，渲染进程在自己的用户命名空间里，`seccomp=2`、`NoNewPrivs=1` |
| `after-desktop-s4.log`、`../shots/after-desktop-s4-1280x720.png` | S4：桌面页连上真实桌面。**用的是没合入的分支 `fix/desktop-page-layout` 的构建**，main 上的桌面页仍是空白 |
| `rebuild-redacted.log`、`rebuild-toolchain-firstboot.log` | 12-13 23:38 的首启：GitHub 连不上，出口核心没装上；Claude 的安装地址返回网页，被拒绝执行 |
| `ci-n8.log` | 主会话在本机跑的 `scripts/ci.sh`（`CI_EXIT=0`） |
| `mutation-r8/`（`runs8.sh`、`drive-r8.sh`、`under-alarm.sh`、`SUMMARY-r8.txt`、每个变异体的 `.out`） | 主会话自己的变异运行：33 个变异体，全部红在点名的测试上 |

**不要读的几份**（无效，留着只是为了说明错在哪）：`after-channel.log`（第一版修复时的
通道对照，传输层当时还是 `limactl shell`）；`after-watchdog-ab.log` 和
`after-watchdog-ab-run1.log`（第一版那两轮量到的是第二版还活着的守护进程）。

主会话自己认为**证据不足**的地方：

- **F-152 只有读源码的守护测试。** 要卡住 `limactl list` 才能做行为验证，没做。
- **Lima 的开机自检在钩子下失败的样子没有看到**：实测带着钩子照常开机（8 秒就绪）。
  主会话认为它最坏是自毁，请独立判断。
- 第 6 轮提的「到点放弃的推送之后，客体里还在跑的脚本会不会把过期材料写回去」，主会话
  **仍然没有验证**。
- F-146 的租期到期、硬上限、熔断在被拖住时的路径，和工作台到点放弃，仍然只有单测。
- 变异里的 `q1`（去掉 `--norc`）在 macOS 上只被读源码的守护测试拦下；执行测试要 Ubuntu
  那种为 sshd 编译的 bash 才能拦，本机拦不住。
- 修复面比第 6 轮建议的大（第 6 轮列了登录 shell 和 `PermitUserRC` 两处，主会话另加了钥匙
  文件收归 root、传输层、工作台的 bash、`up` 探针的子进程）。面越大，漏得越多。

## 范围（按顺序做）

### A. 这一批修复：复核，并重做变异

1. **通道归 root 所有**（`fd37b6f`，`crates/creance-vm/src/provision.rs` 里
   `# N8 CHANNEL OWNERSHIP` 那一段）：
   - 首次开机的次序：供给脚本跑到这一段时，会话用户的 `~/.ssh/authorized_keys` 一定已经在了
     吗（它由 cloud-init 的 `users:` 写）？如果不在，root 持有的副本不会生成，
     `AuthorizedKeysFile` 那一行也不会加，这一次开机里 sshd 读的还是会话用户自己的文件。
     主会话在一台真实首启上看到的是对的（副本 1 行、配置片段齐全），但没有验证次序有保证。
   - 副本是从会话用户的文件里抄出来的（只留「类型 + 公钥」两段）。会话用户今天往自己的
     文件里加一把别的钥匙，下一次开机就会被抄进 root 持有的副本。客体里的会话用户本来
     就是 agent 自己，但 sshd 的端口映射在宿主的回环上——请判断这算不算一条新通路。
   - 抄写用的是 `cat > "$OWNED_KEYS.new"` 再 `cat … > "$OWNED_KEYS"`，不是原子替换；
     `awk` 的类型白名单里没有证书行。读一半的时候是什么。
   - `00-creance.conf`：sshd 对多数关键字是「先读到的说了算」，`Include` 在前，所以片段
     应当赢——请核对 Ubuntu 24.04 的 `sshd_config` 里 `Include` 的位置，以及
     `AuthorizedKeysFile`、`PermitUserRC`、`PermitUserEnvironment` 是否都属这一类。
   - `sshd -t` 通过之后 `systemctl reload ssh.service … || true`：Ubuntu 24.04 的 sshd 是
     `ssh.socket` 按需拉起的；服务还没起来时 reload 失败被吞掉，旧配置会用到什么时候。
   - `usermod -s /bin/sh`：Lima 的 `limactl shell` 照样发 `/bin/bash -l -c`（主会话实测）；
     这一层读的是会话用户的 `~/.profile`、`~/.bashrc`。产品自己已经不走它，但
     `creance shell`、`creance claude` 还走。请判断把这两个入口留在那条通道上是否可接受。
2. **传输层**（`084e1ca`，`crates/creance-vm/src/vm.rs` 的 `guest_command`、`feed_script`、
   `guest_script_within`、`guest_script_ok_within`、`ended_well`、`lima_instances`、
   `bounded_output`、`ssh_target_until`）：
   - `ssh` 没有带 `-F /dev/null`：宿主用户自己的 `~/.ssh/config` 和 `/etc/ssh/ssh_config`
     里，命令行没有用 `-o` 覆盖到的关键字（`ProxyJump`、`SetEnv`、`SendEnv`、
     `PermitLocalCommand`、`Match` 块……）仍然生效。宿主用户在威胁模型里是可信的，但请
     独立判断要不要钉死。`strip_env` 去掉了哪些变量，够不够。
   - 预算：`until` 在找客体之前就起算；`bounded_output` 每 50 毫秒轮询一次；到点杀的是宿主
     这一侧的进程，客体里的脚本还会跑完。推送脚本的这一条见下面第 3 点。有没有僵尸进程、
     不退出的线程、被丢掉的输出。
   - `ended_well`：被信号结束算失败；`status: None` 不可达但仍然报错。
3. **材料落盘**（`084e1ca`，`crates/creance-gate/src/gate/core.rs` 的 `landing`、
   `push_material`；`probe.rs` 的 `SessionGuest::push_material`）：
   - 脚本形状是「写进去 → 回读一致 → 才跑后面那一步」。回读和转发器真正去读之间还有一段
     时间，而 `$HOME` 归会话用户所有（软链、替换都做得到）。主会话认为这里的上限是
     「会话用户伪造自己的转发器配置」，而地址口令本来就是它自己的文件里的东西；请判断。
   - 第 6 轮的问题还在：到点放弃的推送，客体里的脚本之后跑完，会不会把过期的材料写回去
     （关闸之后，或者地址和口令已经换了之后）；写回去了靠什么纠正。
   - 「同一时刻每种材料只送一份」的槽位，在 `Weak` 升级失败、panic、线程提前返回时是否
     一定交回。
4. **工作台起的 bash**（`crates/creance/src/serve.rs` 的 `guest_exec`、`answered`）：
   `env -u SSH_CLIENT -u SSH2_CLIENT /bin/bash --norc -s`——`BASH_ENV` 没有清，靠的是 sshd
   不读用户环境文件。在还没补上 N8 配置片段的老环境上（下一次开机之前）是什么样。
5. **`up` 的防线探针**（`03c4490`，`crates/creance-vm/src/gateprobe.rs`）：
   - 除了 `bash --norc`，这一段还起了 `timeout`、`ping`、`grep`、`cmp`、`id`：查找路径、
     会不会读会话用户的东西。
   - `CREANCE_STAMP`、`CREANCE_RULES` 两个环境变量能把读的文件指到别处。会话用户现在还有
     没有办法给 sshd 的会话设置环境变量（`~/.ssh/environment`、`~/.pam_environment`、
     `LC_*`、`PermitUserEnvironment`）。
   - 请专门找一遍：**产品在客体里起的、会读会话用户文件的子进程**，还有没有第四处。主会话
     找到了三处（`limactl shell` 那一层、传输层、探针里的 `bash -c`），是靠实机对照才找全的。
6. **F-152 的预算值**：闸门材料同步 5 秒、工具链审计 20 秒、其余 30 秒、逃逸测试 120 秒。
   慢机器、刚开机、桌面（Xvnc）第一次起来的时候够不够；不够时用户看到的是什么。
7. **F-154 安装脚本**（`crates/creance/src/agents.rs` 的 `installer!`）：一次性文件、首行
   是不是 `#!`、退出时删文件。检查和执行之间文件能被同用户换掉（同身份，没有边界）——
   请判断网页被换成脚本的这条路还成不成立。
8. **F-155**（`serve.rs` 的 `answered` 和它的两处测试）：值测试和调用点的守护是否足够；
   「客体在 N 秒内没有答复」会不会在别的路径上又被吞掉。

### B. 第 6 轮记下、这一轮没有动的

- **F-153**（Agent 面板）未修，并进 P1。请判断在那之前它对内部自用的业主有多大的误导。
- **F-147** 未修，下一步就做。
- F-146 的租期、硬上限、熔断路径；工作台到点放弃：仍只有单测。
- 第 6 轮自己列的没做到的事里，`authorized_keys` 的 root 属主能不能被 StrictModes 接受、
  F-150 的端到端，主会话这次在实机上补了（见证据表）；请判断够不够。
- 浏览器的 AppArmor 配置加载失败时没有人知道；serve 的令牌整个生命期不轮换（都不在
  这一批里，只判断有没有变化）。

### C. 不在本轮范围

- 桌面页最小样式（分支 `fix/desktop-page-layout`）和方向 B 并入默认
  （分支 `p1/fold-direction-b`）：都没有合入 main。
- `docs/DESIGN-2026-12-13-DISK-TEMPLATE.md`：只是设计提案，没有代码。想看可以看，不立案。
- 第 6 轮已经给过结论、这一轮没有再动的条目。

## 产出

- `harness/findings/NNN-<slug>.md`，从 156 起编号，同步 `INDEX.md`。
- `harness/state/STATE-r7.md`，以及给业主看的
  `harness/state/SUMMARY-2026-12-14-r7.md`：对「内部自用 / 同事试用 / 外部
  agent」三档分别给出放行、有条件放行或不放行，条件逐条列出；第 6 轮的 F-150 到 F-155
  逐条标明复核结论（已修复且变异确认 / 已修复但证据不足 / 未修复 / 新发现），F-149、F-146
  跟着这一批变动的部分一并复核，并回答主会话交来的证据够不够支撑它的结论。
- 证据放 `harness/tools/r24-delta-03c4490/evidence/`。
- **变异证据要能复核**：每个变异体的证据里写清注入了什么、红的是哪个（哪些）测试。
  主会话的 33 个在 `mutation-r8/SUMMARY-r8.txt` 里有测试名，可以对照，也可以另起。

## 诚实要求

- 不相信提交信息和主会话的「已验证」，逐条复现。
- 测试全绿不是没有漏洞；找不到也要留下检索记录。
- 没验证的写「未验证」，不写成「通过」；因为网络做不成的，写明是哪一步做不成。
- 没有订阅就开不了闸：凡是只能在开闸之后才看得到的行为，如实写「靠主会话的证据」。
- 主会话这一批里有两次对照做错了才发现问题（守护进程被复用、副本找不到代理核心）。
  它现在的证据是改对之后重做的；请判断改得对不对，而不是只看结论。

## 隔离红线（同第 5、6 轮）

- **永不操作 `~/.creance`、`~/.claude-cage`、`~/.lima`**，不停、不删任何不是你创建的实例
  或 launchd 服务。
- 每条 `creance` 命令都带 `CREANCE_CONFIG=/tmp/creance-audit-<slug>/config.json`，禁止裸调。
- 需要真实 guest 时最多同时跑一个 VM（不超过 8 GiB）；用完 `creance stop`，经该 profile
  的 Lima home 执行 `limactl delete`，再删目录。
- 本机没有可供自动化使用的订阅。
- 主会话的隔离环境在 `/tmp/creance-j1-1213`（Lima 实例名以 `creance-j1` 开头），此刻
  **已停机**，不要启动它；只读它 `evidence/` 下的文件。
