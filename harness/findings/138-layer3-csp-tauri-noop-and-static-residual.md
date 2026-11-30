# FINDING-138: layer-3 "收紧"的 Tauri CSP 对实际发布的壳完全无效；serve 侧安全头真实生效但未消除静态面残余，且旧 UI 依赖 `unsafe-inline`

- **编号**: 138
- **严重度**: S4（安全声明/错误安全感 + 静态面残余；无新增直接攻破）
- **攻击面**: A11/A10
- **发现时间**: 2026-11-30T00:55:00Z
- **发现者会话**: night-audit-2026-11-30-round2
- **状态**: 待修复

## 复现（必须）

```sh
cd creance-audit/harness/tools/r19-security-layers
BIN=.../creance sh run_all.sh evidence
cat evidence/evidence-headers.txt evidence/evidence-layer3-tauri-csp.txt
```

serve 侧实测（`evidence-headers.txt`）：HTML 200 带

```
Content-Security-Policy: default-src 'self'; script-src 'self' 'unsafe-inline'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; connect-src 'self'; frame-ancestors 'self'; base-uri 'none'; form-action 'self'
X-Content-Type-Options: nosniff
Referrer-Policy: no-referrer
```

JSON 带 nosniff/referrer 无 CSP；JS/CSS 带 nosniff；`X-Frame-Options` 缺席（frame-ancestors 已覆盖现代浏览器）。这些是真实修复。

- **期望**: STRICT-REVIEW §5.3 第三层要求"Tauri CSP 从所有回环端口收紧到实际需要的来源"，并对"实际发布的工作台页面"提供兜底。
- **实际**:
  1. 壳唯一窗口是 `WebviewUrl::External(http://127.0.0.1:<port>)`（`app/src/main.rs:98`）。Tauri 2.12.7 的 CSP 只在 `tauri://` 资产协议的 HTML 响应里注入（`tauri-2.12.7/src/manager/mod.rs:422-445`，`get_asset` 的 `is_html` 分支），远程 URL 的响应不经过它；`app.windows=[]`、`frontendDist:"ui"` 的占位 `app/ui/index.html` 没有任何窗口使用。因此 `app/tauri.conf.json` 里"收紧后"的 CSP（仍保留 `img-src/connect-src/frame-src http://127.0.0.1:*`）对本应用**零字节生效**。tightened-CSP 的说法不成立（F-130 的同一死配置问题未修）。
  2. serve 的 CSP 是过渡态：`script-src 'unsafe-inline'` 是必需的（`ui/dist/index.html` 大量 `onclick=`/`style=` 内联属性），因此同一份页面里若出现注入点，CSP 不构成 XSS 缓解；真正有效的是 `frame-ancestors 'self'`（新）与 `connect-src 'self'`/`form-action 'self'` 的收敛。
  3. 静态面残余仍在：`next.html` 生产 200；`/index.html?x=1` 404（query 未剥离）；`HEAD /` 404；token-bearing HTML 无 `Cache-Control: no-store`（陈旧页面可缓存旧令牌）。
  4. `capabilities.json` 仍是 `{}`、UI 源码无 `invoke()`——外部窗口 + 空 ACL 的 IPC 死代码状态未变（F-130）。
- 结论："tightened CSP actually changes anything?" → serve 侧**是**（新增 CSP/nosniff/referrer/frame-ancestors）；Tauri 配置侧**不是**（对发布壳无效）。

## 根因猜测

把 serve 的 HTTP 响应安全头与 Tauri 的本地资产 CSP 当成同一件事；主窗口继续走 external URL 就注定 Tauri CSP 无法作用。旧 UI 的内联事件/样式使 serve CSP 只能停留在 `unsafe-inline`。

## 未验证想法

若按 F-130 建议改为本地 asset/custom protocol 承载 UI，则 Tauri CSP 会开始生效（同时需要重构掉内联事件）；这属于路线决策，不是本轮结论。

## 建议修复方向（供第二天的人参考，非结论）

明确记录"Tauri CSP 对 external 窗口无效"，不要再以收紧 CSP 作为安全论据；要么把 UI 迁到本地 asset 上下文再谈 CSP，要么删掉误导性 CSP 段并只保留 serve 头。serve 侧补 `Cache-Control: no-store`（HTML/token 页面）、静态路由剥离 query、生产 allowlist 排除 `next.html`，并为 `html_responses_carry_security_headers` 增加 next/desktop/静态资产/HEAD 用例。
