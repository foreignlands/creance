# FINDING-133: 桌面桥在真实浏览器里 100% 连不上：服务端对未协商的 WebSocket 主动选 `Sec-WebSocket-Protocol: binary`，Chrome 直接拒绝握手

- **编号**: 133
- **严重度**: S3（功能/交付正确性；layer-2 的"桌面可用"声明不成立，无直接攻破）
- **攻击面**: A13（本轮新增）
- **发现时间**: 2026-11-30T00:55:00Z
- **发现者会话**: night-audit-2026-11-30-round2
- **状态**: 待修复（**层 2 未端到端**）

## 复现（必须）

```sh
cd creance-audit/harness/tools/r19-security-layers
BIN=.../creance sh run_all.sh evidence   # 需要 Chrome 的机器会跑 browser netlog 段
cat evidence/evidence-browser-netlog.txt evidence/evidence-ws-gate.txt
```

Chrome 158 headless 打开宿主自己返回的 `http://127.0.0.1:5173/desktop.html`（令牌已注入、CSP 已下发），其 netlog 原文：

```
NETLOG: Error during WebSocket handshake: Response must not include
'Sec-WebSocket-Protocol' header if not present in request: binary
```

- **期望**: 工作台"桌面"页签能连上 `/api/desktop-ws`，screenshot/RFB 字节经 Rust 桥进入 guest 桌面。
- **实际**: 浏览器在 WebSocket 握手阶段就失败（`WebSocket on-error` / close 1006），一个 RFB 字节都传不到。原因链：`ui/src/desktop.ts:16` 用 `new RFB(screenEl, url, {})`，noVNC 1.6.0 的 `_wsProtocols = options.wsProtocols || []`（`ui/node_modules/@novnc/novnc/lib/rfb.js:147`）→ `new WebSocket(uri, [])` 不请求任何子协议；而 `crates/creance/src/desktop.rs:23` 无条件回 `Sec-WebSocket-Protocol: binary`。RFC 6455 §4.1 要求客户端必须失败；Chrome/WebKit 都执行。终端 `/api/term` 没这个问题（不选子协议），实测 101 正常。
- 旁证：用忽略该违规的裸 WS 客户端 + 假 ssh/RFB 服务器，桥本身数据通路是好的（`evidence/evidence-bridge-fake-ssh.txt`：`RFB 003.008` 以 binary frame 到达浏览器、客户端字节到达 ssh stdin、无额外监听端口、关闭时杀子进程）。所以修完握手即可让这条链真正工作。

## 根因猜测

`desktop.rs::run_bridge` 的 101 响应把 `Sec-WebSocket-Protocol: binary` 写死；`ui/src/desktop.ts` 没让 RFB 请求 `binary`。两侧单独看都"合理"，合起来是必失败。没有任何测试覆盖 desktop.html 的浏览器连接（`crates/creance/src/serve.rs` 单测只测 route/header，`tests/workbench.rs` 只测 POST 门禁），所以 CI 绿不代表桌面可用。

## 未验证想法

WKWebView（Tauri 壳）是否也在握手层拒绝此违规：WebKit 按规范应拒绝；未在真机 Tauri 里跑（本机验证用 Chrome）。这不影响"浏览器模式桌面不可用"的结论。

## 建议修复方向（供第二天的人参考，非结论）

最小修：`desktop.rs` 仅当请求头确实带了 `Sec-WebSocket-Protocol: binary` 时才回该头（或干脆不回）；或者 `desktop.ts` 改成 `new RFB(el, url, { wsProtocols: ['binary'] })` 让服务端的选择合法。补一个行为测试：握手请求不带子协议时响应不得含该头；最好加一个 headless 浏览器/RFB 假服务器的端到端烟雾测试，避免再次"审阅通过但浏览器连不上"。
