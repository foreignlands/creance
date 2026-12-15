# STATE — 2026-12-15（夜审第 13 轮终稿）

> 第 13 轮（2026-12-15，对象 6cea56c：564bac4 = F-183 修复 + 生命周期接缝、
> 6d96e23 = resize/pty、31d6a7a = 测试）。判词与逐条复核见
> `SUMMARY-2026-12-15-r13.md`；历史在 `STATE-2026-12-15-r*.md` 与
> `SUMMARY-2026-12-15-r*.md`。

## 已覆盖（第 13 轮）

- F-183 修复复核：报告的全部读口（报告端点/事件/doctor/readiness/setup-progress/
  终端通道/CLI 输出）逐一过——摘要化已闭合最后一个免令牌读口；brief 的 id/层
  是常量（parse_guest_probe_line 层恒 "guest"、期望集过滤、transport 项常量），
  客体写不进。实机 GET-only 探针（自有构建、隔离 profile）+ 主会话 n13 双证。
- 接缝复核：16 格、stop 记号无窗、catch_unwind 范围、客户端断开语义全部走查；
  独立变异 8 个（r19 的 l1/l2/l4/l9/l11 原字面量重做全数红在相同点名测试 +
  自加 s1/s2/s3）；s3 存活 → F-184。
- resize 批复核：边界同一套常量、unsafe 走查无泄漏路、收尾路径全杀；
  F-185（无节流）、F-186（子进程多余从端描述符实测 3 个 + 文档漂移）。
- 修正任务书 B.7 前提：setup/up/stop 有 lifecycle.lock 跨进程互斥
  （lifecycle.rs）；真实剩余缺口 = escape-test 不取锁（旧行为，未立案）。

## 进行中

无。本轮收尾，改动已提交在 `audit/2026-12-15-r13`（不推送）。

## 下一步（按序 3 条）

1. 主会话 P1 界面批次合入后：接缝闭包化那刀（F-184 的修法）+ `TerminalPane`
   接 `/api/stop` 与 `security` 字段时的应答行为测试；届时 F-185 的节流
   （control() 同尺寸去抖+最小间隔）顺手做。
2. 业主拍板：D12 措辞（排除表改「本机任何能连回环的进程」还是把两步读立案）；
   D11/D10 照旧。
3. 带订阅实机一轮（业主在场）：FRESH setup；F-179 的探针挂死→Unknown 实测；
   escape-test 与 CLI 生命周期命令交错的「检查对着停了的环境写 transport
   escape」实测（需要 guest+开闸时序）。

## 关键记忆（本轮学到的非显然事实，≤10）

1. `push_event` 只留 value 的 `error` 键——检查线程把整份报告 JSON 当 value
   传进去也不泄漏（serve.rs:1570-1573）；「报告没有 error 键」是这个安全性质
   的承重墙，改报告 schema 时要想到它。
2. 客体写的探针行：层恒 "guest"（parse_guest_probe_line），id 必须在
   `expected`（含三个 sock 字面量）否则进冲突；冲突与探针缺失都落进
   id="transport"/layer="transport" 的常量项（cmds/vm.rs:117）——brief 的
   id/层因此全是宿主常量。
3. `cmd_setup/cmd_up/cmd_stop` 都取 profile 级 OS 文件锁（lifecycle.rs），
   serve 臂调它们——CLI 与 serve 之间**有**互斥；任务书 B.7 的前提只对
   escape-test 成立（它不取锁）。
4. 停止环境对「实例已创建但未运行」会拒检并**保留旧报告**（cmds/vm.rs:184-192
   existing_stopped_instance 早退）；写「环境未运行，guest 内探针未执行」的
   NotEnforced 报告只在实例标记不存在时发生——r12 复核里说的「检查排在停止
   之后出假报告」在新版已经被接缝挡住，旧版在实机上写坏过（n13-old：
   21→10 items + transport=escaped）。
5. macOS 伪终端：从端没被打开过之前主端 TIOCSWINSZ 是 ENOTTY——尺寸必须在
   spawn 时、从端描述符还握着的时候设（pty.rs 注释与实现一致，实机 p1r3 证）。
6. pty.spawn 的子进程带 3 个从端描述符（从端 open 无 O_CLOEXEC，Command 的
   File-Stdio dup2 后副本 exec 残留）——今天无后果（全随 ssh 退出关闭），
   F-186 记账。
7. `-tt` 让 ssh 认为自己有终端，所以 ssh 逃逸字符（行首 `~.` / `~^Z`）在这条
   通道里一直生效——不是伪终端带来的（主会话记录，p1r3 实机复证 `~.` 断会话）。
8. 主会话 n13-old 实机演示了 r12 那个洞的实际后果形状：检查在停止下 0.5s
   失败并**覆盖**了 21 items 的真报告——「报告被写坏」的证据以后引用这份日志。
9. 两步取令牌（GET / 的 meta → 带令牌调用）对任意本机 uid 成立（回环无 uid
   检查）；威胁模型的书面排除只写了业主 uid——D12 措辞与书面排除不一致。
10. 本轮变异里 compile-error 的两个变体（第一版 s1 的 `Ok(stop())` 类型不
    推断、第一版 m11 移动了 value）提醒：精确字面量替换也要看类型检查——
    修正版都用「整块替换」避开了。

## 会话统计（第 13 轮）

新发现 3（184-186）；复核 3 个提交（F-183 修复、接缝、resize）；独立变异
8 个（7 红在点名测试、1 个按设计存活=F-184）；实机：serve 1 个（已停，
0 残留）、VM 0、开闸 0；累计 findings 186。
