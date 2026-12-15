# FINDING-185: 终端通道的 resize 帧没有节流——每帧一次 open+TIOCSWINSZ+close 加一次 SIGWINCH，可以对自己那条会话洪泛

- **编号**: 185
- **严重度**: S5（影响半径=打开终端通道的那一条会话自己：ssh 与客体内该终端。
  通道有令牌门（ws_gate），客体进程够不着宿主回环（loop-creance-n13.log），
  所以能洪泛的只有持有页面令牌的渲染进程自己。无跨会话、无宿主资源放大）
- **攻击面**: C/终端通道（6d96e23 新增的 resize 控制帧）
- **发现时间**: 2026-12-15T08:40:00Z
- **发现者会话**: r13（audit/2026-12-15-r13）
- **状态**: 待修复（低成本：同尺寸去抖 + 最小间隔节流；见末节）

## 复现（必须）

静态走查（行号以 `6cea56c` 为准；本轮未实跑洪泛——见「未验证想法」）：

- `crates/creance/src/term.rs:253-262` `control()`：每个 Text 帧先试
  `parse_output_ack`、再试 `parse_resize`（term.rs:95-103，边界 1..=500 列、
  1..=200 行，越界返回 None 不动作）；命中 resize 就
  `pty.resize(cols, rows).and_then(|()| pty.window_change(ssh))`——
  **没有同尺寸去抖，也没有最小间隔**；
- `crates/creance-vm/src/pty.rs:236-253` `set_size()`：每次 resize 都
  `open(从端, O_RDWR|O_NOCTTY)` → `TIOCSWINSZ` → `close`；
- `crates/creance-vm/src/pty.rs:203-211` `window_change()`：`kill(pid, SIGWINCH)`；
- `crates/creance/src/ws.rs:104`：单帧 1 MiB 帽；`term.rs:227` 的主循环逐帧
  同步处理——洪泛 resize 帧同时会饿死同一连接上的 Binary 输入（自饿）。

- **期望**: resize（或至少同尺寸重复帧）有某种节流，宿主/客体不被逐帧的
  ioctl+信号搅动。
- **实际**: 每帧全量执行。同一尺寸的帧与不同尺寸的帧成本相同；SIGWINCH 风暴
  直接交给 ssh（ssh 把每次都转成 guest 的 window-change），guest 的 TUI
  （如 top）按它自己的重画策略消化。

## 根因猜测

6d96e23 的控制帧是第一批（界面 `TerminalPane` 还没接），节流大概留给了界面
那一侧（xterm.js 只在尺寸真的变化时发帧）。服务端现在对「谁发来的帧、多密」
不做任何假设，等于把节流责任完全放在尚未存在的客户端上。

## 未验证想法

- 洪泛的实际量级未实测（每帧约 3 个系统调用 + 1 个信号，单会话内大概率只是
  自身变卡；没有量过每秒几千帧时 serve 线程的 CPU 占用与 guest 侧表现）。
- ssh 对 SIGWINCH 风暴是否有内部合并（OpenSSH 在信号处理里置位、事件循环
  里一次性发送？）未查证——若有合并，guest 侧实际收到的 window-change
  会远少于帧数。

## 建议修复方向（供第二天的人参考，非结论）

`control()` 里记下最近一次尺寸，相同则跳过；再加一个最小间隔（如 50ms）
或「最多每秒 N 次」的令牌桶。一行状态 + 一个时间戳，服务端单侧完成，不依赖
界面；顺带把「resize 在信号之前」的既有次序保持住（term.rs:257-260 注释）。
