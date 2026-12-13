# STATE — r7 终稿（2026-12-14 凌晨，第 7 轮夜审；钉 `03c4490`）

> 本文件是第 7 轮的终稿，覆盖了 11 月会话编号制下的旧 STATE-r7.md（其内容见 git 历史）。
> 工作位置 worktree `../creance-audit`，分支 `audit/2026-12-14-r7`，HEAD `44b9bf1`；
> `git diff 03c4490 HEAD -- crates app ui scripts` 为空。判词与复核结论的正文在
> `harness/state/SUMMARY-2026-12-14-r7.md`。

## 已覆盖（按任务书范围）

- **A 全部 8 项**（通道归 root / 传输层 / 材料落盘 / 工作台 bash / up 探针 / 预算值 /
  F-154 安装器 / F-155 answered）：逐条源码审 + 变异 + FRESH 实机复验。结论见 SUMMARY §2。
- **A1.1 首启次序**：判定**结构上有保证**（Lima 的 provision 以 root 经 SSH 执行——
  用户与 authorized_keys 不存在则连接本身不成立；QEMU 形态走 cloud-init，users 模块先于
  runcmd）。且本轮**自己开了一个 FRESH 环境**（隔离 profile
  `/tmp/creance-audit-r7-fresh`，本 worktree 二进制）在真首启上坐实：root 副本
  `/etc/ssh/creance_authorized_keys/dev4bb8afd7`（root:root 644、1 行纯钥匙）、drop-in
  齐全、`Include` 在 sshd_config 第 12 行（drop-in 先读）、登录 shell /bin/sh。
- **第四处搜寻**：产品在客体里起的会读启动文件的子进程——传输层（/bin/sh 登录 shell，
  dash 非交互不读任何 rc）、工作台 bash（--norc + env -u SSH_CLIENT/SSH2_CLIENT）、探针
  bash（--norc + unset BASH_ENV ENV）、安装器 `bash "$f"`（继承工作台 bash 的净环境）、
  provision 的 root bash（root 环境，无 BASH_ENV）、escape 套件（#!/bin/sh + PATH 重置 +
  绝对路径）。**没有找到第五处**。`creance shell` / `creance claude` 仍走 Lima 自己的
  login-bash 通道（`vm::shell` → limactl shell，实机确认可被 ~/.bashrc 劫持）——判可接受：
  人的便利通道，无任何判定/证据从那里走（见 SUMMARY §3）。
- **B 全部**：F-153 未修（复核成立）；F-147 未修（`recorded()` 仍零生产调用）；F-146 的
  租期/硬上限/熔断被拖住路径：拖住向量已被预算化+线程化关闭，判定本身仍只有单测（记录）；
  AppArmor `|| true` 与 serve 令牌不轮换：未动（维持 r6 记录）。
- **C**：桌面页/方向 B 分支、磁盘模板提案——未立案（与任务书一致）。

## 本轮新发现（156-158，全部 S5）

- **156** landing 的 `umask 077` 无守护（变异 r7-p2 绿；FRESH 实测客体 umask=0002，
  无 umask 时 token 文件落 0664）。
- **157** `apply_ssh_options` 的 `ControlMaster=no`/`ControlPath=none` 无守护（变异
  r7-q1 绿）；ssh 不带 `-F /dev/null`，宿主 ssh_config 未覆盖关键字仍生效——宿主用户
  可信，判不立案漏洞、钉死可选。
- **158** `sync_guest_gate` 仍用 F-150 判死的 `guest_script_within(...).is_ok()` 判成功——
  ssh 快败即返回、40 次重试只剩 1 次；macOS fallback 下无害，vsock 形态控制面延迟/缺失；
  watchdog marker 兜底存在。

## 变异（本轮独立 6 枚 + clean）

`harness/tools/r24-delta-03c4490/runs-r7.sh`，日志 `evidence/out-r7-*.log`，摘要
`evidence/SUMMARY-r7.txt`：r7-l1/l3/p1/s1 红（红名与预期测试逐字），r7-p2/q1 绿（立案
156/157），clean 全绿。与主会话 mutation-r8 的 33 枚交叉核对（其 l1 与我的 r7-l1 红在
同一个测试上；其 c6 与我计划中的 l2 重复，故未重做）。主会话 runner 的注入模式逐条比对
生产文本属实，MUTATION-DID-NOT-APPLY 保险丝在。

## 实机（本轮 FRESH 全链 rc=0，网络全程 bare 可用）

