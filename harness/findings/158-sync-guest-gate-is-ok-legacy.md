# FINDING-158: `sync_guest_gate` 仍按「传输进程及时返回」判定推送成功——`guest_script_within(...).is_ok()` 沿用了 F-150 判死的同型，第一次快败即返回，材料没落客体重试循环也不再试

- **编号**: 158
- **严重度**: S5（可用性/正确性；方向 fail-closed，watchdog 兜底存在）
- **攻击面**: C3/F-150 修复面残留（`crates/creance/src/cmds/vm.rs:396-415`，fd37b6f 加了预算但保留了旧判定）
- **发现时间**: 2026-12-14T01:15Z
- **发现者会话**: r7 夜审（源码审查）
- **状态**: 待修复（一处 `is_ok()` 的语义修正）

## 复现（必须）

```sh
sed -n '396,415p' crates/creance/src/cmds/vm.rs
# 关键行：
#   creance_vm::vm::guest_script_within(profile, instance, &format!(...), GATE_SYNC_BUDGET)
#     .is_ok()
# guest_script_within 是「只取 stdout」的平调用（vm.rs:513 `.map(|answer| answer.stdout)`）——
# 退出码被丢弃：ssh 对未就绪/停机客体快败（exit 255）时同样返回 Ok("")。
```

- **期望**: `up` 路径的 gate 材料下发循环（40 次 × 0.5s）应当在「客体真收下」之前保持重试——这正是 F-150 对看门狗推送定下的语义（现在走 `guest_script_ok_within` + 回读一致 + marker）。
- **实际**: 循环体内的 `is_ok()` 在第一次 ssh 快败时即为真 → `return`，循环的 40 次重试实际只剩 1 次；`~/.creance-gate` 没落盘，`up` 照样报成功。兜底是看门狗的 marker 缺失重推（首 tick 尝试 + 约 10s 节流）——但那只存在于守护进程活着且已开的场景。

## 后果（按通道分解）

- **macOS/Lima（ssh -R fallback）**：`~/.creance-gate` 只喂 vsock 桥（gatebridge），fallback 下 guest 端口本就属于隧道——材料缺失无行为影响。**无害**。
- **QEMU/vsock 形态（Linux，未实机）**：控制面材料缺到看门狗下一次成功重推为止；控制桥认证不可用期间 fail-closed（guest 调不了控制口），可用性损失而非新通路。若守护进程从未打开闸（`up` 后不 `gate-open`），材料一直不落——但那时也无人消费它。

## 根因猜测

fd37b6f 给 F-152 的九处站点补预算时，`sync_guest_gate` 拿到了 `GATE_SYNC_BUDGET` 但判定语义没跟着 F-150 一起改：F-150 修复清单里改的是 gate 侧 `push_material`（probe.rs:441 用 `guest_script_ok_within`），cmds/vm.rs 这一处不在推送主链上，被漏在了旧语义里。

## 未验证想法

- 端到端：QEMU 环境下 `up` 时 sshd 未就绪的窗口里快败 → 材料 0 落盘 → 观察看门狗收敛时延。本机无 Linux 实机，未验证；机制判断来自代码层。
- 变异验证：把 `.is_ok()` 换成 `.is_ok() && false`（永假）应让循环真正重试——现有测试是否红未做（该函数没有行为测试，只有 GATE_SYNC_BUDGET ≤ 10s 的数值钉）。

## 建议修复方向（供第二天的人参考，非结论）

与 F-150 对齐：改用 `guest_script_ok_within`（脚本自己带回读确认），或至少在循环条件里检查退出码语义；顺带给这个循环补一个「快败时重试」的行为测试（fake transport）。
