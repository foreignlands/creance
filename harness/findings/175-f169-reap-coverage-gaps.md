# FINDING-175: F-169 的回收只修了两条路：reap_orphans 与通用 pidfile::stop 仍不收割

- **编号**: 175
- **严重度**: S5（僵尸占用轻微；kill -0 长期应答可能误导外部探测）
- **攻击面**: C3/进程生命周期（F-169 修复面残留）
- **发现时间**: 2026-12-14T21:50:00Z
- **发现者会话**: r10（audit/2026-12-15-r10）
- **状态**: 待修复（低优先）

## 复现（必须）

静态核对 + 调用面枚举（本节全部 `748dba2` 行号）。

1. `crates/creance-vm/src/tunnel.rs:135`（`reap_orphans`）：
   ```rust
   if pid != owned && pid > 1 {
       unsafe { libc::kill(pid, libc::SIGTERM) };
   }
   ```
   杀掉的孤儿若是**本进程自己的未收割孩子**（场景：`ensure_named` spawn 了 ssh、
   `pidfile::write` 失败且忘记 kill 的旧路径，或任何 pgrep 撞上自己 spawn 的进程），
   死后成僵尸挂在 gate 守护进程名下直到它退出。`reap_orphans` 在每次 closed tick
   都跑（gate/core.rs:388-393），但从不 waitpid。
2. `crates/creance-proxy/src/service.rs:470-504`（Linux `launch_supervised`）：
   spawn 中继后 `std::mem::forget(child)` —— 中继死后是僵尸；Linux 侧的
   `stop_local`（:330-358）用 `pidfile::stop`（SIGTERM，无 reap），被停的中继同样
   留在当初 spawn 它的进程名下。macOS 走 launchd，不受影响。
3. 对照（已修的形状）：`stop_now`/`stop_named` 现在都走
   `pidfile::signal` + `reap_later`（tunnel.rs:87-105）。

- **期望**: 本进程 spawn 且持有 pid 证据的进程，被任何一条自己的代码路径杀死后
  都被收割（F-169 的原则）。
- **实际**: 上述两点杀死后不收割。影响量级：僵尸无 fd/无内存，仅占内核进程槽并让
  `kill(pid,0)` 永久应答；没有任何 pid 文件再指向它们，`entry_alive` 不会再读到，
  误判面小——但「ps 里挂着一个僵尸的 creance 相关进程」对排查是噪音。

## 根因猜测

F-169 的修复范围按第 9 轮的发现（stop_now 留僵尸）裁剪，没有顺带覆盖同文件里
另一处 kill（reap_orphans）和 Linux 侧的 relay 停止。

## 未验证想法

- `reap_orphans` 撞上「自己 spawn 且 pidfile 写失败」孩子的概率：pidfile::write
  失败需要磁盘/权限异常，罕见。
- qemu/relay 的 `std::mem::forget` 是否也可以统一换 `reap_later`（语义相同，
  只是顺手）。

## 建议修复方向（供第二天的人参考，非结论）

reap_orphans 杀前查 `process_start_token` 是否自己的记录形态、杀后 `reap_later`；
Linux stop_local 在 SIGTERM/SIGKILL 后对 entry 调 `reap_later`。低优先。
