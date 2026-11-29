# FINDING-125: 出口证据状态机在 close 后不清场：陈旧 sample 可跨过 close/reopen 被下一授权消费，熔断与续约在同一 tick 内顺序矛盾

- **编号**: 125
- **严重度**: S4（正确性/安全边界：可导致错误续约或原因覆盖，需特定时序）
- **攻击面**: C3（gate 状态机）
- **发现时间**: 2026-11-29T16:10:00Z
- **发现者会话**: night-audit-2026-11-29/T2
- **状态**: 待修复

## 复现（必须）

```sh
nl -ba crates/creance-gate/src/gate/core.rs | sed -n '100,150p;360,455p'
python3 - <<'PY'
p='crates/creance-gate/src/gate/core.rs'
s=open(p).read()
print('close clears result?', 'result = None' in s[s.find('pub fn close'):s.find('pub fn close')+800])
print('fuse before stale consume ordering:', s.find('代理核心不可达') < s.find('ev.result.take()'))
print('sample consume gated on post-close state?', 'state == GateState::Open' in s[s.find('ev.result.take()'):s.find('ev.result.take()')+1800])
PY
```

- **期望**: close 应作废未完成/未消费证据；状态已 Closed 后不得再消费旧样本续约；熔断原因不应被后续租期逻辑无意覆盖。
- **实际**: `close()` 只清 `opened_at/report/check_id`，未清 `EvidenceState.result/in_flight`，`evidence_ticks` 也是 watchdog 局部变量且不随 close 重置。watchdog 在 tick 开头快照 `open`；即使核心熔断先把状态关成 Closed，同 tick 后半仍按旧 `open` 快照消费样本，可执行 `opened_at = now`。后续租期分支还可能再次 close 并覆盖熔断原因。

## 根因猜测

`crates/creance-gate/src/gate/core.rs` 把证据生命周期挂在 watchdog loop 而非授权 epoch；消费结果时没有重新读取/校验 `inner.state`、report_id 或 check_id。

## 未验证想法

未做真实 Gate 时序动态复现；但控制流顺序和清场缺失是源码可直接判定的确定性事实。

## 建议修复方向（供第二天的人参考，非结论）

close 时清空 `result/in_flight` 并重置采样 tick；每个样本携带授权代际/check_id，消费前重新锁定并确认 state/report 仍匹配；同一 tick 内熔断后跳过后续证据消费，或把 evidence consume 移到状态快照之后重新评估。
