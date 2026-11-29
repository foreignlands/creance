# FINDING-124: 租期续约把“同国任意 IP 的一次 trace”当作无限期授权证据：不看锚点/授权时代、无硬上限，控制面 `renew` 也不要求新鲜证据

- **编号**: 124
- **严重度**: S2（安全：死手开关被弱证据无限延期，授权语义被实质削弱）
- **攻击面**: C3/G3（gate 状态机与 Go 授权对齐）
- **发现时间**: 2026-11-29T16:10:00Z
- **发现者会话**: night-audit-2026-11-29/T2
- **状态**: 待修复

## 复现（必须）

```sh
nl -ba crates/creance-gate/src/gate/core.rs | sed -n '381,455p'
nl -ba crates/creance-gate/src/gate/core.rs | sed -n '760,805p'
nl -ba crates/creance-gate/src/gate/mod.rs | sed -n '1,90p'
```

关键事实：watchdog 每 500ms 一个 tick，`evidence_ticks >= 60` 才采样（30s 节奏）；`evidence_verdict` 只比较 `exit_country`，同国不同 IP 返回 `None` 并进入续约；通过后 `opened_at = Some(Instant::now())`。采样循环只看 `Instant` 顺序，不记录样本属于哪次授权/check_id/report 时间。`renew` 控制命令只要求 state=Open 且 report_id 匹配，然后同样重置 `opened_at`。

- **期望**: 续约应由当前授权窗口内的新鲜、锚点一致的证据挣得，并有绝对寿命上限；陈旧证据或跨授权证据不可续约。
- **实际**: 只要 trace 国别相同，即使 IP 漂移、corroboration 丧失也只计数不关闸；续约可无限重复，无 24h/班次硬顶。`renew` 本身零证据，仅 report_id 匹配即延期。

## 根因猜测

`crates/creance-gate/src/gate/mod.rs::evidence_verdict` 被设计成只定罪国别漂移；`core.rs` 续约块只检查 verdict 为 None，没有把样本时间与 report/check_id/授权代际绑定，也没有 `granted_at + max_age` 上限。Go 对齐文档中 “Renew 重授权 + 24h 硬顶” 仍缺。

## 未验证想法

真实上游节点在同国 IP 池内漂移时是否常见未量化；这不是触发条件漏洞，而是授权语义削弱。

## 建议修复方向（供第二天的人参考，非结论）

把续约证据绑定到 report/check_id/授权代际与采样完成时间；同国 IP 漂移至少降级为要求重新确认或缩短租期；引入绝对授权寿命；`renew` 控制命令应重新执行或引用新鲜证据而不是直接重置 `opened_at`。
