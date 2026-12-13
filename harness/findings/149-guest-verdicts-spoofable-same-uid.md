# FINDING-149: 客体同 uid 进程可用 PATH 替身伪造 wire=ready 与「工具链完整」——客体侧证据的信任边界在呈现层被放大

- **编号**: 149
- **严重度**: S4（呈现/证据失真；不触碰授权；信任模型固有的已知家族，但修复后的
  「ready」一词的可信度被高估的风险是新的）
- **攻击面**: C3/F-144 修复面（wire 健康判定）/ B1（S1 audit）
- **发现时间**: 2026-12-13T17:10Z
- **发现者会话**: r5-night（audit/2026-12-13-r5 @ `2f0da71`）
- **状态**: 新立案（对任务书 A2-1 / B1-2 两问的正面回答；与 F-062「客体可单方面致盲证据通道」同族）

## 复现（机制级；本晚无 VM，未实机构造）

两类探测都在客体会话用户身份下跑（`SessionGuest::probe` → `guest_script_within` →
`limactl shell <instance> sh -s`，会话用户）：

1. **wire 探测**（`crates/creance-gate/src/gate/probe.rs:81-96` 的 `PROBE_SCRIPT`）：
   依赖 `ip` 与 `curl` 两个 PATH 查找。同 uid 的客体进程只要把一个假 `curl` 放进
   会话用户的 PATH 前序目录（`~/.local/bin` 等，登录 shell 默认携带）：
   - 假 `curl -s -m 5 -o /dev/null -w '%{http_code}' https://1.1.1.1/cdn-cgi/trace`
     打印 `200` → 脚本 `say route` → 宿主 `wire.state=Ready`
     （「客体已确认请求经托管核心出网」）——**哪怕客体根本没有出口**；
   - 或者假 `curl --config /dev/fd/3 …` 以 exit 1 退出 → `say noroute` → 触发自愈预算
     （3 次/授权的 `pkill -x -u $(id -u) creance-egress`）——客体本就能自己 kill 同 uid
     的核心，无新能力，但可以把宿主侧修复预算与 wire=Degraded 呈现当玩具拨弄。
2. **工具链 audit**（`crates/creance-vm/src/toolchain.rs:15` 的 `AUDIT`）：`type "$tool"`
   是 PATH 查找；同 uid 假 `node`/`claude`/`Xvnc` 让宿主侧 `toolchain::audit` 答「完整」
   （`[ -x /usr/local/bin/$tool ]` 的第二查找挡不住 PATH 里的假货——假货在 PATH 里
   `type` 就命中）。

- **期望**: 「Ready」与「工具链完整」作为呈现给用户的健康断言，不应能被客体单方面伪造。
- **实际**: 都能。第一次授权的探针每 15s 一次（`ProbePolicy::every=30` tick），伪造持续成立；
  关闸再开清确认（`confirmed_epoch`），但下一次探针同样可被伪造。

## 谁被误导（任务书原问）

- **被误导的是业主/用户**：UI 与 gate-open 输出把 `Ready`/「完整」当作环境可用的证据；
  客体里的恶意或被攻破进程可以反过来利用它隐藏破坏（把「我弄坏了出口」伪装成「就绪」，
  或反过来用假 noroute 让业主以为环境坏了）。gate 的**授权状态机不受影响**
  （probe.rs:10 注释的边界真实存在：wire 从不参与授权；evidence 采样走宿主侧独立通道）；
  escape-test 的不漏判定也不读这些 verdict。所以降为 S4 而非 S2。
- **不误导自动化判决**：检查流（serve.rs:1245-1262 的 guest-route 阶段）失败方向是
  fail-closed——伪造只能把坏说成好，不能把好说成坏（假 `route` 报文需要假 curl 编排，
  而真出口坏着时 `Route` verdict 之外的事实面——宿主三件套——本就为真）。

## 根因猜测

F-144 的修复把「就绪」的定义换成了「客体自己说」，但客体的嘴还是客体自己的——这与
F-062（escape/守门证据可被客体致盲）同一条信任边界。修复改善的是**意外失真**
（重启后规则丢失时宿主不再误报），对**故意伪造**无防御，也没有在 UI 文案上标注
「此确认出自客体」。

## 未验证想法

- 假 curl 是否真的会被登录 shell 的默认 PATH 命中（Ubuntu 24.04 `~/.local/bin` 在
  `~/.profile` 的默认 PATH 里；`limactl shell` 走登录 shell——未实机核对）。
- `sh -s` 非交互 shell 是否继承 `~/.profile`（bash/sh 非交互不读 .profile；若
  lima 传入的 PATH 不含用户目录则此向量不成立——**这是本条成立与否的关键，未验证**）。
  若不成立，客体仍可用更重的手段（`/usr/local/bin` 不可写、`/usr/bin` 同理——则 PATH
  伪造不成立，本条降级为「未验证想法」档）。注意 `ip`/`curl` 若走绝对路径即可封死此面。
- 用 LIMA 环境变量注入（lima.yaml 的 env）作为替代伪造通道——未验证。

## 建议修复方向（供第二天的人参考，非结论）

- 探针/audit 脚本内用绝对路径（`/usr/bin/curl`、`/usr/bin/ip`、`PATH=/usr/bin:/bin` 前缀）
  ——成本一行，封掉最便宜的同 uid 伪造；
- 或呈现文案标注证据来源（「客体确认」→「客体报告（可被客体伪造）」）；
- 结构性：ready 需要宿主侧旁证交叉（如经隧道向核心回环打一次真实请求的观测），但这与
  「客体自己确认」的设计初衷冲突，先做前两条。

## 证据

- `crates/creance-gate/src/gate/probe.rs:81-96`（PROBE_SCRIPT 依赖 PATH 里的 ip/curl）、
  `crates/creance-vm/src/toolchain.rs:15`（AUDIT 依赖 `type`）、
  `crates/creance-gate/src/gate/core.rs:63-85`（attach_wire 把 verdict 呈现为 Ready）。
- 对照测试（伪造面无人盯）：`probe.rs` 自带测试全部用受控 verdict 注入
  （`Observed{epoch, verdict}`），没有「stdout 来自不可信 PATH 环境」的形态。
