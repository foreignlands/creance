# FINDING-177: D11 场景的收闸原因误导业主：是会话用户在停核心，话却让业主「重新联网」

- **编号**: 177
- **严重度**: S5（运营文案；安全语义无恙——收闸方向 fail-closed 正确）
- **攻击面**: C3/gate 看门狗/F-159 修复面 + D11
- **发现时间**: 2026-12-14T22:20:00Z
- **发现者会话**: r10（audit/2026-12-15-r10）
- **状态**: 待修复（一句话文案）

## 复现（必须）

主会话实机证据：`/tmp/creance-j1-1213/evidence/wire-n10-restopper.log`（本轮已核对，
逐行支持主会话结论）：会话用户一秒内 SIGSTOP 每个新出口核心，第 18s 首次 noroute，
三次重起（+54/+99/+153s），第 207s 收闸：

```
gate=closed wire=off reason=客体的网络通路不通，自动修复没有成功；请重新联网，仍未恢复时重启环境
counts={"wire_give_up": 1, "wire_heal_restart": 3, ...}
```

- **期望**: 原因如实指向「客体里的出口核心被反复停住/无法维持」这一形态——它
  真正的对策是「重启环境并排查环境里在跑什么」，而不是「请重新联网」。
- **实际**: reason 与真断网形态共用同一条 WIRE_GIVE_UP 文案。在该场景里
  「重新联网」无效（通路是好的，是核心被停）；「重启环境」只是把 stopper 进程
  随环境清掉，agent 可以再起一个。业主按文案行动会在循环里打转。

## 根因猜测

crates/creance-gate/src/gate/core.rs:575（`watchdog.close_with(&mut inner,
WIRE_GIVE_UP)`）对三种 fault（Route/Path）与全部耗尽路径共用一条常量文案；
看门狗其实握有旁证（三次 `wire_heal_restart` 后核心仍然「不在/不答」，与
真断网的计数形状不同——前者 restart 计数满、后者常停在 confirming），但没有
用。

## 未验证想法

- 「restart 计数 ≥1 且 verdict 仍是 noroute」是否足以区分「被停住」与「真坏」
  （真坏时第一次修复后 verdict 常变成 coredown/notunnel？未实证）。
- 多语言/长度限制（reason 200 字节截断，mod.rs:329）下能否放下更长文案。

## 建议修复方向（供第二天的人参考，非结论）

`wire_heal_restart >= 2` 时给 WIRE_GIVE_UP 换一条文案：
「客体出口核心反复被重起仍不工作；若非网络问题，怀疑环境内有进程在停用出口核心，
请重启环境并检查」。一行常量 + 一个分支，不改语义。
