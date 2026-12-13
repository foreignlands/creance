# FINDING-146: 看门狗线程上的材料推送仍走无界 guest_script——客体一侧即可把租期/硬上限/熔断/关闸切线的强制全部冻结

- **编号**: 146
- **严重度**: S3（可无限阻塞；后果外溢到授权生命周期强制，见下）
- **攻击面**: C3（gate 状态机）/ D 面（guest_script 通道设计）
- **发现时间**: 2026-12-13T16:30Z
- **发现者会话**: r5-night（audit/2026-12-13-r5 @ `2f0da71`）
- **状态**: 新发现（既有代码；F-144 修复（d2ac787）给它的新调用加了预算（`guest_script_within`），但没有动这三处旧调用——`docs/OPEN-ITEMS-2026-12-13.md` 第二节把它记为「可能拖住一个 tick」，实际量级是无界）

## 复现（机制链；本晚网络无法起 VM，未实机复现，见「诚实边界」）

三个调用点都在**看门狗线程自己的循环体里**（`crates/creance-gate/src/gate/core.rs`，行号以 `2f0da71` 为准）：

- `core.rs:310` — gate 材料推送（`~/.creance-gate`，`tcp_port != 0` 分支，关闸也在跑）；
- `core.rs:388` — wire 材料推送（vsock 分支）；
- `core.rs:426` — wire 材料推送（ssh -R fallback 分支）。

三者调用的是 `creance_vm::vm::guest_script`（`crates/creance-vm/src/vm.rs:456` → `feed_script(..., budget: None)`）：

```rust
let Some(budget) = budget else {
    let out = child.wait_with_output() ...   // vm.rs — 无任何 deadline
};
```

`wait_with_output()` 等两件事：进程退出 **和 stdout 管道 EOF**。客体里该脚本的用户是会话用户，
因此同 uid 的任意客体进程可以：

1. `kill -STOP` 住那个 `sh -s`（`limactl shell <instance> sh -s` 在客体里就是一个同 uid 的
   `sh -s`，cmdline 无区分度，`pkill -STOP -x sh` 命中面极大）；或
2. 什么都不用做——脚本里的 `systemctl --user restart … 2>/dev/null`（core.rs:301/308/392/430）
   **继承了 stdout 管道**：systemctl 在 session dbus 上卡住多久，宿主的 `wait_with_output`
   就等多久（sh 先退出也没用，EOF 要等所有写端关闭）。

推送本身有节流（marker 未同步且 `gate_sync_ticks >= 20`，约 10s 一发），所以只要客体持续
让 `sh -s`/`systemctl` 停滞（一个 STOP 循环即可），看门狗线程就**永久停在这一次调用里**。
看门狗线程是串行的，它停了之后以下全部停止工作：

- 租期到期自动收闸（core.rs:211-215）；
- 30 分钟单次授权硬上限（core.rs:205-210，F-124 的头号卖点）；
- 代理核心不可达自动熔断（core.rs:441-459）；
- **关闸后的切线**（core.rs:326-336）：控制通路（accept 线程）照常把 state 置 Closed，
  但把隧道真正拆掉的 `tunnel::stop`/`reap_orphans` 在看门狗循环里——冻结期间宿主报
  closed 而客体出口仍旧活着。owner 的 `stop`/`close_and_remove` 路径不依赖看门狗
  （`crates/creance/src/cmds/vm.rs:373` 客户端直接切线），自动收闸全部依赖。

- **期望**: F-144 修复自己立下的先例——「新加的探测和修复走带超时的版本」
  （`guest_script_within`，PROBE_BUDGET 20s / RESTART_BUDGET 10s，且在独立线程上跑，
  core.rs:495-525）；看门狗的强制职责（收闸/切线）不应被单次客体调用无限挂起。
- **实际**: 上述三处 `budget: None`，宿主进程无限期阻塞，且阻塞点在唯一一个负责强制的线程上。

同一族第二处：`crates/creance/src/serve.rs:355-385` 的 `guest_exec`（工作台 Agent 安装等）
也是 `wait_with_output()` 无界——客体停滞一次安装命令就永久占住一个 serve 工作线程
（MAX_CONNECTIONS=64 的一个槽 + 一个线程）。量级较小，同根因，一并记录。

## 根因猜测

无界 `guest_script` 是 0.5 时代的通道原语；F-144 修复给**自己新加的两个调用**配了预算
（commit message 明说），但没有回收三处旧调用——它们恰好全部落在承担强制职责的
看门狗线程上。`docs/OPEN-ITEMS-2026-12-13.md` 第二节的自评（「可能拖住一个 tick」）
低估了量级：无 deadline 的 `wait_with_output` + systemctl 继承 stdout 管道，
停滞时长由客体单方面决定，可以是一次性的（natural：dbus 卡顿）也可以是持续的（恶意 STOP）。

## 未验证想法

- 实机复现：起一个隔离环境，guest 内 `pkill -STOP -x sh` 循环 + 触发一次 marker 失同步，
  观察宿主看门狗线程（`/api/status` 仍活、租期到点不收闸）。本晚 GitHub/Google 直连不可用，
  无法 FRESH setup，未做——机制为代码级确定（无 deadline 的 wait + 单线程串行）。
- `systemctl --user` 继承 stdout 管道这一点未抓现场（`ls -l /proc/<pid>/fd` 级验证）。
- 后果链第 4 条（closed 而线未切）需要一个「控制通路关闸 + 看门狗已冻结」的时序，未构造。
- 恢复动力学：sh 被恢复（SIGCONT）后循环是否继续、积压的 marker 重试是否风暴——未验证。

## 建议修复方向（供第二天的人参考，非结论）

- 三处材料推送改 `guest_script_within`（预算 10-20s 足够），或把推送挪到独立线程
  （与 probe/restart 同型）——看门狗线程只做状态机判定与短超时 IO。
- `guest_exec` 同样给预算；serve 侧安装是长操作，宜异步化（up 线程先例已在）。
- 结构性选项：把「收闸后切线」做成 control 通路同步动作（close_and_remove 已是），让
  自动收闸也不依赖看门狗线程存活。

## 证据

- 代码定位：`crates/creance-gate/src/gate/core.rs:310,388,426`（调用点）、
  `crates/creance-vm/src/vm.rs:456-500`（`feed_script` 的 `budget: None` 分支）、
  `crates/creance/src/serve.rs:355-385`（`guest_exec`）。
- `harness/tools/r22-delta-2f0da71/evidence/clean-gate.log`（本轮干净基线：看门狗行为测试 9 绿，
  说明正路径无人盯这一面——与 F-143 的教训一致）。
