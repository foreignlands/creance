# FINDING-169: `stop_now` 杀掉隧道后不收割——每个被杀的 ssh 成 daemon 名下的僵尸直到守护进程退出；外部 `kill -0` 探测会被僵尸骗过

- **编号**: 169
- **严重度**: S5（资源小泄漏 + 可观测性误判；F-146 纪律「看门狗不为任何东西停住」的代价）
- **攻击面**: C3（gate 看门狗/F-159 修复面）
- **发现时间**: 2026-12-15（夜审 r9，静态 + 主会话日志交叉实证）
- **发现者会话**: r9 夜审
- **状态**: 待修复

## 复现（必须）

代码（f1da8a1）：

1. `tunnel::ensure`（tunnel.rs:42-56）`Command::spawn` 后丢弃 Child 句柄
   ——隧道 ssh 是 gate-daemon 的子进程，无人 wait；
2. 修复路径 `stop_now`（tunnel.rs:85-95）：`libc::kill(pid, SIGKILL)` 后
   `remove_file(pid_file)`，**不 waitpid**；
3. 僵尸收割的唯一通道是 `pidfile::entry_alive` 里的
   `waitpid(pid, WNOHANG)`（pidfile.rs:111-113，F-027）——但那只发生在
   「恰好对这个 pid 调用 entry_alive」时；pid 文件已被 stop_now 删除，
   之后 `ensure` 对的是新 pid 文件，旧 pid 的僵尸无人问津。

实证（主会话日志，`wire-break-n9b.log:41`）：freeze 段 +37s 新隧道已起、
旧 pid 53186 已被 SIGKILL；+77s 脚本 `kill -0 53186` 仍成功并打了
`SIGCONT pid 53186`——kill -0 对僵尸成功。这正是本条的直接可见后果：
任何按 `kill -0`/`ps` 判断「隧道是否还在」的外部脚本或人都会被僵尸骗过
（主会话任务书自己把这行标注为「脚本的误判」，但误判的土壤是产品的
不收割）。

- **期望**: 杀完收割（父进程 waitpid 一次即可），或注释声明僵尸的寿命。
- **实际**: 每授权至多 3 个僵尸（max_heals=3），daemon 生命周期内累积；
  `ps`/`kill -0` 的第三方判断失真。

## 根因猜测

F-146 要求看门狗不被任何等待停住；`stop_now` 把「不等」实现成了「也不收」，
而收割其实不需要等（WNOHANG 即返回）。

## 未验证想法

- 僵尸是否会在 daemon 内部其它 pidfile 调用中被顺带收割（同 pid 复用
  概率低，pid 空间大）——按「不收割」记录。
- 每个僵尸占用的内核对象大小与 daemon 生命周期上限（长跑实例数月？）
  ——量级小，定 S5 的原因。

## 建议修复方向（供第二天的人参考，非结论）

- `stop_now` 在 kill 后补一行 `pidfile::entry_alive(&entry)`（WNOHANG
  探测顺带收割僵尸，恰好复用 F-027 的原语）；不动等待语义。
