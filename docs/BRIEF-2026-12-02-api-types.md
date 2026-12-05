# 任务书：serve 接口类型化 + TS 声明生成 + gate 状态暴露

2026-12-02。业主一句话入口：「让 Devin 阅读 docs/BRIEF-2026-12-02-api-types.md」。

## 为什么

- PRODUCT-PROMPT §7 界面层护栏第二条：「接口类型从 Rust 生成（serde 类型转
  TypeScript 声明），单一事实来源。」现状没有做到：`crates/creance/src/serve.rs`
  的响应全部是 `json!` 临时拼装（例如 `status_json` 914 行、`nodes_json`
  944 行），请求体靠 `v["name"].as_str()` 取字段，没有任何 serde 类型。
- 前端要替换 legacy 工作台（阶段 1），第一步就是类型化的 API 客户端。没有
  Rust 侧类型，前端只能手写类型「先凑合」——这正是护栏禁止的。
- HANDOFF-2026-11-30 第 8 条：`/api/status` 还没暴露状态机需要的
  `gate: {state, lease_remaining_s, opened_at}`，盾牌和向导第 5 步都依赖它。

## 范围

### T1 Rust 侧类型

- 在 `crates/creance/src/` 新建 `api.rs`（或 `serve/api.rs`）：每个端点一对
  `#[derive(Serialize, Deserialize)]` 的请求/响应结构，字段名与现在线上的
  JSON **完全一致**（legacy 工作台和 next 首跑都在用，不许改线上形状）。
- `serve.rs` 改为构造这些类型再序列化；请求体用 `serde_json::from_slice`
  反序列化，缺字段 → 400，错误文案不变。
- 先给现有响应补一组「形状快照」单测（改造前录下 JSON key 集合与类型），
  改造后同一组测试必须仍然绿——这是不破坏线上形状的证据。

### T2 TS 声明生成

- 选型二选一，先在交接里写理由再动手：
  a. `ts-rs`（Rust 侧 derive，生成 `.ts`；是 Rust 依赖，不增加 JS 运行时依赖，
     符合护栏三）。按仓库规则选发布超过 7 天的版本并锁定。
  b. 不加依赖：为 API 类型手写一个极小的 `TsDecl` trait + 单测里生成文件。
- 生成物写到 `ui/src/api/types.gen.ts`，文件头注明「生成文件，勿手改」。
- 加一道门禁（并入 `scripts/ci.sh` 的 ui gates 段）：重新生成后
  `git diff --exit-code ui/src/api/types.gen.ts`，与 `check-ui-dist` 同构。

### T3 gate 状态暴露

- `/api/status` 增加 `gate: { state, lease_remaining_s, opened_at }`，值取自
  `creance-gate` 现有状态，不新增判定逻辑（GUI 只做薄封装，§7.3）。
- **这是 serve 安全语义附近的改动，必须过夜审**（AGENTS.md §3）。不新增任何
  改变宿主状态的端点。

### T4 前端最小客户端（可选，T1–T3 绿后再做）

- `ui/src/api/client.ts`：基于 `types.gen.ts` 的 `get`/`post` 包装，统一带
  `x-creance-token`（读 `<meta name="creance-token">`，与 `next/FirstRun.tsx`
  现有做法一致），错误统一成 `{status, error}`。
- 用 `useSyncExternalStore` 的 `statusStore` 改为消费类型化客户端
  （`ui/src/next/statusStore.ts` 已存在）。
- 改了 `next/` 就要重建并提交 `ui/dist`。

## 验收

- `cargo test --locked` 含形状快照测试全绿；`sh scripts/ci.sh` 在本平台全绿。
- `types.gen.ts` 生成门禁：手改一个字段名 → 门禁红；还原 → 绿。
- scratch profile 下 `creance serve` 实测：legacy 工作台与 next 首跑行为不变
  （截图或 curl 原文 + 退出码）；`/api/status` 出现 `gate` 字段且值随
  开闸/关闸变化。
- 交接按 PRODUCT-PROMPT §8.0 + §8.2；夜审入口 `docs/REVIEW-PROMPTS-0.10.md` 甲。


## 实施记录（2026-12-03）

已落地主线：

- `crates/creance/src/api.rs` 定义 serve 端点请求/响应类型；`serve.rs` 的主要
  JSON 端点改为类型构造/类型反序列化，保留线上字段形状。
- 选型为 `ts-rs 12.0.1`：Rust 依赖、无 JS 运行时依赖；`serde_json::Value`
  在事件错误字段中显式映射为 `unknown`，不引入额外类型谎言。
- `ui/src/api/types.gen.ts` 由 `api::tests::typescript_types_are_fresh`
  生成；CI 的 UI gates 先跑该测试，再跑 TypeScript typecheck。相比
  “重新生成再 git diff”，内存内逐字节比较更直接，也不会被构建顺序污染。
- `/api/status` 除 gate 字段外补 `onboarding_complete/up_in_flight`；`/api/up`
  与 `/api/events` 以 `run_id` 关联异步启动结果。2026-12-05 回填：
  `run_id` 已加入进程 nonce，`config_error/exit/exit_bind` 已类型化并暴露。

仍需后续完成：

- T4 的统一 `ui/src/api/client.ts` 尚未抽取；当前 `FirstRun/boot/statusStore`
  已直接消费生成类型。
- 少数命令式端点仍经 `cmd_action/cli_json` 薄封装；响应形状已类型化，但
  `/api/check` 等富结果尚无独立结构。
