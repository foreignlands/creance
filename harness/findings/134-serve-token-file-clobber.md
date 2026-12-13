# FINDING-134: 第二个 serve 覆盖 `<profile>/serve-token`：仍在运行的第一个 serve 与 CLI/脚本的令牌脱钩，且退出后陈旧令牌继续落盘

- **编号**: 134
- **严重度**: S4（正确性/运维：CLI/脚本静默 403；与 F-130 无单实例叠加）
- **攻击面**: A14（本轮新增）
- **发现时间**: 2026-11-30T00:55:00Z
- **发现者会话**: night-audit-2026-11-30-round2
- **状态**: 待修复

## 复现（必须）

```sh
cd creance-audit/harness/tools/r19-security-layers
BIN=.../creance sh run_all.sh evidence
cat evidence/evidence-token-overwrite.txt
```

实测：

```
serve1 (:5173) page token: 1a96f3c4191e…
profile token file before : 1a96f3c4191e…
serve2 (:5174) pid=... "creance workbench on ..."
profile token file after  : fab367ff6bc6…        ← 被第二个 serve 覆盖
file token vs serve1      : 403                  ← 仍在跑的 serve1 不认文件里的新令牌
serve1 page token vs serve1: 404                 ← serve1 只认自己的内存令牌
token file after serve2 exited: fab367ff…        ← 陈旧令牌留在盘上，serve1 仍不认
```

- **期望**: 同一 profile 的多入口（Tauri 壳的 in-process serve + CLI `creance serve`，或两个 CLI serve）不互相破坏；令牌文件只有"当前服务"写，或至少写入者/使用者能对账。
- **实际**: `serve()` 每次启动都 `creance_vm::token()` + `persist_token`（`crates/creance/src/serve.rs:42-44,88-91`），无锁、无 owner 记录、无"已有 serve 在跑"检测。后启动者覆盖文件；先启动者继续用启动时的内存令牌，任何读文件的 CLI/脚本/测试从此对先启动者 403，直到先启动者重启。serve 退出时也不删文件。Tauri 壳（`app/src/main.rs:83-92`）与 CLI serve 可同 profile 并发，正是这个冲突的常见组合。

## 根因猜测

令牌持久化 + 进程级内存令牌是两份真源，没有 single-instance/lease（F-130 同一缺口）；`persist_token` 忽略写失败、无 PID/端口写入，调用方无法验证文件属于哪个 serve 实例。

## 未验证想法

两个 serve 同时操作同一 profile store 的写冲突由 `with_store_lock` 串行化，但连接/端口/exit-bind 等控制面状态未验证并发语义（不在本轮范围）。

## 建议修复方向（供第二天的人参考，非结论）

在 profile 上加 serve single-instance 锁（pid+port 写入 `<profile>/serve.lock`）；令牌文件内容改成 `{pid,port,token}` 或失败即拒绝第二个 serve；退出时删文件；至少让读令牌的调用方先探测 `/api/status` 并区分 403/不可达。Tauri 壳应检测已有 serve 而不是盲目再起一个。
