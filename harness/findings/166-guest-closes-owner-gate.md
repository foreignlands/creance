# FINDING-166: 客体会话用户有了确定性的、无特权的「收掉业主闸门」通道——材料删四次或停住自己的核心，都把业主的授权关掉（方向 fail-closed，定级与接受与否留给业主）

- **编号**: 166
- **严重度**: S4（授权生命周期 DoS；无安全语义破坏——闸收了没有新暴露面，方向是 fail-closed）
- **攻击面**: C3（gate 看门狗/探针，F-159 修复面）
- **发现时间**: 2026-12-15（夜审 r9，probe 级确定性复现 + 主会话实机日志）
- **发现者会话**: r9 夜审（任务书 A.1 末问与 A.2「闸被客体的回答收掉」的合并回答）
- **状态**: 待修复（或业主明示接受并写进承诺文档）

## 复现（必须）

f402a68 之后，看门狗会按客体的回答收闸（`WIRE_GIVE_UP`，core.rs:565-570）。
两条由客体会话用户单方触发的确定性路径：

(a) **删自己的 `~/.creance-wire` 四次**。NoMaterial 判定一次就重推
（`fault_of`：`NoMaterial => Some((Fault::Material, false))`，probe.rs:233），
而每次重推消耗的是路由/隧道/材料三类修复**共用**的一份预算
（`max_heals = 3`，probe.rs:208；`may_heal/healed` 不分修法，probe.rs:293-319）。
确定性复现（probe 级状态机，无睡眠、无环境）：

```sh
sh harness/tools/r26-delta-0750c79/extra-nomaterial-giveup.sh
# ok. 1 passed — a_guest_who_keeps_losing_its_material_spends_the_shared_budget
```

三次删除各烧一次预算（每次重推后文件回到位，用户再删），第四次
NoMaterial 判定落在耗尽的预算上 → `tick.give_up` → 看门狗收闸。整个
循环约 40-60 秒（探针节拍 15s、heal 间距 20s）。watchdog 收闸腿由
`repairs_spent_and_the_guest_still_broken_the_gate_closes_itself`
（gate/tests.rs:3063-3110）钉住。

(b) **SIGSTOP 自己的出口核心**。`kill -STOP $(pgrep -x creance-egress)`
→ noroute ×2 → `RESTART_SCRIPT`（SIGTERM）打在 STOPPED 进程上无效（见
167）→ 三次修复用完 → give_up 收闸。主会话实机已演示整条链：
`wire-break-n9b.log` freezecore 段，+56s
`gate=closed ... reason=客体的网络通路不通，自动修复没有成功…`。

- **期望**: 收闸是业主（或业主明确授权的流程）的动作；被 confined 的一方
  不应有一个确定性的、每分钟可重复的「让业主的授权作废」杠杆；若这是
  有意的取舍，应如实声明。
- **实际**: 闸被收掉时 reason 如实（「客体的网络通路不通，自动修复没有
  成功」），方向是 fail-closed，没有越权暴露；但业主每次都要重新走完整
  的 gate-open 流程，失控或恶意的 agent 可以 open → 删四次 → closed 循环，
  把业主绑在闸门管理上；它同时构成一条 1-bit 的客体→宿主状态信号通道。

## 根因猜测

probe.rs:228-236 的 `fault_of` 给了 NoMaterial「一次即修」的豁免，
probe.rs:352-365 的预算却不分修法——「便宜且确定的修复」与「昂贵且
可能无效的修复」共用同一份每授权预算，于是「可以无限制造的最便宜故障」
就能烧穿预算并触发为 F-159 设计的收闸。

## 判断（回答任务书「请判断可不可以 / 这算什么」）

- 方向正确：收闸比开着闸挂 30 分钟好（fail-closed），reason 文本如实。
- 但预算应按修法分账（或材料类豁免共享预算）——否则这一通道的「确定性」
  完全来自设计而非环境故障。是否接受「客体可收业主的闸」是产品取舍，
  业主拍板；对「外部 agent」档位这是要写进条件的。

## 未验证想法

- 实机完整四删循环未跑（无订阅开不了闸）；probe 级为状态机全路径，
  watchdog 腿有既有钉，拼起来是完整的。
- 删 `~/.creance-gate`（控制材料）不触发 give_up：control 推送的
  marker 机制不走探针，未列入——未逐一验证其它「客体可制造的
  NoMaterial 变体」（如把文件改成非法格式，probe 脚本同样答 nomaterial，
  probe.rs:135-136——同一条路径）。

## 建议修复方向（供第二天的人参考，非结论）

- 预算分账：`max_heals` 按修法各一份（Route/Path 各 3、Material 独立或
  不计入）；或 NoMaterial 重推不计 `healed`。
- 若接受现状：在 README/QUICKSTART 的「会话用户须知」里写明「删
  `~/.creance-wire`/停核心会把闸收掉、要业主重开」，让承诺与行为一致。
