# FINDING-143: 租期重做的变异矩阵四处不设防——「失败续约 / 删基线门 / 关闸不清证据(半删) / 硬顶永不触发」全部绿过

- **编号**: 143
- **严重度**: S5
- **攻击面**: C3 / G3 / 测试管线（22101b3 修复面的守护缺口）
- **发现时间**: 2026-12-13T08:55Z
- **发现者会话**: r4-night（audit/2026-12-13 @ `7cd94f5`）
- **状态**: 新发现（F-124/125/127 复核的副产品）

## 复现（必须）

```sh
# 每个变体一轮；工作区副本在 /tmp/creance-audit-r4/mut/ws（crates/ 全量拷贝）
for v in mu1 mu3 mu4b mu5; do
  sh harness/tools/r21-delta-7cd94f5/run_mutations.sh $v 2>&1 | tail -3
done
# 对照（被抓住的两个）：
for v in mu2 mu4; do sh harness/tools/r21-delta-7cd94f5/run_mutations.sh $v; done
```

- **期望**: 22101b3 声称以行为测试钉死 F-124/125/127 的修复；按 OPERATOR-PROMPT 的变异纪律，
  每一枚削弱租期语义的变异都应让测试红。
- **实际**（全部在本轮实测）：

  | 变体 | 内容 | 结果 | 为什么漏 |
  |---|---|---|---|
  | mu1 | 采样失败也续约（Err 臂加 `lease_started_at=now`，core.rs:518-524） | **全绿（漏）** | `failed_sample_does_not_renew_lease` 只注入 1 枚失败样本、deadline 3s、lease 1.5s——0.6s 处续约后 2.1s 才关，落在窗口内。该测试容忍 ~2 次续约 |
  | mu3 | 采样发射门丢掉 `&& has_baseline`（core.rs:533） | **全绿（漏）** | 唯一守护是 `prod.contains("has_baseline")` 文本在场（tests.rs:1388）——局部变量仍在，钉继续绿；`no_baseline_means_no_samples_no_renewal` 用 1.5s lease，15s 采样节奏在窗口内根本不开火，行为上无法区分 |
  | mu4b | close_with 保留 epoch 重打标与 in_flight 复位，但**不**清 result/streak（core.rs:14-17 各删一行） | **全绿（漏）** | 行为无测试跨 close 续 streak / 消费关闸前落地的 result；文本钉 `= false;` 计数（tests.rs:1298）只盯 in_flight 那一行，mu4b 不动它 |
  | mu5 | 硬顶永不触发（core.rs:192-197 整块 `if false {}`，实测应用成功） | **全绿（漏）** | 30min 真实时钟无法进 CI 可以理解，但现有补强只有 status 数学测试（tests.rs:1750+，只算 `lease_remaining_s`）——`open_for_s ≥ max_open_s 必收闸` 这条 22101b3 的头号卖点（F-124 硬顶）没有任何行为或结构钉 |
  | mu2 | 定罪分支改续约不关闸 | 红 ✓ | `convicting_sample_closes_instead_of_renewing` 抓住 |
  | mu4 | close_with 证据复位整块删除 | 红 ✓ | 但只被 `= false;` 计数这一**形状钉**抓住（F-101 家族同款脆钉，F-122/116 的教训原样适用）|

  clean 对照：6 passed（含 101s 浸泡）/ 1 ignored。

## 根因猜测

22101b3 的测试新增是真实的（leasing 行为测试族、101s/5min 浸泡、部分源码钉），但守护
强度沿用了「文本在场/形状计数」家族——这正是 F-101…F-122 反复证明可绕的钉形；且
deadline/节奏参数（3s 窗口 vs 15s 采样、1.5s lease）让行为测试对「单次续约级」的变异
天然钝感。变异矩阵按 36622ca 五枚的老清单重述（采样失败续约/定罪续约/删基线门/关闸不清
证据），没有为新代码的四个关键锚点（streak>=2、has_baseline 合取、close_with 四清、
OPEN_MAX 比较行）立新钉。

## 未验证想法

- mu1 变体若改为「失败也计入 streak」（而非重置租期时钟）是否同样绿——大概率绿，未测。
- 硬顶的行为钉可以走「注入短 OPEN_MAX」的测试构造（tests 已有 `inner.lease` 注入先例），
  未构造是否会被当前结构允许（OPEN_MAX 是 const，需要参数化）。
- EVIDENCE_EVERY_TICKS=30→3 的变异（采样节奏漂移）是否有人盯——未测，预测同样只有
  `ev.ticks >= EVIDENCE_EVERY_TICKS` 文本在场钉（tests.rs:1360）。

## 建议修复方向（供第二天的人参考，非结论）

- mu5：把 OPEN_MAX 参数化（或加一个 `#[cfg(test)]` 缩短钩子），行为断言 open_for_s 超
  顶必 Closed；至少给 `authorized.elapsed() > OPEN_MAX` 的比较行加 verbatim 钉 + 两臂顺序钉。
- mu3：`if ev.ticks >= EVIDENCE_EVERY_TICKS && !ev.in_flight && has_baseline {` 整行
  verbatim 钉（对照 F-110 的 `250,逗号` 形状钉先例），再加行为测试把 no-baseline 场景的
  lease 拉长到跨过一个采样周期。
- mu1：failed_sample 测试改为「lease 1.5s，两枚失败样本，deadline ≤ 2.2s」或断言
  `lease_started_at` 未被移动。
- mu4 家族：给 close_with 的四行清空整块做 verbatim 钉 + 行为测试（关闸时落地的 result
  在重开后不得被消费——注意这与 FINDING-142 的生产洞是同一个场景，修 142 时该测试自然落地）。

## 证据

- `harness/tools/r21-delta-7cd94f5/run_mutations.sh`（六个变体 + probe + clean）
- 各变体运行日志：`/tmp/creance-audit-r4/mut-{clean,mu1,mu2,mu3,mu4,mu4b,mu5,probe}.log`
  （关键摘录已拷入 `harness/tools/r21-delta-7cd94f5/evidence/mutation-matrix.txt`）
