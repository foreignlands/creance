# FINDING-181: GET /api/security-check 免令牌回报告：detail 可含 profile 路径、环境变量名、未知令牌形秘密的前 8 字符——本机任意进程可读

- **编号**: 181
- **严重度**: S5（本机信息面扩大；无跨机、无越权出网；读到的仍是「状态」类内容）
- **攻击面**: B/8163b22 serve 端点（GET /api/security-check）+ escape 报告内容
- **发现时间**: 2026-12-15T04:20:00Z
- **发现者会话**: r11（audit/2026-12-15-r11）
- **状态**: 待评估（设计取舍：GET 族一律免令牌；本条记录报告内容里有什么）

## 复现（必须）

静态内容核对（`4ba31ed`）：

1. serve.rs 的令牌门只作用于 `method == "POST"`（serve.rs:318-328）：`GET` 无令牌、
   无 Origin 要求、HTTP/1.0 连 Host 都可免。任何能连 `127.0.0.1:<port>` 的**本机进程**
   （任意 uid——回环 TCP 无 uid 检查）都能 `GET /api/security-check` 拿到
   `SecurityCheckStateResponse.report` 全文（含每个 item 的 detail）。
2. 同一份内容在文件系统上受 0600/0700 保护：报告经 `write_private_atomic` 落盘
   （escape.rs:709-719），profile 目录本身 0700（access-perms-locked 探针强制）。
   GET 端点把「uid 才能读」放宽成「能连回环就能读」。
3. detail 字段里可能出现的内容（escape.rs 逐条）：
   - `access-perms-locked`：`format!("{profile} 目录权限非 0700")` —— **profile 绝对路径**；
   - `config-valid`/`mounts-workspace-only`/`gate-record-private` 的 `Err(e)` 透传 ——
     io 错误串常含路径；
   - `env-no-host-credentials`：泄漏的**环境变量名**（`leaked into child env: [...]`，
     只有名字，无值）；
   - `credentials-are-session-only`（escape.rs:141-152）：未知令牌形值的
     **前 8 字符**（`format!("{f}:{}…", &t[..8])`）+ 文件名。
- **期望**: 状态类 GET 回出现状可以接受（与 /api/status 同族），但报告文件本身是 0600
  材料，经免令牌端点回全文前值得过一遍内容。
- **实际**: 全文回，含上述四类；主会话自己标了「路径、环境变量的名字」的担忧，核对
  属实，另加「未知秘密前 8 字符」这一项它没列。

## 根因猜测

`SecurityCheckItem.detail` 是给业主界面看的自由文本；serve 把它当状态回，没有意识到
GET 族免令牌的读取集比 profile 目录的 uid 边界宽。

## 未验证想法

- 实机打一发 GET 对照（无订阅环境也能做——host 探针即可落报告——但本轮隔离环境
  按红线只读、自己的 profile 没起 serve，未做；纯静态核对）。
- 「未知令牌形值」在实践中出现频率：需要 profile 里出现 stray 秘密文件才触发；
  正常运行不会。

## 建议修复方向（供第二天的人参考，非结论）

要么给 GET /api/security-check 也加令牌头检查（浏览器同源 fetch 带得上），要么把
detail 里的路径归一成相对名、秘密前缀换成「文件名 + 长度」。前者改动面小、和 POST
门对齐，但会破 HTTP/1.0 CLI 的状态探测习惯（它连 Host 都不发）——需要业主拍板。