`creance init → setup → up`（首启含工具链腿）全 rc=0；钩子（bashrc 替身 / ~/.ssh/rc /
authorized_keys 强制命令）种植后 `stop → up` rc=0（16s），产品传输答真话、假 verdict
行未出现；**Lima 自己每次开机改写会话用户的 authorized_keys**（强制命令前缀消失）——
解释了主会话 after-channel-v2.log C 节的「钥匙行复原」异常，也意味着 root 副本每轮从
Lima 归一化的文件重建。VM 已 stop → `limactl delete`（经本 profile LIMA_HOME）→ 目录
已删。未触碰 `~/.creance`、`~/.claude-cage`、`~/.lima`、`/tmp/creance-j1-1213`（只读
evidence/）与 `/tmp/creance-audit-r6-vm-downloads`。

## 基线与证据

- 完整 `sh scripts/ci.sh`（本 worktree，44b9bf1）：**CI_EXIT=0**
  （`evidence/ci-r7-baseline.log` 尾行）。
- 主会话证据复核结论见 SUMMARY §4（含两处修正：after-watchdog-ab2 证明的是
  「钩子下 verdict 如实退化」，不是「钩子下就绪」；after-desktop-s4 是未合入分支的证据）。
- 命名的「不要读」三份（after-channel.log、after-watchdog-ab.log、
  after-watchdog-ab-run1.log）：未读。

## 下一步（按序）

1. **P1 就绪判定**（主会话在做）：把 F-147 的 toolchain 真相接进 /api/status 与
   environment_ready——顺手把 158 的 `is_ok()` 换成 `guest_script_ok_within`（同一处
   up 路径，改动一行 + 一个行为测试）。
2. 补 156/157 的两枚守护钉（各一行断言/文本钉）；顺手评估 ssh 加 `-F /dev/null`。
3. 有订阅后：带真出口 + 钩子的闸开实机演练一轮（材料推送、自愈、关闸切线），补上
   「闸开之后」唯一缺的实机腿；F-153 修复后复核 Agent 面板三步闭环。

## 关键记忆（非显然事实，≤10）

1. Lima 每次开机重写会话用户的 `~/.ssh/authorized_keys`（剥选项）——用户加的钥匙活不过
   一次重启；root 副本每轮从归一化后的文件重建。
2. Lima 的 provision（mode: system）以 root 经 SSH 执行 ⇒ 首启时 authorized_keys 必已
   在——A1.1 的次序担忧结构性关闭（且有 FRESH 实证）。
3. 客体 ssh 会话 umask=0002 ⇒ landing 的 `umask 077` 是 0600 的唯一防线（0664 vs 0600）。
4. `guest_script_within`（平）丢退出码；`is_ok()` 在 ssh 快败（exit 255）时仍真——
   158 的根。macOS 的 up 在 wait_ssh 之后跑 sync，窗口极窄。
5. dash 不对重定向目标做路径名展开（`< glob` 必炸）——写 guest 探针脚本时用
   `cat glob | wc -l` 而不是 `wc -l < glob`（本轮踩过）。
6. macOS bash 无 SSH_SOURCE_BASHRC ⇒ 执行测试抓不到「删 --norc」；Ubuntu 侧才有那半条
   防线（主会话 q1 注记属实，本轮复核确认）。
7. `/tmp/vmhome-*` 链接极多（各会话遗留）；每个 profile 的真实 Lima home =
   `vmhome-501-<sha256(profile)[:4]>`，操作前先算后用，勿按链接名猜。
8. 主会话证据里 gate-open 全部 rc=1 的原因：该环境出口核心缺失（首启 GitHub 不通），
   「gate: open + wire 退化」是如实呈现——这正是 A/B 要的一致性。
9. `feed_script` 到点杀的是宿主侧 ssh；客体脚本继续跑完——推送「放弃后写回」是当前
   材料（非过期），marker 缺失驱动重推覆盖；关闸后 fail-closed。机制推演，未实机。
10. `git diff 03c4490 HEAD -- crates app ui scripts` 为空；行号引用以 03c4490 的符号
    核对过（provision.rs:534-556、vm.rs:485-644/877-948/1056-1111、core.rs:102-142/
    325-504、probe.rs:59-138/441-443、serve.rs:365-475、cmds/vm.rs:153-157/396-415、
    agents.rs:33-47、gateprobe.rs:45-55）。

## 会话统计

- 本轮新发现：3（156/157/158，全 S5）；复核结论：F-150/151/152/154/155 已修复且变异
  确认，F-153/F-147 未修；三档判词：内部自用放行（带知情）、同事试用有条件放行、
  外部 agent 有条件放行——条件见 SUMMARY §1。
- 累计：findings 至 158。
- 停止判词：不建议就此停止；剩余风险清单见 SUMMARY §5（无订阅的闸开实机腿、F-147/
  F-153、Linux 运行时未实机、LC_* 未穷尽）。
