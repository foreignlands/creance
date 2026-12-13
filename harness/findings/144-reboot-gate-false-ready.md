# FINDING-144: 环境重启后闸门「假就绪」——宿主报 gate=open/wire=ready，客体出口全灭（ip rule 被供给重放清空且永不自愈）

- **编号**: 144
- **严重度**: S4
- **攻击面**: C3/G3（wire 健康判定的语义）/ H1 邻接（产品契约句）
- **发现时间**: 2026-12-13T10:10Z（主会话首启走查实测；r4-night 复核立案 + 机制链独立判定）
- **发现者会话**: j1 首启验证（实机）+ r4-night（立案）
- **状态**: 新发现（产品路径复现，非注入）

## 复现（必须）

产品自己的路径，全部 rc=0（隔离 profile `/tmp/creance-j1-1213`，证据
`/tmp/creance-j1-1213/evidence/guest-restart-product-path.txt`，limactl 路径对照
`guest-reboot-no-network.txt`）：

```sh
CREANCE_CONFIG=<profile>/config.json creance stop
CREANCE_CONFIG=<profile>/config.json creance up          # rc=0
CREANCE_CONFIG=<profile>/config.json creance proxy-start # rc=0
CREANCE_CONFIG=<profile>/config.json creance gate-open   # 输出 gate: open
```

- **期望**: `wire.state=ready` 时客体流量确实经托管核心出网；`creance up` 的声明
  "The guest's only route out is the managed core" 成立。
- **实际**（逐字摘录，2026-12-13T10:05:12Z）：
  - 宿主 `/api/status.gate`：`{"gate_state":"open","wire":{"state":"ready",
    "detail":"ssh reverse tunnel is owned and alive"},"environment_ready":true}`；
  - 客体：按域名 `curl 000 15.0s`、按 IP（`--resolve` 绕 DNS）`curl 000 10.0s` 全超时；
  - 客体 `ip rule` 只剩 `9001: from all iif creance0 goto 9010 [unresolved]`——
    `[unresolved]` 即 iif 设备**不存在**；table 2022 的 37 条路由仍在但零规则引用，
    流量回落 main 表 → 被锁定的物理网卡丢弃；
  - 反向隧道本身是活的（对转发口发 SOCKS5 问候得 `05 02`）——宿主侧三件证据
    （材料标记/隧道 pidfile/核心监听）全部为真，所以宿主报 ready。
  - `creance escape-test` 仍报 `contained`（`escape-test.txt`）：它只测「不漏」，
    不测「能用」——验收监控对这种「可用性死亡」全盲。

## 根因（机制链；①③与开机日志直接吻合，②的精确内核行为未变异验证）

开机时序（`guest-restart-product-path.txt` 节选）：
`10:04:27.05 egress-lock Finished → 10:04:29.54 creance-egress Started →
10:04:29.85 cloud-final Starting（= Lima 供给重放）→ 10:04:31.82 egress-lock Finished`。

1. **客体核心在重放之前自启**：`creance-egress.path`（`PathExists=~/.creance-wire`，
   provision.rs:564-565）被 `enable --now`（:583），systemd 的 PathExists 语义是
   **激活时文件已存在即触发**——上一会话遗留的 `~/.creance-wire` 使
   `creance-egress.service`（Restart=always）在 cloud-final 之前起来，TUN 装好 ip rule、
   建好 creance0。
2. **供给重放把规则清掉且无人补**：重放脚本 `systemctl restart systemd-networkd`
   （provision.rs:471）作用于已运行的 TUN 之上——ip rule 消失、creance0 变
   `[unresolved]`。重放里的 `systemctl restart egress-lock.service`（:586）只管
   iptables；按 M-094 设计（:559-561 注释）重放**不会**重启 creance-egress——只有
   daemon 重写 `~/.creance-wire` 才触发。开闸后端口未变 → `.wire-synced` 标记匹配 →
   daemon 不推材料 → 核心永不重启 → **永不自愈**（宿主重开闸/再 up 均无效）。
3. **健康判定只看宿主侧三件**：`compute_wire_health`（crates/creance-gate/src/gate/core.rs:32-78）
   = `.wire-synced` 标记 + 隧道 pidfile 活性 + 核心监听可达——全是宿主事实，客体路由面
   零证据。mod.rs:139-143 的注释自己说 wire 是 "Display/evidence only; never
   authorization"——但它被 UI/status 呈现为就绪，这就是谎报面。
4. **首启免疫**（走查与该链自洽）：首启开机时无 `~/.creance-wire` →
   `creance-egress-run` 直接 exit 1（provision.rs:526）→ 无 TUN 可清；核心首次启动发生在
   第一次开闸之后（重放早已结束）。

未验证部分：哪些规则被 networkd restart 精确清掉、creance0 是被 networkd 拆掉还是核心
自拆（[unresolved] 只证明此刻设备不在），未做变异/分层观测。客体 `systemctl restart
creance-egress`（或改选节点触发材料重写）应能自愈——未实测。

## 含义与边界

- containment **未破**：客体流量被 egress-lock 丢弃，fail-closed 方向。所以不升 S2。
- 被击穿的是**产品核心可用性契约 + 状态真实性**：up 的承诺句、wire=ready 的 UI 呈现、
  escape-test 的 contained，三者在这个状态下同时失真，且用户没有任何可行动信号。
- 同场实测的相关注记（不入立号）：30 分钟硬上限到期自动关闸后 `environment_ready`
  仍 true、`exit` 证据时间不更新——状态面同族问题（gate.state 本身是诚实的 closed）。

## 未验证想法

- QEMU/no-NIC 后端是否同病（供给重放 + vsock 数据面）——未验证。
- `PathChanged`（:565）在重放中途若有材料写入是否会部分自愈——未构造。
- 把 networkd restart 换成 `networkctl reload` 或把 egress 核心启动移到重放之后
  （After=cloud-final / 条件化 PathExists）的修复效果——未验证。

## 建议修复方向（供第二天的人参考，非结论）

- 快修：重放末尾（锁定段之后）`systemctl try-restart creance-egress.service` 一行，
  或 egress.path 改为 `PathExists` 之外加开机后一次性核对（如 path unit 加
  `ConditionPathExists` 翻转）。
- 根修：wire 健康判定加一条**客体侧**证据（如核心启动后向隧道写一枚回显探针、或
  ip rule 计数经 guest_script 回读），ready 必须含「规则在场」；否则报 Degraded + 明示
  「客体路由缺失」。
- 顺带：up/gate-open 的输出在 wire=Degraded 时不应静默 rc=0。

## 证据

- `/tmp/creance-j1-1213/evidence/guest-restart-product-path.txt`（产品路径复现，全文引于上）
- `/tmp/creance-j1-1213/evidence/guest-reboot-no-network.txt`（limactl 路径 + sshwire 注记）
- `/tmp/creance-j1-1213/evidence/escape-test.txt`（无网仍 contained）
- `/tmp/creance-j1-1213/evidence/j1-tauri-window-after-restart-gate-open.png`（UI 呈现就绪）
- `/tmp/creance-j1-1213/evidence/product-stop-up.log`
