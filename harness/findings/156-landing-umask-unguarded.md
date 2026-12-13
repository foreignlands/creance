# FINDING-156: gate 材料落盘脚本的 `umask 077` 无守护——变异 r7-p2 全绿，材料文件 0600 的承诺没有测试钉住

- **编号**: 156
- **严重度**: S5（测试面缺口；今天的行为是对的）
- **攻击面**: C3/F-150 修复面（`Gate::landing` 的落盘形状）
- **发现时间**: 2026-12-14T01:10Z
- **发现者会话**: r7 夜审（变异 r7-p2）
- **状态**: 待修复（补一行文本钉或行为断言即可）

## 复现（必须）

```sh
REPO=/Users/shenyiyu/Documents/devin/creance-audit \
  sh harness/tools/r24-delta-03c4490/runs-r7.sh r7-p2
# 变异：crates/creance-gate/src/gate/core.rs 的 landing() 格式串里
#   "{before}umask 077; {write} > ..." -> "{before}{write} > ..."
#   （材料文件随 sshd 会话默认 umask 落成 0644）
# 输出（evidence/out-r7-p2.log）：
#   [r7-p2] test result: ok. 2 passed; 0 failed ...（the_marker_follows 过滤器全绿）
```

- **期望**: F-150 批次的落盘脚本承诺 `umask 077`——`~/.creance-gate`（bridge 端口 + bearer token）与 `~/.creance-wire`（AUTH 凭据）在客体里应为 0600；`cmds/vm.rs` 的 sync_guest_gate 注释也写明「0600：bridge 端口 + bearer」。
- **实际**: 去掉 `umask 077` 后整个测试套件照绿（LandingGuest 行为测试只看「回读一致才写 marker」，不看文件模式）。材料在客体里落成 0644。

## 后果

- 客体内其它本地账号可读/可改写 bearer token 与 wire AUTH 凭据。r7 FRESH 实测：客体 ssh 会话的默认 umask 是 **0002**（Lima 建号的 user 私有组），去掉 `umask 077` 后 `~/.creance-gate` 落成 **0664（组内可写）**；带上时实测 0600（`-rw-------`）。客体的真实用户只有会话用户，同 uid 边界内无新特权——**不构成新逃逸通路**；属「承诺无守护」的回归风险面（谁删掉这半句，测试不会叫）。

## 根因猜测

F-150 的行为测试（`the_marker_follows_a_push_the_guest_really_took`）从 LandingGuest 进入，断言 marker 与文件内容，从未断言文件模式；provision/landing 的文本钉也不含 umask（r7-p1 证明文本钉本身在起作用，只是没钉到这一句）。

## 未验证想法

- LandingGuest 的 harness 可以加一行 `[ "$(stat -c %a "$HOME/.creance-gate")" = 600 ]`；或往 `the_channel_into_the_guest_belongs_to_root` 同款的文本钉里加 umask 断言。

## 建议修复方向（供第二天的人参考，非结论）

LandingGuest 断言 0600（行为级最诚实）；顺带把 sync_guest_gate 里那份同形状脚本的 umask 一并钉住。
