# FINDING-168: `close()` 不幂等 × give_up 收闸与 serve 线程收闸的竞窗——epoch 双推进、关闭原因被覆盖、closed 双计

- **编号**: 168
- **严重度**: S5（诊断失真与代际跳跃；无功能后果，一切按 epoch 隔离；方向 fail-closed）
- **攻击面**: C3（gate 看门狗）
- **发现时间**: 2026-12-15（夜审 r9，静态）
- **发现者会话**: r9 夜审（任务书 A.2「收闸」问的执行版）
- **状态**: 待修复（低优先级）

## 复现（必须）

窗口（f1da8a1，core.rs）：看门狗每 tick 在锁内读快照并 drop——

- core.rs:288-290：`let closed/open = inner.state…; drop(inner);`
- 之后做隧道 ensure、材料判断等（不持锁，core.rs:296-507）；
- core.rs:541 重取 `epoch`（又一次短锁）、core.rs:548 再取 `inner`
  计数并在 `tick.give_up` 时 `close_with(&mut inner, WIRE_GIVE_UP)`
  （core.rs:567-569）。

`close()`（mod.rs:311-321）**不检查当前状态**：无条件 `epoch += 1`、
覆盖 `reason`、`counts["closed"] += 1`。serve 侧的关闭在各连接线程上跑
（core.rs:794 `spawn(move || server.handle(...))`）：
`"close"` 动作（core.rs:1091-1104）、proxy-revision 采用
（core.rs:1111）、配置读失败（core.rs:979）等都调 `close_with`。

交错：看门狗在 288 行读到 Open → serve 线程关闸（人 `gate-close`、
节点变更等）→ 看门狗走到 567 行，对**已关**的 inner 再执行一次
`close(WIRE_GIVE_UP)`。后果：

1. epoch 再 +1（跳一代；所有状态按 epoch 隔离，无功能后果）；
2. `reason` 被覆盖成 WIRE_GIVE_UP——明明是人关的，状态里却写「客体的
   网络通路不通，自动修复没有成功」；
3. `counts["closed"]` 再 +1。

反向窗口同样存在：serve 的 grant→open 刚完成（epoch 未变、state=Open），
看门狗按旧快照把这次**新**授权用 WIRE_GIVE_UP 关掉——用户的闸开了 1 秒
就带着一个与事实不符的 reason 关上。

- **期望**: `close()` 幂等（Closed 态下只更新 reason 或直接忽略），或
  give_up 关闸前复核当前状态。
- **实际**: 竞窗内的双重关闭照单全收。既有钉
  `repairs_spent_and_the_guest_still_broken_the_gate_closes_itself`
  的「a closed gate is not closed twice」（gate/tests.rs:3092-3097）只钉
  了看门狗自身不重复收（state 已 Closed → 下一 tick 不进探针块），
  没钉 serve 并发路径（竞窗本质难钉，需在 FakeGuest 里插面向 close 的
  钩子）。

## 根因猜测

close 的调用方都「以为自己第一次关」；把幂等放进 `close()` 一处即可，
但 f402a68 加 give_up 时沿用了 `close_with`，没有收窄状态复核。

## 未验证想法

- 窗口实际宽度：看门狗从 288 行到 567 行之间最坏要过几段无锁工作
  （材料推送是 spawn、不阻塞；窗口估计亚秒级）。未实测触发概率。

## 建议修复方向（供第二天的人参考，非结论）

- `close()` 开头 `if self.state == GateState::Closed { return; }`（或
  只保留新 reason 的语义要业主定）；或 give_up 分支改为在 548 行拿锁后
  复核 `inner.state == Open` 才收。
