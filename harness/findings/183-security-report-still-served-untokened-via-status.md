# FINDING-183: F-181 的修复可被绕过——GET /api/status 免令牌携带同一份安全检查报告全文（security 字段）

- **编号**: 183
- **严重度**: S5（本机信息面：报告 detail 可含 profile 路径、环境变量名、未知秘密前 8 字符；无跨机、无越权出网。但令牌门的目的——把报告收回到 uid 边界内——被同进程内另一条免令牌臂抵消）
- **攻击面**: B/serve 状态端点（a07aa24 对 F-181 的修复面）
- **发现时间**: 2026-12-15T06:45:00Z
- **发现者会话**: r12（audit/2026-12-15-r12）
- **状态**: 待修复（三选一：status 摘掉 security 字段/只留计数摘要；status 也过 token_required；或接受并明说「报告对本机任意进程可读」——但那样 a07aa24 对 GET /api/security-check 的门就是装饰）

## 复现（必须）

实机探针（隔离 profile，本 worktree `30ae400` 代码的 release 二进制；
只调 GET；脚本 `harness/tools/r29-delta-4ba31ed/status-leak-probe.sh`，
日志 `evidence/status-leak-r29.log`）：

1. `CREANCE_CONFIG=/tmp/creance-audit-r29/config.json`（自带空 LIMA_HOME）起
   `creance serve --port 18741`；
2. 在 `<profile>/state/security-check.json` 放一份 0600 报告（含三类 detail：
   profile 路径、`leaked into child env: [ANTHROPIC_API_KEY, …]`、`stray-token.txt: deadbeef01…`）；
3. `curl http://127.0.0.1:18741/api/security-check`（无令牌）→ **403**（a07aa24 的门有效）；
4. `curl http://127.0.0.1:18741/api/status`（无令牌）→ **200**，响应体
   `security.items[]` 逐条原样带出上面三类 detail。

静态定位（行号以 `30ae400` 为准）：

- `crates/creance/src/serve.rs:1923` `status_json`：
  `security: crate::escape::load_report(&ctx.profile)`（serve.rs:2007）——
  与 `GET /api/security-check` 臂（serve.rs:1176（report 读口 1185））读的是同一个
  `load_report`，同一份 `SecurityCheckReport { items: Vec<SecurityCheckItem> }`
  （api.rs:185-200，`detail` 自由文本）；
- `("GET", "/api/status")` 臂 serve.rs:930 免令牌（`token_required` 只关
  POST 和 `/api/security-check`，serve.rs:655-657）；
- `security` 字段自 `94f0aa6`（persist escape test reports，2026-12-06）就在
  StatusResponse 里——不是 a07aa24 引入的回归，而是 F-181 修复时
  没搜到同一内容的第二出处。

## 期望 vs 实际

- **期望**: F-181 的意图是「报告名 paths、环境变量名、秘密前缀，读它要过令牌」
  （a07aa24 提交信息原话）；修完后本机任意进程不应能免令牌读到报告全文。
- **实际**: 一条 `curl /api/status` 就拿到全文；a07aa24 关掉的那扇门旁边，
  同一内容从状态端点的窗里原样出去。测试
  `the_security_checks_report_is_asked_for_with_a_token` 自己断言了
  `GET /api/status` 无令牌 200（serve.rs:3173-3175）——它钉的是「status 不关」，
  没看 status 里装着什么。

## 根因猜测

F-181 按「端点」修，没按「内容」修：报告全文有两个读口
（`GET /api/security-check` 臂与 `status_json.security`），令牌只加在了前者。
`ui/src` 不消费 `status.security`（grep 无命中）——这个字段目前没有界面读者，
摘掉或摘要化的成本很低。

## 伴生事实（同一族，未单独立案）

1. **两步绕过**：`inject_token`（serve.rs:174-179）把活令牌注入所有服务的
   HTML（`/`、`*.html`）；GET / 免令牌。本机任意进程两次 GET（先 /、再
   `/api/security-check`）即可带令牌读报告——F-132 记录过这个 meta 注入机制
   （浏览器 rebinding 语境）。它说明：**对本地进程而言，令牌门只挡「一条
   curl 的懒读者」，不重建 0600 边界**；a07aa24 提交信息里「any local process
   could read it」的修复声明要按这个口径打折。
2. **GET /api/doctor**（免令牌）的 detail 含 mihomo 核心安装路径等本机布局
   信息（diagnose.rs:112-120）——比报告轻，同方向。
3. events 通道不泄漏：`push_event` 只保留 `value.get("error")`（serve.rs:1556），
   security-check 事件的 value 是报告 JSON，但落进事件的只有 `error` 键（报告无此键）。

## 未验证想法

- `/api/status` 的 `exit`（出口证据采样）、`gate.reason` 等其余字段的信息面
  本轮未逐项过一遍（r10 时代接受「status 对本机开放」为设计；本条只主张
  「报告全文」这一内容与 F-181 的门冲突）。
- UI 的旧 workbench（`ui/src/legacy/workbench-app.js`）是否读 `security`
  字段未验证（include_str 进二进制；grep ui/src 无 `\.security` 命中，
  桌面页有 `security` 字样但指向别处——desktop.ts）。

## 建议修复方向（供第二天的人参考，非结论）

最小：`status_json` 不再嵌整个报告，换成计数摘要（passed/escaped/ran_at，
items 只留 id+outcome，去 detail）——UI 无消费者，破坏面最小；或者
`token_required` 把 GET /api/status 也关掉（关得多：status 还有别的读者，
比如 Tauri 探针走 HTTP/1.0 无 Host——它会带上令牌吗？需要查，不然把业主
自己的探针关在门外）。若选择「接受报告对本机可读」，则应把 a07aa24 对
`/api/security-check` 的令牌门撤掉或改注释，避免「修了」的错觉。
