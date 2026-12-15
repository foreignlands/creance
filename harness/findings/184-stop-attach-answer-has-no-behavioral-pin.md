# FINDING-184: 第二个停止的 202 挂接应答没有行为钉——把 run_id 从应答里删掉的变体全测试存活（s3）

- **编号**: 184
- **严重度**: S5（不破坏隔离：挂接应答丢 run_id 只影响「第二个停止的客户端能不能盯到那次停止何时结束」这一契约；`/api/stop` 目前没有任何界面调用者。但主会话申报的两处盲区之一自此有了具体的存活变体，不再是纯申报）
- **攻击面**: B/serve 生命周期接缝（564bac4 新增的 `/api/stop` 分支）
- **发现时间**: 2026-12-15T08:30:00Z
- **发现者会话**: r13（audit/2026-12-15-r13）
- **状态**: 待修复（修法见末节；与 r12 A.1 建议的接缝闭包重构是同一刀）

## 复现（必须）

变异脚本 `harness/tools/r30-delta-6cea56c/runs30.sh`（变异器 `mutate30.py`，
工作区 `/tmp/creance-audit-r13/ws30` = `git archive 6cea56c`，基线 clean 绿：
52 passed；变异逐个精确字面量、恰好匹配一次）：

```sh
sh harness/tools/r30-delta-6cea56c/runs30.sh s3
grep -E "test result" harness/tools/r30-delta-6cea56c/r30-s3.out
# → m/…/r30-s3.out: "s3: applied" + "test result: ok. 52 passed; 0 failed"
```

变体 s3：把 stop 臂挂接分支（serve.rs:926，`already_running: Some(true)` 的
那一处，其后紧跟 serve.rs:931 `Ok((run_id, false)) => run_id,`）里的
`run_id: Some(run_id)` 换成 `run_id: None`——第二个停止的 202 应答不再带
进行中那次停止的 run_id。

- **期望**: 有测试红（挂接契约「同一 run_id」被破坏）。
- **实际**: **52 passed; 0 failed——全套存活**。同批对照：m1/m2/m4/m9/m11/s1/s2
  全部红在点名测试（`harness/tools/r30-delta-6cea56c/r30-*.out`）。
  接缝测试 `the_seam_begins_under_the_lock_or_refuses_without_beginning`
  断言的是 `lifecycle_begin` 的返回值 `Ok((run, true))`（begin_job 的返回），
  不是臂的 HTTP 应答；没有任何测试在停真机停止的情况下打 `/api/stop`。

## 根因猜测

serve.rs:913-934（stop 臂）的挂接分支（202 + `already_running: Some(true)` +
同一 run_id）只在「真有停止进行中」时可达，而单测不放过任何臂越过第一行
（`begin_job` 不挂接就会打到进程配置 profile 上的真停止）——这正是主会话
在 r19 摘要里申报的两处「没有变异体」之一（「/api/stop 分支里接缝之后的真实
工作」）的**应答半边**。源码钉
`each_lifecycle_arm_is_the_seam_and_then_its_work`（serve.rs:3132 起）钉的是
「臂的第一行是接缝、真实工作在接缝之后」的结构，钉不住应答体的内容。

主会话证据 n13-new.log 里「a second stop while the stop runs: 202 accepted,
already_running=True」是实机上**正常形状**的一例，不是对 run_id 缺失的回归
探针——变异证明这条契约目前零覆盖。

## 未验证想法

- 挂接应答的 `accepted: true` 是否被任何（未来的）界面重载逻辑当作「我的停止
  被接受」而无条件清本地状态——界面还没接 `/api/stop`，无从验证。
- 同族盲区的另外两半（setup/up 臂的 202 应答体、stop 臂拒绝路径
  `Err(said) => return lifecycle_refused(said)` 的线上形状）本轮没有逐个造
  存活变体，预计同样存活（同一可达性论证）。

## 建议修复方向（供第二天的人参考，非结论）

即 r12 A.1 的那刀：把「取锁→问→照办」抽成 `lifecycle_begin(ctx, action,
begin)` 已经有了；再进一步把各臂的**真实工作**作为闭包参数（如
`stop_arm(ctx, stop: impl FnOnce() -> (u16, Value))`），臂变薄、单测对
`stop_arm` 传真闭包即可行为级覆盖「第一次停止的 200/409、挂接的 202、拒绝
的 409」四种应答，不需要注入假命令。与 P1 界面接 `/api/stop` 同批做即可，
不阻塞本轮。
