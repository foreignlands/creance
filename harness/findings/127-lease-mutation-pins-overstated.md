# FINDING-127: 36622ca 的五个“续约变异会红”声明不成立：只有删除续约与判前续约红；错误样本续约、定罪后续约、移除无基线门三类行为变异全绿

- **编号**: 127
- **严重度**: S5（质量：守护/测试强度不足，需代码变更才触发；无运行时直接路径）
- **攻击面**: C3/变异钉质量
- **发现时间**: 2026-11-29T16:10:00Z
- **发现者会话**: night-audit-2026-11-29/T2
- **状态**: 待修复

## 复现（必须）

```sh
sed -n '1,220p' harness/tools/t2-lease-mutations/run.py
cat harness/tools/t2-lease-mutations/results/SUMMARY.txt 2>/dev/null || true
```

工具在 `/tmp` 副本逐枚注入变异、跑 `cargo test -p creance-gate`，不触碰仓库源码。实测矩阵：m1 删除续约行使 `passing_sample_renews_open_lease` 与 `renewal_source_pins` 红；m2 错误样本也续约全绿；m3 定罪 close 后也续约全绿；m4 移除 `has_baseline` 采样门全绿（只剩 unused warning）；m5 verdict 前插入续约被 `renewal_source_pins` 红。即五枚中三枚行为变异可全绿。

- **期望**: 提交说明声称的五枚变异每一枚都至少使一个测试或 pin 变红。
- **实际**: m2/m3/m4 全绿。m2 揭示 `failed_sample_does_not_renew_lease` 只等“最终 Closed”，其 3s deadline 允许被续约后的 2.5s deadline 也通过；m3 揭示定罪测试不看 `opened_at`；m4 揭示无基线测试没有证明采样器真的开火，真实 sampler 超时/失败时结果与“未采样”不可区分。仅 m1/m5 红，其中 m5 主要靠脆弱文本顺序 pin。

## 根因猜测

`convicting_sample_closes_instead_of_renewing` 只看关闭与原因，不看 `opened_at` 是否被重置；`renewal_source_pins` 是脆弱文本顺序/子串钉，不是 AST 或行为钉。

## 未验证想法

无。

## 建议修复方向（供第二天的人参考，非结论）

行为测试在定罪后显式断言 `opened_at` 未更新（或 lease deadline 未变），并把源码 pin 改成关键块结构/分支级 pin；提交说明只列实际跑过的变异矩阵。
