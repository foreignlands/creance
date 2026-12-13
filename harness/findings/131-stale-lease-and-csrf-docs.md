# FINDING-131: 0.10 语义变化后 harness/文档仍用旧论据：serve CSRF 被写成“端口精确匹配正确”，多处风险上限仍写“90s 租期有界”

- **编号**: 131
- **严重度**: S5（质量/文档诚实性：陈旧论据会误导后续审计与修复优先级）
- **攻击面**: T6 文档/harness 声明面
- **发现时间**: 2026-11-29T16:10:00Z
- **发现者会话**: night-audit-2026-11-29/T6
- **状态**: 待修复

## 复现（必须）

```sh
rg -n "精确匹配|90s|90 秒|lease 有界|零调用者|分歧定罪" harness docs CHANGELOG.md
sed -n '55,78p' harness/attack-surfaces.md
sed -n '1,35p' harness/state/STATE.md
```

- **期望**: attack-surfaces 与历史 findings 的风险边界应随 36622ca/a9093b5 标注失效或更新；当前状态文件应反映本 worktree 的真实审计进度。
- **实际**: `harness/attack-surfaces.md` E3/F2 仍写 CSRF Origin “精确匹配/全部正确”；G4/F-047/STATE-r8 仍用 `renew` 零调用者与 ≤90s lease 封顶作为有界论据；`docs/QUICKSTART.md` 仍写 “90s 租期”。`harness/state/STATE.md` 停在 R12 “55 findings、建议停止”，而 findings 已到 122+，明显不是当前状态。

## 根因猜测

语义变更只改代码和局部文档，没有grep门禁或“风险边界重算”步骤；历史 findings 的时限性假设没有机器可检索的依赖标记。

## 未验证想法

`docs/THREAT-MODEL.md` 的“分歧定罪”措辞是否完全错误未逐段审定；本 finding 只确认其与同国漂移只计数的现状需要重述。

## 建议修复方向（供第二天的人参考，非结论）

attack-surfaces 追加本轮条目并把 E3/F2/G3/G4 标为“被 a9093b5/36622ca 改变，需重审”；文档中所有 ≤90s 暴露上限改为“续约证据正确性未定”；STATE.md 不再当终稿宣传，或每轮生成带日期文件并在 INDEX 指向。
