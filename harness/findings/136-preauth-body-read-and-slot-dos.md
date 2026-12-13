# FINDING-136: 预认证阶段先读请求体：未带令牌的 1 MiB body 被完整读入；64 个半开 pre-auth 连接即可占满 64 槽位（本机自伤面）

- **编号**: 136
- **严重度**: S5（同 uid 本机自伤；浏览器侧每 host 连接数受限，rebind 页面难以单独打满；但为未来远程/表单简单请求面留下 DoS 资源放大）
- **攻击面**: F2（原条目"1MiB body 上限全部正确"的复核）
- **发现时间**: 2026-11-30T00:55:00Z
- **发现者会话**: night-audit-2026-11-30-round2
- **状态**: 待修复

## 复现（必须）

```sh
cd creance-audit/harness/tools/r19-security-layers
BIN=.../creance sh run_all.sh evidence
cat evidence/evidence-token-hygiene.txt
```

实测输出：

```
PASS pre-auth oversized body rejected before body read (400 fast)        ← 1MiB+1 在 body 前被 400
PASS pre-auth 1 MiB body is accepted+read, then 403                     ← 1MiB body 先读完才 403
PASS server blocked reading unauthenticated body (no response within 1s)
PASS 65th pre-auth connection gets 503 Busy (64-slot exhaustion)
PASS server recovers after exhaustion
```

- **期望**: 令牌/Origin 门是纯头部判定，应在读 body 之前就拒绝；否则未认证连接可消耗 1 MiB 内存 + 10s 读超时。
- **实际**: `serve.rs:109-128` 先解析 Content-Length 并把 `body_len`（≤1 MiB）读满，`serve.rs:146-153` 才做令牌/Origin 判定。一个同 uid 进程（或本机被注入的进程）开 64 条连接、各发一个 `Content-Length: 1048576` 却只发几个字节，即把 `MAX_CONNECTIONS=64`（serve.rs:18,46-53）全部占住最多 10s（读超时 serve.rs:94）；第 65 条拿到 503。1 MiB body 也先被读入。

## 根因猜测

鉴权判定写在 `read_header_block` 之后、body 读取之后；`reply(400)` 的 body-too-large 分支已经证明"头解析后即可拒绝"可行。

## 未验证想法

DNS-rebind 页面能否用 WebSocket/Streaming fetch 突破浏览器对 127.0.0.1 的连接并发上限来放大（未实测；即便能也只是可用性）。未来若加 setup/up/stop 等长操作端点，占用 worker 的收益会更大。

## 建议修复方向（供第二天的人参考，非结论）

把 POST 的令牌 + Origin 判定移到 `strict_content_length` 之后、`read_exact` 之前（令牌在头里，完全可前置）；预认证阶段 body 只允许小上限（如 64 KiB）或直接 403；给 pre-auth 连接单独的计数/超时。
