# FINDING-162: `up` 侧 landing 的 after 参数无守护——注入 vsock 标记+forwarder 重启（F-A1 端口打架形态）整个套件全绿

- **编号**: 162
- **严重度**: S5（测试守护缺口；需要另一次代码改动才会变成活病）
- **攻击面**: C3/F-158 修复面（up 与看门狗的脚本分叉）
- **发现时间**: 2026-12-15（夜审 r8，变异 m2）
- **发现者会话**: r8 夜审（任务书 A3「两边分叉的风险」的执行版）
- **状态**: 待修复

## 复现（必须）

```sh
# 变异台：harness/tools/r25-delta-0750c79/run-r25.sh m2
# （scratch 工作区 = 0750c79 的 git archive；变异是精确字面量、必须恰好命中一次）
sh harness/tools/r25-delta-0750c79/run-r25.sh m2
```

注入（`crates/creance/src/cmds/vm.rs` 的 `gate_material_landing`，:458-465）：

```diff
     creance_gate::gate::landing_script(
         "",
         "$HOME/.creance-gate",
         &creance_gate::gate::control_material(tcp_port, token),
-        ":",
+        "touch \"$HOME/.creance-vsock\"; systemctl --user restart creance-gatewire 2>/dev/null || true",
     )
```

即：给 `up` 的第一次材料落盘装上看门狗在 vsock 形态才带的 forwarder 重启步。
注释（cmds/vm.rs:455-457）说 `up` 用的是「看门狗推的那段，去掉 forwarder 重启」；
core.rs:352-368 说得很清楚：ssh -R fallback 下客体端口属于隧道，**一个竞争的
socat 绑定会和它打架（F-A1 的形态）**。

- **期望**: 某个测试红（注释承诺的形状应被钉住）。
- **实际**: **全绿**。目标测试绿（证据 `r25-m2.out`），且整个库套件绿：
  `cargo test -p creance-gate --lib` 66 passed、`cargo test -p creance --lib`
  103 passed（2026-12-15 实测）。行为测试
  `the_gate_material_lands_private_or_the_script_does_not_end_well`
  也拦不住它——注入步带 `|| true`，脚本照样良好收场。

对照：看守门狗侧的形状被钉死了（`material_lands_private_and_only_its_own_write_decides`
钉 `landing_script` 的原文、`the_marker_follows_a_push_the_guest_really_took`
钉 marker 语义），唯独 `up` 的 after 参数只有注释。

## 根因猜测

`cmds/vm.rs` 的钉测试（`guest_calls_name_a_budget_when_the_default_does_not_fit`，
:830-851）钉了 `until_taken`/窗口/预算，没有钉 `gate_material_landing` 的
第四个实参；`landing_script("", …, ":")` 里的 `":"` 是裸字面量。回归路径：
有人为了「up 之后 wire 立即起来」给 `up` 的落盘加 forwarder 重启——在
vsock 形态正确、在 ssh -R fallback（macOS 全部实例）引发 F-A1 端口打架，
套件不红。

## 未验证想法

- F-A1 打架的实际后果（隧道 vs socat 谁赢、wire 会不会间歇可用）沿 r6
  的记录，本轮无实机。
- 「up 落盘后 500ms 内看门狗首 tick 会带 restart 重推（marker 未写）」
  这条收敛路径（core.rs:254 `gate_sync_ticks = 19` 起，首 tick 即 20）目前
  是分叉的实际兜底——它本身也没有测试钉。

## 建议修复方向（供第二天的人参考，非结论）

- 把 `up` 的 landing 形状钉进 `guest_calls_name_a_budget_when_the_default_does_not_fit`
  （或新钉）：断言 `gate_material_landing` 产出的脚本含 `umask 077` 且
  **不含** `systemctl`/`.creance-vsock`。
- 顺手钉收敛路径：看门狗首 tick（gate_sync_ticks 起于 19）必须有推——
  防止有人把节流起点改回 0 之后「up 落盘失败要等 10s」悄悄回来。
