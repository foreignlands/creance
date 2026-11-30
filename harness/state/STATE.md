# STATE — 2026-11-29T16:15:00Z（0.10 定向夜审 T1–T6 完成）

> **2026-11-30 round-2**：主仓已推进到 `ecea357`（三层安全提交）；本轮结论/证据见 `harness/state/SUMMARY-2026-11-30-round2.md`，新 findings 132–139，发布门禁仍有 blocker（F-132）。以下为上一轮（`5d9b129`）状态，保留作历史。

## 本轮产物

- 新 findings：123–131（全部待修复），索引已更新。
- 新攻击面：A9/A10/A11 已追加到 `harness/attack-surfaces.md`，并标注 E3/F2/G3/G4 旧论据失效。
- 新工具：
  - `harness/tools/t1-desktop-csrf/`：guest 侧恶意回环页面夹具 + curl/Chrome 证据摘要。
  - `harness/tools/t2-lease-mutations/`：36622ca 五枚变异注入器、5 份 cargo test 日志、SUMMARY。

## T1 桌面通道 + CSRF（完成）

scratch VM/serve 全部使用 `/tmp/creance-audit-t1.rrnJiC`，已停止并 `limactl delete -f creance-audit-t1-rrn-5faf334e`，临时目录/副本已删。未碰 `~/.creance` 或其他实例。

实证链：

1. scratch guest 内模拟攻击者控制 6080：杀 websockify、起恶意 python 页面；dummy `Xvnc :99` 使 `creance-oauth status` 返回 up。
2. 宿主 `POST /api/desktop/open` 返回 `{"ok":true,"port":59086}`，ssh `-L 127.0.0.1:59086:127.0.0.1:6080` 在进程表实证。
3. headless Chrome 打开转发端口。页面执行后宿主节点 5→8，新增 `FETCH-NOCORS-PROBE`、`BEACON-PROBE`、`FORM-PROBE`；guest 日志有 `websocket-terminal OPEN`。
4. curl 预证：`Origin: http://evil.example` 403；`http://127.0.0.1:6080`、`http://[::1]:6080`、`https://127.0.0.1:6080` 变更 POST 全 200。

证据摘录：`harness/tools/t1-desktop-csrf/evidence.txt`。注意浏览器验证用 query 明确传 serve 端口；Referer/端口扫探作为真实攻击者获知端口的路径未量化，已写入未验证想法。

修法评估（F-123 详述）：token 自定义头最关键；精确 Origin 只能挡普通跨站，不能挡同回路恶意转发；宿主内嵌 noVNC + Rust WS→TCP 桥可消灭 guest 页面直接进入宿主攻击面的结构，但仍需 serve token 防其他回环内容。

## T2 租期续约（完成）

确认 STRICT-REVIEW 疑点核心成立：

- verdict 只比较 country；同国 IP drift/corroboration loss 只计数，仍续约（F-124）。
- 无授权代际/check_id/样本时间绑定，无绝对寿命；`renew` action 本身零新证据（F-124）。
- close 不清 `EvidenceState.result/in_flight`，`evidence_ticks` 不重置；同 tick 先熔断后仍按旧 open 快照消费样本（F-125）。
- 采样节奏为 tick 计数：500ms×60=30s；90s lease 第三次采样与到期边界无余量（F-124）。

变异矩阵（`harness/tools/t2-lease-mutations/results/SUMMARY.txt`）：

| mutation | result | 结论 |
|---|---|---|
| m1 delete renewal | RED | passing-renew + source pin 抓住 |
| m2 errors renew | GREEN | failed-sample 测试只等最终 Closed，3s deadline 覆盖被续约后的 2.5s 死亡点 |
| m3 conviction renews | GREEN | 定罪测试不看 opened_at |
| m4 remove baseline gate | GREEN | 无基线测试未证明 sampler 真开火；真实 sampler 失败/超时与未采样不可区分 |
| m5 renewal before verdict | RED | 仅脆弱文本顺序 pin 抓住 |

五枚中三枚行为变异全绿，F-127。

## T3 其余 CSRF 面（完成）

13 个 POST 路由已枚举并记入 F-126。统一鉴权只有 loopback Origin；json_action 不校验 Content-Type、无 token。`import-local` 有 scan-local allowlist，不是任意文件读取；其余高后果包括 proxy start/stop/select、exit-bind、agents install/detect/launch-desktop、desktop open/close、check。`text/plain` 简单请求可构造有效 JSON（FORM-PROBE 实证）。

## T4 UI 管线（完成）

- scratch serve 实测无 CSP/X-Content-Type-Options/Referrer-Policy/Cache-Control；`next.html` 生产 200；`dev-kit.html`/`design-mock.html` 404；`/index.html?x=1` 因 query 未剥离 404；HEAD `/` 为 JSON 404（F-128）。
- `ui/dist/index.html` 有内联事件 handler 与 style 属性；无 inline script。`next/dev-kit/design-mock` 源中有 inline style。
- `sh scripts/ci.sh` 在干净环境 RC=0 但 UI 测试明示 skipped；在 /tmp 副本 `npm ci && npm test` 后 token-discipline 红 11 处（design-mock + 10 个组件 CSS 的 `white`），F-129。npm audit 报 5 漏洞，未评估可达性。

## T5 Tauri 壳（完成）

`cargo check --manifest-path app/Cargo.toml` 在 /tmp 副本 RC=0。关键结论：

- capabilities 生成为 `{}`；Tauri 2.12.7 对 non-local origin 强制 ACL。主窗口是 `WebviewUrl::External(http://127.0.0.1:<random>)`，所以三个自定义 command 实际不可调用；UI 也无 invoke 使用。先前“所有 app command 默认可用”的说法只适用于 local context，不适用本壳。
- `app/tauri.conf.json` CSP 不会进入 serve 响应，当前是错误安全感。
- 无 single-instance；托盘 quit `app.exit(0)` 不调用 stop_core/desktop_close；多实例/退出契约未定义。F-130。

## T6 陈旧论据（完成）

F-131：attack-surfaces E3/F2 仍写 CSRF 精确匹配正确；G4/F-047/STATE-r8 仍用 “renew 零调用者/≤90s 有界”；QUICKSTART 仍写 90s；旧 `STATE.md` R12 终稿严重过时（本轮已替换）。

## 未立案但值得回填

- scratch provision toolchain 曾见 github.com 不通导致 mihomo 下载失败，同时日志出现 `mihomo install rc=0 bin=missing`；Claude 安装疑似把 HTML 当 shell（`syntax error near unexpected token '<'`）。证据随 scratch 删除未完整保存，未立案；下一轮若重跑实机应优先保留 toolchain log。
- `scripts/fetch-proxy-core.sh` 在本网络对 github.com 两次失败（HTTP2 framing / connect timeout），未能验证 form-stop 对真实核心运行的效果；form-import 已用 store 变化证明，不影响主结论。

## 清理状态

- scratch Lima 实例已 stop+delete。
- `/tmp/creance-audit-t1.rrnJiC*`、`/tmp/vmhome-501-8968b401`、`/tmp/creance-mutation-audit`、`/tmp/creance-m2check` 已删。
- serve 进程仍可能以 `t1serve` 会话存在于此 CLI 后台；提交后应停止/忽略——它不指向已删除 profile 的 VM，且无 scratch 状态可破坏。
