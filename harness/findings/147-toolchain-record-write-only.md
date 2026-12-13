# FINDING-147: toolchain-missing 记录是只写的——「为 status 保存」那一腿没接线；工作台用户永远看不到工具链不完整的答复

- **编号**: 147
- **严重度**: S4（状态真实性与产品契约：S1 修复声明的「up 如实告知」只到达 CLI stderr）
- **攻击面**: H1（产品契约句）/ 测试管线邻接
- **发现时间**: 2026-12-13T16:45Z
- **发现者会话**: r5-night（audit/2026-12-13-r5 @ `2f0da71`）
- **状态**: 新发现（代码级确认；`docs/OPEN-ITEMS-2026-12-13.md` 第二节已自报「告警只在命令行
  和 serve 日志里」并排进 P1——本条把它立案并补上「连宿主侧记录也没有读者」这一半）

## 复现（代码级）

```sh
cd <repo @2f0da71>
grep -rn "toolchain::recorded" crates/ app/ ui/src        # 零命中（测试除外）
grep -rn "toolchain" ui/src/api/types.gen.ts              # 零命中：UI 类型里没有这个字段
grep -rn "toolchain" crates/creance/src/api.rs            # 零命中
```

- **期望**: `crates/creance/src/toolchain.rs:8-10` 的模块注释——「the answer is kept on the
  host for the status to show」；S1 修复（c5bc11a）的声明——`up`「keeps the answer for
  the status」。即 status（`/api/status` 与 CLI status）会呈现这份记录。
- **实际**:
  - 写入者存在：`refresh()`（toolchain.rs:47-52）经 `write_private_atomic` 原子写 0600
    （`crates/creance-vm/src/lib.rs` write_private_atomic，temp+rename，实现正确）；
  - 读者不存在：`recorded()`（toolchain.rs:56-60）**没有任何生产调用者**（全仓库仅测试引用）；
    `/api/status` 的 `StatusResponse`（serve.rs:1544-1560）不带工具链字段；UI 类型
    （`ui/src/api/types.gen.ts`）没有 toolchain 字段；
  - 唯一送达路径是 `cmd_up` 的 `eprintln!`（cmds/vm.rs:639-645）——CLI 用户在终端看一次，
    serve 进程把它写进自己的 stderr 日志；`/api/up` 事件载荷是 `Value::Null`
    （serve.rs:737-745），工作台只拿到退出码；
  - 同时 `environment-ready` 标记无条件落盘（cmds/vm.rs:650-661）→ `/api/status` 报
    `environment_ready: true` → 向导按「环境已就绪」走完 onboarding。

即：工作台用户（产品主路径）在工具链缺了出口核心/浏览器/Xvnc 的环境上看到的是
「环境已就绪」，没有任何可行动信号；CLI 用户看到一次 stderr 告警。谁读 `state/toolchain-missing`：
没有人。

## 根因猜测

S1 修复把「问客体」和「记答案」都做完了，但没有接到 status 呈现上——主会话自己已在
OPEN-ITEMS 承认前一半（界面呈现排在 P1 的「Rust 侧就绪判定」），但「记录无读者」这一半
（模块注释的 status 声明与代码不符）没有被指出，属于 S1 判词需要打折的部分。

## 未验证想法

- `creance diagnose` 是否应读这份记录（现只读 boot contract）——未查证需求面。
- `write_private_atomic` 的 0600 权限已在代码层确认，未在磁盘上实测 mode（同类断言在
  serve 令牌文件上已有测试先例，此处无测试钉）。

## 建议修复方向（供第二天的人参考，非结论）

- P1 的就绪判定吃下它：`/api/status` 增加 `toolchain_missing` 字段（读 `recorded()`），
  向导/盾牌按 required 缺失降级呈现；
- 或最小改：把 warnings 事件化（up 线程的 `finish_up_run` 已有事件通道，载荷现在是 Null）。

## 证据

- `grep` 输出如上（recorded 零生产读者、types.gen.ts 无字段）；
- `/tmp/creance-j1-1213/evidence/s1-outcome.log`（实机：CLI 告警确实打印、宿主记录与客体
  章一致——送达链的前一半成立，后一半不存在）。
