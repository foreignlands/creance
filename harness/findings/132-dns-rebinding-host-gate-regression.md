# FINDING-132: DNS rebinding 回归——Host 未校验 + 第二道门 Origin==Host，异步读页面 meta 令牌后可打全部 13 个 POST、终端 shell、桌面 RFB

- **编号**: 132
- **严重度**: S2（当前 HEAD；一旦加上 setup/up/stop 端点即实质 S1——恶意网页可重建/停掉环境）
- **攻击面**: A12（本轮新增）
- **发现时间**: 2026-11-30T00:55:00Z
- **发现者会话**: night-audit-2026-11-30-round2
- **状态**: 待修复（**REGRESSION**：5d9b129 的 loopback-Origin 规则拒绝攻击者 Origin，9f6d8ba 换成 Origin==Host 后接受）

## 复现（必须）

```sh
cd creance-audit/harness/tools/r19-security-layers
# 二进制须由 `git archive ecea357` + `cargo build -p creance` 构建
BIN=/tmp/creance-r2/target/debug/creance \
OLD_BIN=/tmp/creance-old/target/debug/creance \
sh run_all.sh evidence
cat evidence/evidence-dns-rebind.txt evidence/evidence-regression-old.txt
```

关键输出（本轮实测）：

```
PASS rebound Host read: GET / serves HTML+token :: status=200 token_same_as_normal=True (no Host validation)
PASS REBIND POST /api/proxy/import-paste accepted (not 403) :: status=200 body=b'{"nodes":1,"ok":true}'
PASS host state mutated: /api/status nodes==1
PASS control: rebound POST without token -> 403
（同一请求打到 5d9b129 旧二进制：403）
POST, Origin=http://127.0.0.1:6080 (other loopback port) -> 200   ← 旧的 F-123 洞
```

- **期望**: 只有本机用户直接打开的工作台页面（可与本机 CLI/脚本）能驱动变更端点；DNS rebinding 的远程页面即使把 Host/Origin 都改成自己的域名，也不应拿到令牌或通过第二道门。
- **实际**: `inject_token` 把 48-hex 令牌注入 `/`、`/next.html`、`/desktop.html` 的 `<meta>`；服务端从不校验 Host 是否回环。DNS rebinding 后页面与 `http://rebind.evil:5173` 同源，可 `fetch('/')` 读 meta 令牌，再带 `Host: rebind.evil:5173` + `Origin: http://rebind.evil:5173` + `x-creance-token` POST——两道门同时满足。`serve` 默认端口 5173（`crates/creance/src/main.rs:252-255`），攻击不需要猜端口。实测写入了 store（nodes=1）。同一路径可达：13 个 POST 路由（见 F-126 清单）、`/api/term?agent=terminal`（`crates/creance/src/agents.rs:107-112` 的 `launch: "bash"` → guest 交互 shell）、`/api/desktop-ws`（guest Xvnc `-SecurityTypes None`，见 `crates/creance-vm/src/provision.rs:104` → 无密码 VNC，可截屏/键鼠）。`/api/status` 等 GET 也返回给攻击 Host。

## 根因猜测

`crates/creance/src/serve.rs:136-153` 的第二道门只比较 Origin 与 Host 字符串（`origin_host_consistent`，`serve.rs:410-421`），两者在 DNS rebinding 下天然一致；主门令牌又注入到同一台服务器返回的 HTML（`serve.rs:80-84`），rebind 同源可读。即：**令牌只证明"能读到这台 loopback 服务返回的页面"，不能证明调用方是本机用户**。相对 5d9b129 是回归：旧 `loopback_origin()`（5d9b129 serve.rs:729-740）要求 Origin 字面是 `127.0.0.1`/`[::1]`，`Origin: http://rebind.evil:5173` 直接 403（本轮用旧二进制实测 403）。9f6d8ba 为了"转发/预览代理"放宽成 Origin==Host，把 rebind 一并放进来。

## 未验证想法

- 浏览器侧 Private/Local Network Access 是否拦截"公网页面 → 解析到 127.0.0.1"的请求未建模；若拦截，drive-by 需绕过（Chrome 158 未在本机验证该策略；Tauri WKWebView 路径不存在攻击者页面）。HTTP 层等价证明不受此影响。
- Tauri 壳的端口是系统随机（`app/src/main.rs:83-85`），rebind 宿主名需与端口匹配；CLI `creance serve`（默认 5173）是明确主路径。

## 建议修复方向（供第二天的人参考，非结论）

Host allowlist：仅接受 `127.0.0.1:<任意端口>`、`localhost:<任意端口>`、`[::1]:<任意端口>`（空 Host 的 HTTP/1.0 内部轮询要么补 Host，要么仅给白名单路径）；把 `origin_host_consistent` 换成"Origin 必须在白名单里"（可回到 STRICT-REVIEW §5.3 说的精确匹配）。加测试：`Host: rebind.evil` 的 GET/POST 必须 403（当前单测完全没覆盖 Host）。令牌可保留作为第二层；其余（每通道一次性令牌/rotation）是加分项，不是 rebind 的替代解。注意 Tauri 托盘轮询 `status_get` 用 `GET /api/status HTTP/1.0` 且无 Host（`app/src/main.rs:26-35`），改 Host 白名单时要同步。
