# FINDING-174: F-021 回归测试有 kill→assert 竞态：删掉令牌校验的变异体在它上面存活

- **编号**: 174
- **严重度**: S5（测试卫生；被钉的保护本身无恙，钉子是漏的）
- **攻击面**: C3/pidfile 令牌防线（FINDING-021 回归）+ 本轮变异验证
- **发现时间**: 2026-12-14T21:30:00Z
- **发现者会话**: r10（audit/2026-12-15-r10，变异 m15）
- **状态**: 待修复（一行 settle sleep）

## 复现（必须）

工具与证据：`harness/tools/r27-delta-f1da8a1/`（mutate27.py m15、probe15、probe15b，
evidence/probe15-HEAD.out、probe15-m15.out、m15-workspace-5runs.out）。

变异 m15（`crates/creance-vm/src/pidfile.rs` signal() 的 `if entry_alive(&entry)` →
`if signal_alive(entry.pid)`，即删掉启动时间令牌校验，只查进程在不在）：

```sh
python3 harness/tools/r27-delta-f1da8a1/mutate27.py apply m15
touch -t 203001010101 crates/creance-vm/src/pidfile.rs   # 破同秒 mtime 新鲜度
cargo test --locked -p creance-vm --lib -- pidfile::tests::forged_start_token_never_kills_a_victim
```

- **期望**: 变异后该测试必须红（这个测试就是为它立的，FINDING-021）。
- **实际**: 5/5 绿（evidence/m15-workspace-5runs.out）。而同一变异代码下：
  - 独立探针（probe15，bin）证明 kill 真的发出且受害者真的死了：
    `try_wait = Ok(Some("exited"))`（evidence/probe15-m15.out；HEAD 对照 Ok(None)）；
  - 1:1 复刻的 libtest 探针（probe15b）在 try_wait 前睡 300ms → 测试红
    （`try_wait = Ok(Some(ExitStatus(unix_wait_status(15))))`）；
  - 在 signal() 内加一次无害的 `ps` 调用（多几十毫秒）→ 测试立刻红。
- 结论：kill 发出、受害者毫秒级死于 SIGTERM，但测试在 stop() 返回后**立刻**
  try_wait，跑赢了子进程的死亡调度 → `Ok(None)` → 断言「没杀」成立 → 变异体存活。
  变异 m15b（`if true` 无条件杀）同样 5/5 绿；m15e（kill 指向测试进程自身）证明
  分支确实执行。

## 根因猜测

crates/creance-vm/src/pidfile.rs:306-326
`forged_start_token_never_kills_a_victim`：`stop(&file)` 之后没有任何 settle 等待
直接 `try_wait().expect(...)`。同文件的
`zombie_children_read_as_dead_and_get_reaped`（:286，sleep 150ms）与
`the_reaper_only_reaps_the_process_the_entry_recorded`（:346/:353）都睡过再判，
唯独这个没有。杀进程是异步生效的，「立刻查还活着」证明不了「不会被杀」。

## 未验证想法

- 该竞态在慢机/高负载上是否偶尔反向（假红）——概率低但同一根源。
- 主会话 mutation-r15 的 48 个变异体没包含这一处的令牌校验变异，所以它的
  「48 全红在点名测试」与本发现不冲突（t5 变的是别的行，且 stop_now 测试有 sleep）。

## 建议修复方向（供第二天的人参考，非结论）

`stop(&file)` 与 try_wait 之间加 150-300ms（与同文件其它测试一致）；或改判据为
「轮询 300ms 内 kill(pid,0) 一直应答才算存活证据」。修完把 m15/m15b 收进
regression 变异集，防止钉子再松。
