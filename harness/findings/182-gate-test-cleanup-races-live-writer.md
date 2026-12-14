# FINDING-182: gate 测试收尾的 remove_dir_all 与未 join 的看门狗线程竞速：负载下可假红（DirectoryNotEmpty）

- **编号**: 182
- **严重度**: S5（测试卫生；产品代码无恙，本轮基线已按红-重跑-绿处理）
- **攻击面**: C3/gate 测试面（Gate::shutdown 不 join）
- **发现时间**: 2026-12-15T05:05:00Z
- **发现者会话**: r11（audit/2026-12-15-r11）
- **状态**: 待修复（低优先，与 F-164 同族）

## 复现（必须）

本轮实况（`harness/tools/r28-delta-748dba2/evidence/mut-clean.out`）：

```
---- gate::tests::stale_sample_launched_before_close_cannot_convict_the_reopened_gate
thread ... panicked at crates/creance-gate/src/gate/tests.rs:1304:34:
called `Result::unwrap()` on an `Err` value: Os { code: 66, kind: DirectoryNotEmpty }
```

环境：/tmp/r28-ws（4ba31ed 干净树）跑三个 crate 的 --lib，同时本机另一个 cargo 构建
（creance 主工作树的 ci.sh）在跑——高负载。同一测试随后单独重跑两遍全绿（RC=0/RC2=0），
同一干净树的全量三 crate 重跑（mut-clean2.out）也绿；本工作树完整 `sh scripts/ci.sh`
（ci-r28.log，CI_EXIT=0）同一测试绿。

机制（`4ba31ed`）：

1. `GateHandle::drop` → `Gate::shutdown()`（gate/mod.rs:516-522、core.rs:887-898）：
   只置 `shutdown` 旗 + 唤醒 accept 线程，**不 join** 看门狗/采样线程。
2. 测试末尾 `fs::remove_dir_all(&profile).unwrap()`（tests.rs:1304 等，全文件几十处同型）。
3. 看门狗线程在被旗停住之前恰好在写出口证据采样（写进 profile 目录）→ 文件在
   remove_dir_all 扫描之后、unlink 之前落进某个子目录 → `ENOTEMPTY`（code 66）→
   unwrap panic → 假红。
- **期望**: 测试收尾在「所有会写 profile 的线程停妥」之后。
- **实际**: shutdown 是「请停」不是「停了」；负载放大窗口。

## 根因猜测

`Gate::shutdown` 的语义是协作式停止（生产守护进程退场够用），测试把它当同步栅栏用。
F-164 记过同族（行为测试真 sleep、kill→assert 竞速），这一处是它的第三种形状：
「drop 不等线程，删目录不等作者」。

## 未验证想法

- 是否也偶发于托管 CI（Linux，负载不同）——没有托管 CI 日志可查（任务书：353525a
  之后九个提交托管 CI 未跑）。
- 同型收尾在 tests.rs 里有几十处（`remove_dir_all(&profile).unwrap()`），理论上每处
  都有这个窗口；只实证了这一例。

## 建议修复方向（供第二天的人参考，非结论）

测试侧：收尾前 `wait_sample_taken` 已有的做法推广——或给 GateHandle 加 `join()` 变体
供测试用。产品侧不必动（守护进程退场不欠任何人一个 join）。重跑即绿的假红按本轮
惯例处理：重跑、证据里注明并发构建的负载背景。
