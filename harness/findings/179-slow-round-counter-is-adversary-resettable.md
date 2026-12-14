# FINDING-179: F-173 的 slow 计数可被同一个会话用户复位——「反复很慢」的点名文案可以无限期不出现

- **编号**: 179
- **严重度**: S4（观测/呈现语义仍可被环境内进程操纵；无越权出网、无 containment 破坏）
- **攻击面**: C3/gate 看门狗/F-173 修复面（`ProbeState::slow` 的复位臂）
- **发现时间**: 2026-12-15T03:50:00Z
- **发现者会话**: r11（audit/2026-12-15-r11）
- **状态**: 待评估（与 D11 同族：接受现状要写明「点名也是对手可控的」）

## 复现（必须）

静态代码路径（`4ba31ed`，`crates/creance-gate/src/gate/probe.rs:538-544`，tick 判定段）：

```rust
let was_a_fault = self.confirming(epoch);
if observed.verdict == GuestVerdict::Slow {
    if was_a_fault { self.slow = Some((epoch, self.slow_rounds(epoch) + 1)); }
} else if observed.verdict == GuestVerdict::Route {
    self.slow = Some((epoch, 0));          // ← 计数清零
}
```

会话用户的博弈（与 r10 F-173 同一套权限，全部它自己的）：在**普通探针**在场时放开核心
（数据面 5 秒内走通 → 判 `Route` → 计数清零，wire 同时回到 ready），再回冻结/放开的
老博弈。每一轮「普通探针放开一次」代价约 30 秒（policy.every=30 tick×500ms），

- **期望**: F-173 想让「连续 3 轮 fault→slow」这一形状被说出来；那么「形状还在」时文案
  应当稳定指名。
- **实际**: 对手把计数钉在 0-2，「连续 N 次」的点名文案永不出现；wire 在
  ready → 「时断时续…可能是下载…」 → 「正在确认」之间循环。对手得到的：点位名被抑制，
  且复位轮里 wire 显示 ready（连「很慢」都藏掉一半时间）。
- 旁证：主会话实机博弈日志（`/tmp/creance-j1-1213/evidence/wire-n11-n11.log` game 段）
  证明「普通探针报 noroute、复核探针报 slow」的时序控制是确定性的；复位只是把其中
  「普通探针冻核心」一步换成「放开」，同类的进程可见性已实证。

## 根因猜测

这不是实现偏离设计——`Route` 清零有单元测试钉着
（`a_fault_that_keeps_coming_back_as_slow_is_counted_and_then_said` 末段
「A path that answers within the short wait is itself again: the count starts over」），
是**设计本身**把「计数」当成了不可博弈的量。和 streak（`said_in_a_row`）一样，
任何「连续 N 次」判据在对手与探针同 uid、且判定完全由探针往返决定时都可被重置。
F-173 的修复把断言原因的文案换成了描述形状 + 点名怀疑方向，但触发点仍然是计数。

## 未验证想法

- 实机没有跑过「复位轮」混合进博弈的序列（本轮无订阅开不了闸；上面的推理全部
  静态 + r10/r11 已实证的时序控制外推）。
- 计数跨 `Unreachable` 间隙不清零、也不增长：gap 前后两轮 slow 在文案里都算「连续」，
  严格说「连续」两个字在探针长期无答案时也轻微失真（低危，未实证具体序列）。

## 建议修复方向（供第二天的人参考，非结论）

若业主要让点名更接近不可博弈：判据从「计数」换成**时长**——「本授权内 wire 处于
slow/确认循环的累计时长」或「首次 slow 至今」，对手复位计数也得让通路真的连续走通
（那时 wire 本来就是 ready，语义自洽）。成本：又一处状态与文案改动。不修也可以，
但 D11/173 的「接受现状」表述应加一句：点名文案的出现与否由对手的勤勉程度决定。
