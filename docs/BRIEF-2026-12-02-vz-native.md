# 任务书：macOS 直接驱动 Virtualization.framework（spike）

2026-12-02。来源：`docs/REVIEW-2026-12-02-architecture.md` §2、§5（P0）。
业主一句话入口：「让 Devin 阅读 docs/BRIEF-2026-12-02-vz-native.md」。

## 目的

用实测回答一个问题：creance 能不能在 macOS 上不经 Lima，直接用 Rust 驱动
Virtualization.framework 起一台 Linux 环境，并且让**宿主 Rust 进程持有网卡**，
把「唯一出口」从 guest iptables 一层升级为拓扑约束。

背景事实：`crates/creance-vm/src/vm.rs:356-377` 写明 Lima 后端「has no
restrict equivalent — a no-op there」；macOS 上只剩 guest 内 egress-lock 一层，
而威胁模型声明 guest root 不是信任边界。

这不是做产品。代码不并入主线。

## 隔离

- 独立 git worktree（例如 `../creance-vz`，分支 `spike/vz-native`），
  代码只放 `spike/vz-native/`，独立 Cargo workspace，不进主 workspace。
- 不改 `crates/`、`app/`、`ui/`、`scripts/`。可以路径依赖 `creance-vm`
  读 profile/身份，不复制任何安全逻辑。
- 环境隔离照 AGENTS.md §1 与 PRODUCT-PROMPT §0.3。spike 不经 Lima，因此
  不会产生 Lima 实例；仍然不得触碰业主已有的 Lima 实例与 `~/.creance`。
- 不推送，不合并。

## 时间盒

墙钟 6 小时或上下文耗尽，先到为准。做不出来本身就是结论。

## 选型（已核实，2026-12-02）

- `objc2-virtualization` 0.3.x（Zlib/Apache-2.0/MIT，madsmtm/objc2 项目）。
- 需要 `com.apple.security.virtualization` entitlement：spike 用 ad-hoc
  签名（`codesign -s - --entitlements …`）即可，记录正式分发的签名要求。
- 主 workspace `unsafe_code = "deny"`；spike 自己的 workspace 可以放开，
  但把所有 `unsafe` 块数量和用途记入结论（正式化时要单独一个 crate 承担）。

## 范围（按序，前一项不通不开始下一项）

**V1 起机。** `VZLinuxBootLoader`（或 `VZEFIBootLoader`）+ Ubuntu cloud image
（arm64，与现有 Lima 用的同一镜像，校验 sha256）+ `VZVirtioBlockDevice` +
串口控制台。能登录到 shell。cloud-init 用 NoCloud seed（只设用户名、
hostname，取自 `creance-vm` 的 persona 派生，不落地任何宿主凭据）。

**V2 宿主持有的网络。** `VZFileHandleNetworkDeviceAttachment`：宿主 Rust
进程拿到一端 socketpair，自己实现最小用户态网络（只需 DHCP/ARP + TCP 到
**一个**目标：宿主上 mihomo 的回环端口）。其余一律丢弃并计数。
必须实测：
- guest 内 `sudo iptables -F`（或 root 下直接清规则）后，`curl https://1.1.1.1`
  仍然失败；只有经 mihomo 的流量能出去。这是本 spike 的**硬指标**。
- DNS 只能经 mihomo；guest 直接 UDP 53 到外网失败。
- 可选：评估复用 gvisor-tap-vsock（Go）对照，记差异，不作为主线。

**V3 vsock 数据面。** `VZVirtioSocketDevice`：宿主监听一个端口，guest 内
`socat` 连上来回显。对照 ROADMAP 0.7 第 9 条（macOS 仍是 `ssh -R`）。

**V4 身份。** `VZGenericMachineIdentifier` 持久化（每 persona 一个），重启后
guest 看到的 machine identity 与 MAC 不变。记录 guest 内 `dmidecode` 可见
面（SMBIOS 仍是 Apple 统一值——预期，记档）。

**V5 测量。** 与现有 Lima 路线并排：冷启动到 shell 的时间、空闲 RSS、
二进制与依赖体积、unsafe 块数、代码行数、AI 摩擦清单。

## 判定（写死）

- **可行**：V1、V2 通过，且 V2 硬指标（清 iptables 后仍无旁路）实测成立。
  给出替换 Lima 的工作量估算与风险（签名、镜像管理、磁盘快照、virtiofs
  挂载项目目录、升级迁移）。
- **不可行**：V1 或 V2 没跑通，写明卡在哪、根因。同时给出 macOS「第二层」
  的替代方案调研结论（例如 usernet 侧过滤、宿主 pf 规则）。
- **有条件可行**：逐条写条件。

## 产出

- `docs/SPIKE-<日期>-vz-native.md`：结论、数据表、V2 硬指标的终端原文与
  退出码、unsafe 清单、工作量估算。
- `spike/vz-native/README.md`：构建、签名、运行。
- 交接按 PRODUCT-PROMPT §8.0 自审 + §8.2 五段。
