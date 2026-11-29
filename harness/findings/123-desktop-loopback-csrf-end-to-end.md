# FINDING-123: 桌面通道可把 guest 回环页面变成宿主 serve 的跨站请求代理：`fetch(no-cors)`、`sendBeacon`、`text/plain` 表单均写入宿主 store，终端 WebSocket 握手也成功

- **编号**: 123
- **严重度**: S2（安全：guest/远程内容可越权驱动宿主控制面；完整性受损并可持续控制代理）
- **攻击面**: A9（本轮新增：serve/桌面通道 CSRF）
- **发现时间**: 2026-11-29T16:10:00Z
- **发现者会话**: night-audit-2026-11-29/T1
- **状态**: 待修复

## 复现（必须）

```sh
# 只含测试夹具；无真实订阅地址/令牌
cat harness/tools/t1-desktop-csrf/evidence.txt
sed -n '1,140p' harness/tools/t1-desktop-csrf/index.html
```

scratch 实证步骤（已完成，环境已删除）：scratch VM 内杀掉 websockify 后在 `127.0.0.1:6080` 起 `server.py`，宿主 `/api/desktop/open` 仍返回 `{"ok":true,"port":59086}`（因为 `creance-oauth status` 只看 `pgrep -f 'Xvnc :99'`）；用 headless Chrome 打开转发端口。页面按 no-cors fetch、sendBeacon、`enctype=text/plain` 表单、WebSocket 的顺序打 `http://127.0.0.1:18753`。

- **期望**: 任何跨站/不可信回环内容都不能调用宿主变更端点；至少非工作台精确 Origin 应被拒绝。
- **实际**: 宿主节点数 5→8，集合新增 `FETCH-NOCORS-PROBE`、`BEACON-PROBE`、`FORM-PROBE`；guest 日志有 `websocket-terminal OPEN`。`Origin: http://127.0.0.1:6080`、`http://[::1]:6080`、`https://127.0.0.1:6080` 的 curl 变更请求均为 200，`http://evil.example` 为 403。证据见 `harness/tools/t1-desktop-csrf/evidence.txt`。

## 根因猜测

`crates/creance/src/serve.rs` 的 POST 判定只要求 Origin 为任意 loopback scheme/host/port；`loopback_origin()` 不做精确工作台 Origin 匹配，也没有 per-session token 或自定义头。桌面 iframe（`ui/dist/index.html` / 源 `ui/index.html`）无 `sandbox`，guest 同 uid 可控 6080 内容；`/api/term` 对 WebSocket 也使用同一 loopback Origin 放宽。a9093b5 把“本工作台”扩展成“任意回环服务”。

## 未验证想法

恶意页面如何稳定猜 serve 端口未完全实证：本夹具用 query 参数明确传入；若由 UI 正常导航，Referer 可泄露端口，Tauri 壳又是随机端口。端口扫探可行但未量化。

## 建议修复方向（供第二天的人参考，非结论）

三层独立防线：①serve 启动时生成随机 token，工作台 HTML/JS注入或协商后所有变更请求带自定义头，WebSocket query 也带一次性 token；②Origin 精确匹配 `http://127.0.0.1:<serve-port>`（不是任意回环），无 Origin 仅限本机 CLI 可接受并重新评估；③桌面通道不把 guest 6080 原样嵌入宿主 iframe：优先宿主内嵌 noVNC 静态资产 + Rust WebSocket→TCP 桥，或至少 iframe `sandbox`、禁用脚本并对转发内容做严格隔离。三层中 token 最关键；仅精确 Origin 仍可被同端口的 guest 转发满足，仅 iframe 沙箱不能保护非桌面入口。
