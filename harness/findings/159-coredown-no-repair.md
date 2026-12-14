# FINDING-159: 客体单侧断路时 coredown 无修复、熔断只测宿主侧——闸开着、租期照续、无人自愈

- **编号**: 159
- **严重度**: S4（可用性；安全方向 fail-closed 不受影响，定级待业主复核）
- **攻击面**: C3（gate 看门狗/探针）/D 面
- **发现时间**: 2026-12-15（夜审 r8，静态 + 主会话实机日志）
- **发现者会话**: r8 夜审（范围 C 立案；现象为主会话 12-14 夜实机量到）
- **状态**: 待修复

## 复现（必须）

静态链（行号按 0750c79）：

1. `crates/creance-gate/src/gate/probe.rs:269-281`：探针判定落到修复动作的
   match 只有 `NoRoute → 重起客体出口核心`、`NoMaterial → 重推材料`；
   `CoreDown` 与 `Unreachable` 都落入 `_ => None`——**计数后没有任何动作**。
2. `crates/creance-gate/src/gate/core.rs:503-522`（熔断）：`TcpStream::
   connect_timeout(127.0.0.1:proxy_port, 250ms)`——**测的是宿主侧核心监听**，
   不是客体到核心的通路。核心活着但客体侧断了（TUN 规则、ssh -R 隧道、
   客体回环）时，熔断永不计数。
3. 租期续约的出口证据采样（core.rs:700-714）走宿主→核心→出口，同一形态：
   客体侧断路时样本照常通过 → `lease_started_at` 照常重置 → 租期永不到期。
4. 唯一的天然终点是 30 分钟硬上限（`OPEN_MAX`，core.rs:265-270）或人收闸。

实机现象（主会话 2026-12-14 23:33，真出口上开闸连装三个 Agent，
证据副本 `harness/tools/r25-delta-0750c79/evidence/after-install-kiro-opencode-goose.log`）：

- +95s `wire=degraded`、`counts={...,"wire_probe_coredown": 1}`；+105s coredown 2；
- 同期 `gate=open`、租期每十几秒照续（lease_left 48→57→55）；
- 客体侧 `dns=1 https=000`，goose 的 curl 报 `SSL_ERROR_SYSCALL`；
- 事后核对：客体出口核心进程 23:13 启动、断掉在 23:34——**没有重启**；
- 主会话两次都在断掉后十几秒内收了闸，**没有看到它恢复**。

- **期望**: 客体到核心的通路断了之后，或者有修复动作（重起客体核心/重推
  材料/重拉隧道），或者在有限时间内升级（收闸、把状态推到用户面前）。
- **实际**: `wire=degraded`（detail 一行「客体经反向隧道连不到托管核心」）+
  `wire_probe_coredown` 计数递增之外什么也不发生；闸保持 Open、租期照续、
  客体断网，直到人介入或 30 分钟硬上限。

## 根因猜测

`probe.rs:270-274` 的 repair match 与 `core.rs:503-522` 的熔断组成一个
**只覆盖「核心死在宿主侧」的自愈面**：`coredown` 在语义上还覆盖「客体侧
断路」，而这一支没有对应动作。三个反例齐全：

- 客体 TUN 规则/出口核心 wedge：熔断看不到（核心在宿主活着），noroute 修复
  不触发（判定是 coredown 不是 noroute），证据采样照过（宿主→核心正常）；
- ssh -R 隧道客体侧半死（sshd 端口不再转发）：`transport_ready` 只看宿主
  ssh 进程 pidfile（core.rs:41-46），答 true；探针 15s 一次报 coredown；
- 出口节点死：这应该靠证据采样连续失败→租期到期收闸兜底，但若失败样本
  间隔不密（见 161），窗口内闸仍开着。

判定为「安全设计（断了不自己接）」的部分只有 fail-closed 方向——客体出不去
本身不是逃逸；**可用性缺陷成立**：agent 一下载/一抖动就断网，且断网期间闸
还开着、用户看到的是 `wire=degraded` 一行 detail。

## 未验证想法

- 断掉的机理没有实机复现（无订阅开不了闸，红线）；候选：mihomo TUN 在并发
  连接风暴下 wedge、ssh -R 转发通道死后 ExitOnForwardFailure 让重拉的 ssh
  绑不上旧端口而无限抖动、出口/订阅抖动。`after-install-kiro-opencode-goose-2.log`
  第二次连装（隧道 pid 不变、core_pid 不变、全程 ready）说明现象与连接数
  相关而非必然。
- coredown 判定时探针的 5s×2 超时在下载挤压下本来就紧——「断」与「挤」
  目前无法从一次 verdict 区分（与 160/161 相关）。

## 建议修复方向（供第二天的人参考，非结论）

- 给 `CoreDown` 一个预算内的修复动作（重起客体出口核心，同 noroute 的
  RESTART_SCRIPT；核心活着也能被 `pkill -x -u` 杀掉重起），或至少在
  max_heals 用尽后把闸收掉而不是挂到硬上限。
- 熔断加一条端到端腿：探针连续 N 次 coredown（有计数器可用）即视为
  「客体通路断」，触发动作或收闸。
- wire=degraded/coredown 持续超过一个阈值时，在 `/api/status` 的
  readiness（8c23cc1 的新盾牌）上给红色+动作，而不是埋在 wire.detail。
