# FINDING-186: pty.spawn 的子进程继承多余的从端描述符（实测 3 个），且 term.rs 的「恐慌路径也覆盖」文档宣称与新结构不符

- **编号**: 186
- **严重度**: S5（两条都是卫生/文档级：多余描述符今天无后果——它们全部随 ssh
  退出而关闭，「父进程不持从端→子退出即 EOF」的已测性质不受影响；恐慌路径
  当前没有具名入口。但两条都是 6d96e23 引入或改写的地方，记账防漂移）
- **攻击面**: C/伪终端模块（6d96e23 新增 crates/creance-vm/src/pty.rs）
- **发现时间**: 2026-12-15T08:50:00Z
- **发现者会话**: r13（audit/2026-12-15-r13）
- **状态**: 待修复（两处都是一行级：从端 open 加 O_CLOEXEC 语义的考虑 +
  文档措辞或 KillOnDrop 护栏）

## 复现（必须）

探针 `harness/tools/r30-delta-6cea56c/pty-fd-probe/main.rs`（path-dep 到
`git archive 6cea56c` 的 creance-vm，本轮实跑）：

```sh
cargo run --manifest-path /tmp/creance-audit-r13/fdprobe/Cargo.toml
# → child-side slave descriptors: 3
# → raw: "n/dev/ttys002\r\nn/dev/ttys002\r\nn/dev/ttys002\r\n---END---\r\n"
```

子进程（/bin/sh）持有 **3 个**从端描述符：fd 0、fd 1 之外至少多一个。
产物二进制与源码都在 `harness/tools/r30-delta-6cea56c/` 与
`/tmp/creance-audit-r13/`。

静态定位（行号以 `6cea56c` 为准）：

- `crates/creance-vm/src/pty.rs:105-107` `open_slave()`：`libc::open(…,
  O_RDWR|O_NOCTTY|extra_flags)` **无 O_CLOEXEC**。spawn 里这份描述符一份
  `try_clone` 后给 stdin、一份 move 给 stdout（pty.rs:147-149）；
  `Command` 在 fork+exec 里对它 `dup2` 到 0/1 之后，原编号的副本因为没有
  CLOEXEC 也没有 Rust 运行时的关闭记录，留在了 exec 后的子进程里
  （父进程侧的两份在 `pty.rs:152-155` 被 take/drop 掉——父进程确实不持，
  这一点有测试钉）。
- `crates/creance/src/term.rs:7`：模块文档宣称「WS 关闭=ssh 子进程必被杀
  （kill 在 scope end，**恐慌路径也覆盖**）」。新的 `session()`
  （term.rs:182-249）里 `Child` 是裸值，杀进程只在三条显式路径
  （两处 try_clone 失败的 `end(&mut child)` 与循环后的 `end(&mut child)`，
  term.rs:184-201、246）；一旦中途 panic（今天没有具名的 panic 入口：
  `ws::read_frame` 全程 Option、pty 操作全返回 Result），unwind 跳过 `end`，
  ssh 存活成孤儿，`session()` 的返回值没人收。

- **期望**: 文档如实；子进程的描述符集恰好是 0/1（加上它本该有的 stderr）。
- **实际**: 子进程多带从端描述符；文档的恐慌宣称没有对应机制（旧结构同样
  没有护栏，这是把旧文档原样带到了新模块上）。

## 根因猜测

pty.rs 的 unsafe 段刻意只给了主端 FD_CLOEXEC（pty.rs:69-76，防止 serve 的
子进程继承主端——这个是对的）；从端因为「就是要交给子进程」而没有加
CLOEXEC，但 Rust `Command` 传 File 型 Stdio 的路径在 exec 后留下的副本
需要 CLOEXEC 才会消失。term.rs 的文档行是 0.8.5 时代「kill 在 scope end」
的说法，6d96e23 把会话抽成 `session()` 之后「scope」不再覆盖整段。

## 未验证想法

- 多余描述符在 ssh 之外的取值（如未来给 ssh 配 ControlMaster、或 agent 模板
  改成 exec 出别的进程）下是否开始有后果——今天 ssh 的子进程树全都在
  exec 链上，进程退出全关，无泄漏通道可探。
- Linux 上 dup2 后副本是否同样残留（本轮只有 macOS 实测；机制上 fork+exec
  的副本残留与平台无关，但没在 Linux 上跑过探针）。

## 建议修复方向（供第二天的人参考，非结论）

三选一（成本递增）：① 文档措辞改成如实的「每条正常与句柄失败路径都杀」；
② `open_slave` 保留无 CLOEXEC 的语义但在 spawn 里 exec 前对 >2 的从端副本
补 CLOEXEC（`Stdio::from` 的 fd 是自己开的，可以动手脚）；③ `session()`
用 KillOnDrop 护栏包住 `Child`（pty.rs 测试里已有同名先例）。若界面
（TerminalPane）那批会重构 session()，①③顺手，②可缓。
