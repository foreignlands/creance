# FINDING-171: vsock 形态下 retunnel 修复是空转——tunnel.pid 不存在、vbridge 不重建，Linux vsock 路径的「自愈」只剩 fail-closed（未实机，静态）

- **编号**: 171
- **严重度**: S5（形态未上线：macOS 全走 ssh -R 不受影响；Linux vsock 尚无实机）
- **攻击面**: C3（gate 看门狗/F-159 修复面）
- **发现时间**: 2026-12-15（夜审 r9，静态）
- **发现者会话**: r9 夜审
- **状态**: 待修复（vsock 上线前）

## 复现（必须）

静态链（f1da8a1）：

1. vsock 形态（hw_cid > 0）且桥活着时，ssh -R fallback 已被退役：
   `VsockBridge::start` 成功后 `tunnel::stop(&profile_dir)`（core.rs:407-417）
   —— tunnel.pid 不存在；
2. 探针报 CoreDown/NoTunnel → `Fault::Path` → `tick.retunnel` →
   `tunnel::stop_now(&profile_dir)`（core.rs:590）：`load` 无文件 →
   `None` → 什么都不杀，只 `remove_file` 一个不存在的路径——**空转**；
3. 下一 tick 的 `ensure` 不在 vsock 分支里跑（vsock 活着时既不
   `ensure` 也不重建桥——`vb.is_some()` 短路，core.rs:404-429）；
4. 三次空转烧完预算 → give_up 收闸。vsock 路径上真正可能治病的动作
   （重推 wire 材料 → `systemctl --user restart creance-wire` 重建客体
   转发器；或重建 VsockBridge）都不在 `Fault::Path` 的动作集里——
   材料重推只挂在 `Fault::Material` 上（core.rs:575-585）。

- **期望**: 「重新拉起通路」的修复在 vsock 形态对应到该形态的通路构件
  （桥/客体转发器），或至少如实呈现「该形态无修复动作」。
- **实际**: 修复计数照加（wire_heal_retunnel ×3）、闸照收；看门狗做了
  三次什么都不做的工作，然后宣布「自动修复没有成功」。

## 根因猜测

F-159 的修法以 macOS（ssh -R）为唯一实机参考，`stop_now` 直接挂在
`Fault::Path` 上；vsock 分支的 wire 语义（桥、creance-wire 单元）没有
对应的修复臂。

## 未验证想法

- 无 vhost-vsock 实机，整条链是读码推演（任务书允许：Linux 运行时只
  静态审查并标注）；vsock 形态 CoreDown 的真实成因分布（桥 wedge vs
  客体转发器死 vs 核心/出口）未知。
- `wire_health` 的 transport 文案在 vsock 下写「vsock 通路由 gate 守护
  进程持有」（probe.rs:464-468），与「正在重新拉起反向隧道」的 repair
  文案并存时自相矛盾——呈现层未核对（同样未实机）。

## 建议修复方向（供第二天的人参考，非结论）

- `Fault::Path` 的动作按形态分派：vsock 活着 → 重推 wire 材料（复用
  repush 臂的 marker 撤销 + `systemctl --user restart creance-wire`）；
  ssh -R → `stop_now`。
- 或 vsock 形态下 `repair_for` 直接报 Exhausted/无修复，别让计数谎报
  「修了三次」。
