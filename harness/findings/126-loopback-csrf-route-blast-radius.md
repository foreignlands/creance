# FINDING-126: 任意回环 Origin 可打全部 13 个 serve 变更路由，后果不止导入节点：可开关核心、改选出口、写出口政策、驱动 guest 安装/桌面通道

- **编号**: 126
- **严重度**: S2（安全：跨站请求可造成宿主与 guest 控制面状态变更）
- **攻击面**: A9（本轮新增：serve/桌面通道 CSRF）
- **发现时间**: 2026-11-29T16:10:00Z
- **发现者会话**: night-audit-2026-11-29/T3
- **状态**: 待修复

## 复现（必须）

```sh
rg -n '\("POST", "' crates/creance/src/serve.rs
cat harness/tools/t1-desktop-csrf/evidence.txt
```

13 个 POST 路由为：`/api/proxy/import`、`/api/desktop/open`、`/api/agents/launch-desktop`、`/api/desktop/close`、`/api/agents/detect`、`/api/agents/install`、`/api/proxy/import-paste`、`/api/proxy/import-local`、`/api/proxy/select`、`/api/exit-bind`、`/api/proxy/start`、`/api/proxy/stop`、`/api/check`。统一前置防线只有 loopback Origin；`json_action` 不校验 Content-Type，也无自定义令牌头。

- **期望**: 每个状态变更端点只接受来自本工作台实例的不可伪造请求。
- **实际**: 任意监听回环的本地/ guest-forwarded 内容都能满足 Origin 判定。`text/plain` 简单请求可绕过预检，`sendBeacon` 与 HTML form 也能构造有效 JSON（FORM-PROBE 实证）。`import-local` 不是任意文件读取（有 scan-local allowlist），但其余路由仍能改出口选择、启动/停止核心、写 exit policy、触发 guest 安装/检测/桌面 launch。

## 根因猜测

a9093b5 用“loopback Origin”代替“本工作台 Origin”，把端口随机化当成秘密；同时保留浏览器简单请求可达的 JSON-over-text/plain 解析路径。

## 未验证想法

`import`/`check`/`exit-bind` 的外发网络后果未逐一实机触发；路由表和统一鉴权逻辑已足够证明可达性。

## 建议修复方向（供第二天的人参考，非结论）

同 F-123。除统一 token 外，按风险给 `agents/install`、`launch-desktop`、`exit-bind` 加显式用户确认 nonce；对 JSON API 拒绝非 `application/json` Content-Type（不能替代 token，但可消灭简单表单/beacon 类）。
