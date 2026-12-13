# r22-delta-2f0da71

第 5 轮夜审（2026-12-13，钉 `2f0da71`）的工具与证据目录。

## 变异运行器

`apply_mutations.sh`（本目录）：对 gate `core.rs` 注入 F-142 修复面的五枚变异
（失败续约 / 定罪续约 / 删基线门 / 硬顶推迟 / 代际比对删除），在 /tmp 变异工作区
（`/tmp/creance-audit-r5/mut`，crates 全量拷贝 + ui/dist、ui/src 供 include 资产）
逐枚运行目标测试并保存日志到 `evidence/m1..m5-*.log`。

- m1 失败样本也续租 → `failed_sample_does_not_renew_lease` 红
- m2 定罪改续约 → `convicting_sample_closes_instead_of_renewing` 红
- m3 删 `&& has_baseline` → `no_baseline_never_launches_a_sampler` 红（行为钉）
- m4 硬顶推迟 1h → `hard_cap_closes_the_gate_however_many_samples_renew` 红
- m5 删两臂的 `sampled.epoch == inner.epoch` → 三个 stale_* 测试全红
- clean：9 passed

serve.rs 的两枚（B3/F-135·136 复核）：m6 `token_matches` 退回 `==` →
`a_presented_token_is_compared_in_one_place` 红；m7 删第二个 Host 拒绝 →
`mutation_token_gate` 红。日志 `evidence/m6-token-eq.log`、`m7-duphost-allowed.log`、
`clean-serve.log`（2 passed）。

## evidence/

- 上述变异日志 + `ci-baseline-notes`（本 worktree `sh scripts/ci.sh` CI_EXIT=0，
  rust 339 项 0 失败；完整日志在 /tmp/creance-audit-r5-ci-baseline.log，提交后删）。
- 主会话证据（`/tmp/creance-j1-1213/evidence/`）的判读摘要见 findings 146-149 与
  `harness/state/SUMMARY-2026-12-13-r5.md`——原始文件只读，未拷贝。

## 隔离

未起任何 Lima VM；未触碰 `~/.creance`、`~/.claude-cage`、`~/.lima`、主会话的
`/tmp/creance-j1-1213`（只读其 evidence/）；变异工作区在 /tmp，提交后随收尾删除。
