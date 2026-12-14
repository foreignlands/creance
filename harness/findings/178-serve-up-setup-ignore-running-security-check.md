# FINDING-178: /api/up 与 /api/setup 不看 check_state：安全检查在跑时环境仍可被重建/启动（守门只有单向）

- **编号**: 178
- **严重度**: S4（安全报告可对着半建成/重建中的环境写出并落盘；不破坏 containment 语义本身）
- **攻击面**: B/8163b22 serve 薄封装端点（POST /api/security-check 的互斥）
- **发现时间**: 2026-12-15T03:30:00Z
- **发现者会话**: r11（audit/2026-12-15-r11）
- **状态**: 待修复（一个 `check_in_flight(ctx)` 判断 + 两条臂）

## 复现（必须）

静态调用图核对，行号以 `4ba31ed` 为准：

- `crates/creance/src/serve.rs:1203-1206`（POST /api/security-check 臂）：
  `if up_in_flight(ctx) || setup_in_flight(ctx) { return 409 }` —— 检查这一个方向有守门；
  且该臂**不取 `lifecycle_lock`**（up/setup 臂都取，serve.rs:789/:845），两次读本身也不与
  up/setup 的开始原子。
- `crates/creance/src/serve.rs:789-793`（POST /api/setup 臂）：只查 `up_in_flight(ctx)`；
  `crates/creance/src/serve.rs:845-849`（POST /api/up 臂）：只查 `setup_in_flight(ctx)`。
  **两处都不查 `ctx.check_state.in_flight`**。`grep -n check_state serve.rs` 全部 9 处命中
  都在 security-check 自己的臂/构造/测试里。

序列（serve 起、环境已建）：
1. `POST /api/security-check` → 202，后台线程开始跑 `run_security_check`
   （host 探针 + `guest_script_within(..., ESCAPE_BUDGET)`，实机一次 4-5s，预算内可长得多）；
2. `POST /api/setup`（或 /api/up）→ 202（无任何拒绝），setup 线程开始销毁并重建环境；
3. 检查线程的 ssh exec 落在重建中的实例上 → 探针行缺失/无法运行 → `transport_escape_item`
   → `code=1` → **报告以 `passed=false, escaped≥1` 落盘**（`persist_report`，原子写）；
4. 之后每个 `GET /api/security-check` 都回这份假报告，直到下一次完整检查覆盖它。

serve 单元测试只钉了「up 在跑时 security-check 被拒」（serve.rs，
`a_security_check_runs_once_at_a_time_and_its_report_is_asked_for`，`ctx.up_state.in_flight = true`
→ 409），反方向无测试。

- **期望**: 环境创建/启动与安全检查互斥两个方向都成立（同一把 lifecycle_lock，或
  up/setup 臂也查 check_state）。
- **实际**: 只有「检查让位给 up/setup」；「up/setup 踩着检查」无守门、无测试。

## 根因猜测

8163b22 把 `run_security_check` 从 `cmd_escape_test` 抽出来挂到 serve 时，照抄了 up 的
异步作业骨架（begin_job/finish_job_run），但互斥矩阵只加了「检查→up/setup」一条边；
「up/setup→检查」一条边没加。主会话任务书里自己写的约束是「`up` 或 `setup` 在跑时拒绝」，
实现方向是反的——被拒绝的是检查，不是 up/setup。

## 未验证想法

- 实机时序复现未做（本轮无订阅、隔离环境按红线只读）；上一步骤 3 的具体形态
  （transport_escape 还是探针 SKIP/ESCAPE 混合）取决于 ssh 在实例销毁瞬间快败还是挂预算。
- CLI 侧同时跑 `creance escape-test` 与 serve 的检查（同写一份报告）是主会话明示接受的
  （原子写、后写者赢）；本条只针对 serve 的 up/setup 互斥缺口。
- `GET` 在重建窗口回上一份旧报告（report 从盘读）——呈现为「过期报告无 any 标记」，
  属同一处的小伴生，未单列。

## 建议修复方向（供第二天的人参考，非结论）

给 security-check 臂加上 `lifecycle_lock` 的获取（与 up/setup 同一把），或最小改动：在
up/setup 臂各加 `if check_in_flight(ctx) { 409 }`；顺带给落盘报告加 `ran_at` 之外的
一致性标记（如环境 epoch/实例启动时间），GET 时可对不上就标 stale。一个方向的负测试
（up 在跑时检查被拒已有；补「检查在跑时 up/setup 被拒」）。
