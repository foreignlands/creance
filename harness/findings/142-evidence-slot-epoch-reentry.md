# FINDING-142: 租期证据槽的 epoch 防线被 close_with 的重打标击穿——关闸在途的旧采样会以新代际身份入判

- **编号**: 142
- **严重度**: S4
- **攻击面**: C3（gate 状态机）/ G3（租期）
- **发现时间**: 2026-12-13T08:40Z
- **发现者会话**: r4-night（audit/2026-12-13 @ `7cd94f5`）
- **状态**: 新发现（22101b3 租期重做引入的防线自伤）

## 复现（必须）

```sh
# 在 /tmp 工作区副本上运行（工具含变体注入器）：
sh harness/tools/r21-delta-7cd94f5/run_mutations.sh probe
# 或直接在副本工作区：
cd /tmp/creance-audit-r4/mut/ws && \
  CARGO_TARGET_DIR=/tmp/creance-audit-r4/mut/target \
  cargo test --locked -p creance-gate --lib -- stale_sample_after_close_reenters --nocapture
```

- **期望**: `EvidenceState.epoch` 的契约注释（`crates/creance-gate/src/gate/mod.rs:362-364`）——
  「a sample that lands after a close/re-open must never renew (or convict) the new
  authorization」。上一代授权的在途采样（DE 漂移出口）落入新一代（基线 JP）后必须被丢弃，
  新闸保持 Open。
- **实际**（`--nocapture` 输出，逐字）：

  ```
  probe: launch_epoch=0 reopen_epoch=1 state=Closed reason=出口证据漂移：JP → DE
  assertion `left == right` failed: stale pre-close sample must not convict the
  new authorization (reason: 出口证据漂移：JP → DE)
  ```

  关闸时在途的旧采样（launch_epoch=0）在重授权后（reopen_epoch=1）被当作**当前代际**
  证据消费，把刚授权的新闸直接判死。

## 根因猜测

三处联合造成（均在 `crates/creance-gate/src/gate/core.rs`，7cd94f5 行号）：

1. `close_with`（:11-20）在 `inner.close(reason)`（epoch += 1，mod.rs:274）**之后**把
   证据槽重打标 `ev.epoch = inner.epoch`（:18）——等于宣布"槽里此刻及此后写入的一切都属于
   新代际"。但异步采样线程（:539-556，10s 预算）可能恰在关闸前发射、关闸后才写入
   `result = Some(result)`（:554）；写入路径不携带任何代际标记，`EvidenceState` 只有一个
   共享的 `epoch` 字段，被 :18 覆写成新值。
2. 消费点（:456-461）`ev.result.take()` 后用 `ev.epoch != inner.epoch` 判代际——而
   ev.epoch 已被 :18 改成 inner.epoch，比较恒等，防线失效。
3. 采样发射点（:533-536）在发射时把 ev.epoch 设为当时 inner.epoch——这是唯一一次"结果属于
   哪一代"的记录；它存槽里而非随 result 走，close_with 一覆写就丢。

生产时序：租期到期/熔断/硬顶/手动 close 时有 ≈10/15 的概率恰有采样在途（15s 一次、预算 10s）；
闸主（gate-open 流程）随后秒级 re-check+re-grant → 迟到的旧样本落到新代际：
- 旧样本国别/政策漂移 → **新授权被旧世界的证据判死**（实测形态，fail-closed 方向的可用性损伤，
  每次关闸-换节点-重开循环至少误杀一次，直到在途样本耗尽）；
- 旧样本恰好通过 → 新授权白得一格 streak（>=2 才续约，影响仅提前 ~15s，硬顶仍 30min 兜底）。

 containment 不受影响：采样线程是宿主侧的，guest 无法注入 result；危害限于租期证据机的
 判词正确性（误判 + 与自身注释契约矛盾）。

## 未验证想法

- 两个采样线程叠加（一个旧代际迟到 + 一个新代际正常）能否让 streak 在 1 tick 内到 2 ——
  发射门 `!ev.in_flight` 与 close 的 `in_flight=false` 复位理论上允许，未构造。
- macOS/Lima 真机 + 真核心下复现自然时序（本验证是单测级确定性注入，注入路径与生产
  spawner 写入是同一行代码形态）。
- `evidence_verdict` 用新代际 recorded/report 判旧样本是否还有其他组合学上的错配
 （例如旧样本 IP 恰在新政策白名单内 → 免罪入账）。

## 建议修复方向（供第二天的人参考，非结论）

- 结果自带代际：把 `result` 改成 `(u64, Result<...>)`（发射时的 epoch 随行），消费点比对
  随行 epoch 与 inner.epoch；`close_with` 只清槽、不再覆写 ev.epoch（或干脆删掉 ev.epoch
  字段，让 epoch 只活在 result 元组里）。
- 或最省：`close_with` 里 `ev.epoch = inner.epoch` 之后再把 spawner 写入改为
  `if !g.shutdown ...` 且写入前先抢 evidence 锁比对"槽仍在飞行代际"——但共享槽 + 迟写
  的结构不收敛，推荐前者。

## 证据

- `harness/tools/r21-delta-7cd94f5/probe_epoch_reentry.rs`（探针测试全文）
- `harness/tools/r21-delta-7cd94f5/run_mutations.sh`（变体注入器，probe 变体）
- `/tmp` 运行输出已摘录于上；变体矩阵其余结果见 FINDING-143。
