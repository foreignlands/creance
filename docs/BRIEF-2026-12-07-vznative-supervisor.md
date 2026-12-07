# 任务书：vz-native supervisor 生产化（macOS）

2026-12-07。输入：vz-native spike（本地 spike 分支 `a904534`）、`VMRUNTIME-DESIGN-2026-12-07.md`、`R4-NETSTACK-PRODUCTION-2026-12-07.md`、Linux QEMU N2 全生命周期实证。

本文只定义生产化路线和低风险预备，不授权把 spike 代码直接并入主线，不改变 Lima 默认 backend。

## 1. 目标与判词

目标：在 macOS Apple Silicon 上形成 creance 自己持有的 Virtualization.framework runtime，最终替换 Lima vz 成为默认 backend。

生产化判词不是“能启动 VM”，而是同时满足：

1. provision boot 可临时有 NAT，runtime boot 无上游 NIC；
2. 控制面不依赖 guest IP/宿主 hostfwd；
3. wire 不依赖 guest 自觉防火墙；
4. workspace 共享、serial/evidence、machine identity、stop/cleanup 全部可审计；
5. supervisor 死亡、重启、pid 复用、并发调用时不会误判 VM 所有权；
6. 默认行为切换前，Linux QEMU 已验证的 no-NIC 语义在 macOS 重验一遍。

Linux QEMU N2 已验证该架构方向成立：runtime 无 NIC 时仍可通过 ssh-over-vsock 控制面与骑其上的 ssh -R wire 完成 fake-ip DNS、托管核心正路径和 fail-closed。它不证明 Apple VZ 的实现细节，只证明拓扑和产品语义可行。

## 2. 明确不做

- 不把透明 TCP/UDP netstack 作为第一主线；它只保留给未来 raw IP/ICMP/复杂 UDP 需求。
- 不做多机管理、云服务或控制面 SaaS。
- 不在本轮解决签名/公证分发；但 helper/entitlement 边界必须为一 future signature 做准备。
- 不让 vz-native 在验收矩阵通过前成为默认 backend。
- 不把 `unsafe`/objc2 生命周期扩散到 `creance` CLI、serve 或 UI 层。

## 3. 已核实的平台事实

- `VZVirtioSocketDevice`（macOS 11+）支持两类方向：host 用 `setSocketListener` 监听 guest 连接，也可用 `connectToPort` 主动连接 guest 监听端口。也就是说 ssh-over-vsock 控制面在 VZ 上不是理论假设。
- `VZVirtioFileSystemDeviceConfiguration`（macOS 12+）可用 tag 暴露单个或多个 host directory；这对应 workspace 共享，但必须独立验证权限/uid 语义。
- macOS Sonoma/14 的 save/restore 流程要求先 pause，再保存 machine state；disk/auxiliary storage 需要单独 clone，恢复前 configuration 必须匹配。Apple WWDC23 明确该模型。
- spike 实测：framework start 约 110–121ms；初始化磁盘到 shell 约 10s；release binary 约 2.4MiB；host-held endpoint、guest→host vsock echo、持久 machine identifier 均可行。DMI 仍暴露 Apple Virtualization Generic Platform，反指纹不因绕开 Lima 消失。

来源：Apple `VZVirtioSocketDevice`、`VZVirtioFileSystemDeviceConfiguration`、WWDC23 “Create seamless experiences with Virtualization”、spike 分支报告。

## 4. 为什么需要 supervisor

VZ VM、vsock listener/connecting object、serial pipe、网络 attachment、save/restore 状态都受进程生命周期约束。CLI 一次命令退出后不能可靠持有这些对象。生产形态因此必须是每个 environment 一个 long-running supervisor：

```text
creance CLI/serve/Tauri
        │ versioned local control protocol
        ▼
creance-vzsupervisor (one process per environment)
        │ owns VZVirtualMachine + serial + vsock + network attachments
        ▼
Ubuntu guest
```

