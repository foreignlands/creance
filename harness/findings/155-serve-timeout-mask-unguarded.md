# FINDING-155: 「到点放弃」的错误呈现在 serve 侧没有守护——把超时吞成「成功（空输出）」的变异全绿通过

- **编号**: 155
- **严重度**: S5（测试面缺口；行为本身今天是对的）
- **攻击面**: F 面（422f2db 的 F-146 serve 修复）
- **发现时间**: 2026-12-13T15:35Z
- **发现者会话**: r6 夜审（变异 s4）
- **状态**: 待修复（补测试即可）

## 复现（必须）

```sh
# 变异 s4（evidence/m-s4-creance.log）：crates/creance/src/serve.rs 的 guest_exec 里
#   GuestWait::TimedOut => Err(format!("客体在 {} 秒内没有答复", ...))
# 改成
#   GuestWait::TimedOut => Ok(std::process::Output { status: 0, stdout: vec![], stderr: vec![] })
# cargo test --locked -p creance --lib  →  test result: ok. 77 passed; 0 failed（绿）
```

- **期望**: 这一改动（把「客体没有答复」谎报成「成功、无输出」——检测报「未安装」、安装报 200）应被某个测试变红。
- **实际**: 全绿。`a_guest_command_that_never_answers_is_given_up_at_its_budget` 直接调 `wait_bounded`（serve.rs:1825），断言的是它的 `GuestWait::TimedOut` 返回值——wait_bounded 本身没被变异，所以它绿；没有任何测试走 `guest_exec` 的超时→Err 路径。`every_guest_call_from_the_workbench_waits_within_a_budget` 只钉「调用方写了 _BUDGET」，不钉「超时要变成 Err」。

## 后果

今天行为是对的（超时会变成 409 + 中文错误行）；缺的是防回归的钉。将来任何人把该分支改成 `Ok(空)`（例如为了让重试逻辑省事），检测会假报「未安装」、安装会假报成功而实际什么都没装——且 152 的无时限站点说明这类回归真的会发生。

## 根因猜测

422f2db 的行为测试从 `wait_bounded` 层进入（能测到预算、能测到 transport 被杀），但没有一个端到端测试（serve 的 route() 层）覆盖「超时 → 调用方看到错误」这一跳。

## 未验证想法

- 补法：一个假 guest_exec 路径的表驱动测试，或在 `every_guest_call...` 钉里加一行 `assert!(prod.contains("GuestWait::TimedOut => Err"))`。

## 建议修复方向（供第二天的人参考，非结论）

两者都便宜：route 层测试最诚实；文本钉次之但够用（该分支只有一行）。
