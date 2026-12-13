# FINDING-152: F-146 只修了看门狗与工作台 guest_exec——d85d6c0 上仍有九处无时限客体调用，一个卡住的 sh 仍能冻结桌面开关、gate-open、up 和 escape-test

- **编号**: 152
- **严重度**: S3
- **攻击面**: C3/D 面（F-146 修复面 1af67f8/422f2db 之外的同族站点）
- **发现时间**: 2026-12-13T15:45Z
- **发现者会话**: r6 夜审（主会话同时独立列出并已在修）
- **状态**: 待修复（主会话修复方向：`guest_script` 默认带时限、`feed_script` 拒绝无期限——未提交，不在 d85d6c0）

## 复现（必须）

```sh
grep -rn "vm::guest_script(" crates --include='*.rs' | grep -v _within
# d85d6c0 上的无时限站点（每处都可被「客体 STOP 一个 sh」挂到天荒地老，
# 与 F-146 的原始原语相同）：
```

| 站点 | 调用 | 挂住的后果 |
|---|---|---|
| `crates/creance/src/serve.rs:506` | desktop_open: `creance-oauth start` | **连接槽 + 服务线程永久占用**；MAX_CONNECTIONS=64，一次卡住的桌面点击即开始漏槽 |
| `crates/creance/src/serve.rs:511` | desktop_open: status 复核 | 同上 |
| `crates/creance/src/serve.rs:532` | desktop_close: stop | 同上 |
| `crates/creance/src/gateopen.rs:186` | 开闸时区写（best-effort 本意，阻塞非 best-effort） | gate-open 流程挂死（CLI 无限等） |
| `crates/creance/src/cmds/vm.rs:388` | sync_guest_gate（up） | up 挂死在第一次尝试（40 次重试在 Ok 判定下到不了第二次） |
| `crates/creance/src/cmds/vm.rs:714` | oauth 通道 start | CLI 挂死 |
| `crates/creance/src/cmds/vm.rs:726` | oauth 通道 stop | 通道回收挂死 |
| `crates/creance/src/cmds/vm.rs:186` | escape-test | 审计命令挂死 |
| `crates/creance-vm/src/qemu/mod.rs:385,473` | QEMU 运行时探测/检查（Linux 静态审） | 同族 |

- **期望**: 同 F-146：任何客体调用都应有预算；放弃后只损失该次调用。
- **实际**: 这九处仍是 `budget=None` 的 `feed_script`（wait_with_output 等 EOF——继承 stdout 的子进程卡多久等多久）。

## 根因猜测

`crates/creance-vm/src/vm.rs:484-486`：`guest_script` 本身不带时限，预算是每个调用方的自觉。1af67f8/422f2db 只把「当时已知会挂」的三处推送与工作台通道改了；同一原语在其他Caller 上原样存在。

## 未验证想法

- 桌面 open/close 挂死后用户能否通过其他 API 把槽逼出来：槽只在连接断开时回收，挂死的 handler 永不返回 → 槽不回收（代码层确定，未实机数槽）。
- QEMU 站点在 Linux 运行时上的实际行为未实机（本机只有 macOS）。

## 建议修复方向（供第二天的人参考，非结论）

按主会话方向：`guest_script` 默认带保守预算（如 60s），`feed_script(None)` 编译期拒绝；确需更长的（安装 15min）显式传。桌面/escape/oauth 属短命令，30s 足够。