supervisor 不是云控制面，不多机管理；它只是本地 runtime process owner。

## 5. Supervisor 职责边界

必须有：

- start/stop/delete/state；
- VM configuration 构造和 validation；
- serial log/evidence capture；
- vsock device ownership；
- runtime network mode 执行（provision NAT / runtime no-NIC）；
- workspace virtiofs device 配置；
- machine identifier / auxiliary storage 持久化；
- pid/start-token ownership 与 orphan cleanup；
- backpressure/cancellation/deadline；
- crash 后明确状态：VM 已死、仍可恢复、或状态未知，绝不猜。

不得有：

- gate 开关决策、节点选择、订阅处理；
- UI 状态机；
- provision 脚本业务逻辑；
- 透明 netstack（除非未来单独立项）。

## 6. 本地控制协议

采用 Unix domain socket，路径在 instance state dir 内；0700 目录是主要边界，socket mode 只作 best-effort 第二道防线。协议必须 versioned。建议首版分两层：

1. control plane：newline-delimited JSON，小消息、易审计；
2. data plane：明确 length-prefixed binary frame，仅供 vsock/serial/stream 转发，不把二进制塞进 JSON。

首批命令：

```text
hello(protocol_version, supervisor_build, instance_id)
start(mode=provision-nat|runtime-none)
stop(mode=graceful|force)
state()
serial_tail(bytes)
vsock_connect(port) -> data stream upgrade
wire_status()
shutdown_supervisor()
```

安全纪律：

- 只监听 Unix socket，不开 TCP；
- peer 至少依赖 0700 目录文件系统边界；若 macOS 提供稳定 peer credential API，后续补 uid 校验；
- pid file 必须带 start token，禁止按裸 pid kill；
- supervisor 不接受任意 host path；workspace path 只能来自 profile 创建时的 instance spec；
- control socket 不执行 shell；所有 exec 仍走 guest ssh/vsock 证据链。

## 7. 网络路线（与 R4/N2 对齐）

### P0：provision NAT boot

- 首张 boot 可配置 `VZNATNetworkDeviceAttachment` 或等价 NAT attachment；
- guest 内 provision 安装/硬化 egress-lock、TUN core、`creance-sshwire`；
- provision 完成前不得标记可用于 runtime no-NIC。

### P1：runtime no-NIC boot

- runtime boot 不配置任何 network device；
- 保留 virtio-vsock device；
- host ssh 通过 `connectToPort` 到 guest `creance-sshwire` 暴露的 sshd；
- 初期 wire 直接复用 ssh -R over ssh-over-vsock（Linux N2 已证明产品链可行）；
- 后续优化才评估 supervisor 内 host↔guest vsock wire bridge，删除 ssh -R 加密层。

### P2：默认切换门槛

只有以下证据齐全才允许 vz-native runtime no-NIC 成为 macOS 默认：

- guest `ip link` 无上游 NIC；
- guest 清空 iptables 后 direct IP/DNS 仍失败；
- managed core positive path 成功；
- gate-close 后 curl/DNS fail-closed；
- ssh-over-vsock 控制面在重启后稳定；
- workspace mount、桌面通道、escape-test 全部回归。

## 8. 镜像、磁盘、seed、身份

生产化不能把 spike 的临时转换脚本照搬。需要正式组件：

- Ubuntu arm64 cloud image 下载、SHA256 校验、版本 pin；
- qcow2→raw 转换必须由可审计实现承担；若继续自研转换器，需要 fuzz/corpus、错误输入拒绝、sparse/空间策略和单元测试；
- disk clone/reset 语义与 persona/identity-reset 对齐；
- NoCloud seed 与现有 provision 生成逻辑共享，不复制安全逻辑；
- `VZGenericMachineIdentifier` 持久化到 instance state，identity-reset 时轮换；
- MAC 是否固定、如何从 persona 派生，必须与反指纹文档一致。

