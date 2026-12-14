# FINDING-160: noroute 修复由单次探针触发——下载挤超时的健康核心会被误杀，下载与连接一起被 RestartSec=5 打断

- **编号**: 160
- **严重度**: S4（可用性；修复动作本身权限受控，无安全语义问题，定级待业主复核）
- **攻击面**: C3（gate 看门狗/探针）
- **发现时间**: 2026-12-15（夜审 r8，静态）
- **发现者会话**: r8 夜审（范围 C；任务书点名的疑问）
- **状态**: 待修复

## 复现（必须）

静态链（行号按 0750c79）：

1. `crates/creance-gate/src/gate/probe.rs:94-117`（PROBE_SCRIPT）：两步 curl
   各 `-m 5`（数据面直连 1.1.1.1/trace、经隧道 socks5h 探核心），预算合计
   10s（PROBE_BUDGET 20s 是含传输的）。
2. `probe.rs:265-281`（tick 判定）：`NoRoute` → `tick.restart = true`——
   **单次 verdict 直接触发修复，没有任何连续失败佐证**（对照：租期续约要
   连续两个通过样本）。
3. `core.rs:557-568`：repair 在自己的线程上执行 `RESTART_SCRIPT`
   （probe.rs:125-128：`pkill -x -u "$(id -u)" creance-egress`），systemd
   `Restart=always` + `RestartSec=5` 把核心重新拉起——**核心死掉期间所有经
   TUN/隧道的客体连接一起断 5 秒以上**。
4. 探针节奏 every=30 ticks（15s），max_heals=3/每授权、heal_spacing 20s——
   一次授权里最多误杀 3 次。

触发场景：闸开着、客体在跑多流下载（Agent 安装器/大文件），某一次探针的
数据面 curl 5s 超时、经隧道的 curl 5s 内通过 → verdict=NoRoute → 核心
被杀。而实际状况只是「挤」，不是「坏」——bulk-timeline-ovh100.log（100 MB
单流）没触发，但四安装器并发的挤压程度（after-install-kiro-opencode-goose.log
第一次）已经让探针自身超时（报了 coredown，侥幸没有触发 noroute 修复）。

- **期望**: 修复动作前有佐证（连续两次 NoRoute，或数据面失败同时经隧道
  的延迟显著上升），且修复窗口尽量避开在途传输。
- **实际**: 一次 NoRoute 即杀核心；在途下载被 RestartSec=5 硬断。

## 根因猜测

`probe.rs:270-281` 的修复决策把「单次 5s 超时」当成「路由缺失」的充分证据。
两个预算值加剧它：数据面 curl `-m 5`（probe.rs:110）在 5.6 MB/s 的客体
吞吐下是紧的；probe every=15s 意味着挤压期的 30 次探针里有多次撞上峰值。
主会话日志给的上界：单流 100 MB（5.6 MB/s）全程 wire=ready 没触发——说明
误杀需要更高的挤压度，四安装器并发正是这个量级。

## 未验证想法

- 没有实机量化「下载挤压到探针超时需要多少并发」（无订阅开闸受限）；
  主会话的四安装器两次运行一次 coredown 一次全绿，样本量 2。
- 杀核心是否真能治好 noroute（boot replay 清掉的 ip rule 由核心重起重建，
  r7 机制推演成立）——未在挤压场景下验证。

## 建议修复方向（供第二天的人参考，非结论）

- NoRoute 修复加佐证：连续两个 NoRoute（streak 形状，与续约一致），
  或数据面失败+隧道探测延迟>阈值才触发。
- 修复动作从 `pkill` 换成 `systemctl --user restart`（干净终止，给核心
  一点 flush 时间），或 pkill 前 `pkill -TERM` 且等连接排空。
- 数据面 curl 的 `-m 5` 至少提到与挤压场景匹配的值（如 10s），或在
  高负载（宿主侧可见的核心连接数）时跳过该轮探针。