## 9. workspace 共享与桌面证据

virtiofs 是 vz-native 的主要未知之一。验收必须覆盖：

- guest 内 mount 标签、uid/gid 映射、写权限、符号链接行为；
- host 侧只共享 environment workspace，不出现 `$HOME` 或凭据目录；
- mount 失效时 `up` 不得假成功；
- Xvnc/noVNC/desktop bridge 在 no-NIC runtime 下仍能经控制面工作。

## 10. unsafe 与 crate 边界

建议新增 macOS-only crate/backend：

```text
crates/creance-vz/        # 唯一允许 objc2/VZ unsafe 的 runtime crate
crates/creance-vm/src/vznative/ # 薄 adapter：实例记录、状态、与现有 facade 对齐
```

原则：

- `creance-vz` 可以 `unsafe`，但每个 unsafe 块必须有 invariant 注释和审计计数；
- `creance-vm` adapter 不直接写 objc2；
- CLI/serve 只看到 `VmRuntime` facade；
- spike 的 serial automation、netstack、qcow 代码只能作为参考，逐段重写。

## 11. 验收矩阵

| Gate | 验收 | 通过标准 |
|---|---|---|
| G0 | 编译/CI | macOS+Linux CI 绿；Linux 默认 QEMU 行为不变 |
| G1 | supervisor lifecycle | start/stop/state/delete；pid 复用不误杀；socket 权限正确 |
| G2 | provision NAT | Ubuntu cloud-init 完成；toolchain/egress-lock/provision-gen 与 QEMU 同语义 |
| G3 | runtime no-NIC | 无 network device；guest 无 `enp*`；`systemd` 不 degraded 阻塞 |
| G4 | control | ssh-over-vsock exec/gate/wire 推送稳定；host key pinning 不弱化 |
| G5 | wire | managed core positive path 200；fake-ip DNS；gate-close fail-closed |
| G6 | topology proof | guest 清 iptables 后 direct IP/DNS 仍失败 |
| G7 | workspace/desktop | virtiofs mount 正确；Xvnc/noVNC/desktop 通道回归 |
| G8 | identity | machine identifier/MAC 按 persona 稳定，identity-reset 可轮换 |
| G9 | crash ownership | supervisor SIGKILL/crash 后状态诚实，cleanup 不抢别人进程 |
| G10 | save/restore（后续） | pause/save/restore 与 disk clone、gate lease、wire reconnect 语义一致 |

## 12. 分期

### S0：预备（云端可完成）

- 本任务书；
- `VmRuntime` 能力词汇保持诚实：静态 capability 不得把未生产化的 vz-native 写成可用；
- Linux QEMU N2 证据作为架构 baseline。

### S1：macOS skeleton（需 Mac）

- `creance-vz` crate、entitlement、最小 supervisor；
- raw image/seed/serial/start/stop/state；
- unix socket protocol v1。

### S2：provision/runtime 双阶段（需 Mac）

- provision NAT boot；
- runtime no-NIC boot；
- ssh-over-vsock control；
- wire positive/fail-closed；
- topology proof。

### S3：产品融合（需 Mac + Linux 回归）

- workspace virtiofs；
- desktop bridge；
- escape-test 集成；
- Lima fallback 显式保留。

### S4：性能（后续）

- golden image；
- pause/save/restore；
- snapshot/clone；
- 冷启动/内存/二进制体积 bench。

## 13. 最大未知

1. VZ host `connectToPort` 在长期运行、并发、backpressure 下的稳定性；
2. virtiofs uid/gid 与 writable workspace 语义；
3. raw disk 转换/扩容/sparse 的供应链与性能；
4. save/restore 与运行中 wire/ssh 连接的恢复语义；
5. entitlement 在 CLI、Tauri、supervisor helper 三种分发形态中的签名边界。

这些未知不允许靠推断写“可行”；必须按验收矩阵在 Mac 实测。
