# VmRuntime 抽象预备设计（2026-12-07）

依据：vz-native spike 结论、`docs/VIRTUALIZATION-RUNTIME-REVIEW-2026-12-07.md`、现有 `creance-vm` 代码。目标不是立刻重写 runtime，而是把 future backend 的边界先钉死，避免 vz-native 生产化时把 lifecycle/network/provision 再次搅在一起。

## 现状判断

`creance-vm` 已经有一层事实上的后端分流：

- `vm.rs` 管 profile/state/spine、ssh target、平台 dispatch；
- macOS 走 `lima.rs`；
- Linux 走 `qemu/`。

但这是**编译期函数分发**，不是 runtime backend 抽象。它足够支持“一个平台一个 backend”，不足以支持：

- macOS 同时存在 Lima vz（兼容/回退）与 vz-native（目标）；
- 同一平台按能力或实例策略选择 backend；
- 未来 Linux QEMU microvm/cloud-hypervisor 实验；
- 产品层查询能力差异（save/restore、host-held network、vsock、snapshot）。

## 设计原则

1. **不把 spike 直接产品化**：vz-native 的 smoltcp、serial automation、EFI/machine-id 代码需要按生产标准重写。
2. **行为不变优先**：第一阶段只抽象，不改变现有 Lima/QEMU 行为。
3. **能力显式化**：产品层不得假设所有 backend 都有 ssh、vsock、save/restore、host-held endpoint。
4. **网络所有权是一等能力**：网络不是 provision 的副作用，而是 runtime contract 的一部分。
5. **unsafe 囚禁在 backend**：objc2/VZ FFI 不得泄漏到产品层。

## 核心类型（目标形态）

```rust
pub enum BackendKind {
    LimaVz,
    VzNative,
    QemuKvm,
    QemuMicrovm,
    CloudHypervisor,
    Firecracker,
}

pub enum NetworkOwnership {
    /// backend 自己控制 NAT/bridge，例如 Lima/gvproxy；creance 不知道真实帧路径
    BackendManaged,
    /// creance 宿主持有 guest NIC 另一端，所有帧先进入 Rust runtime
    HostHeldEndpoint,
    /// QEMU user-mode networking 或等价物；可管可控但不是帧级所有权
    UserModeNat,
}

pub enum ControlChannel {
    Ssh,
    Vsock,
    Serial,
    None,
}

pub struct RuntimeCapabilities {
    pub host_held_network: bool,
    pub vsock: bool,
    pub serial_console: bool,
    pub save_restore: bool,
    pub snapshot_clone: bool,
    pub shared_folder: bool,
    pub gui_agent_support: bool, // Xvnc/桌面是否已验证，而非 GPU 是否暴露
    pub network_ownership: NetworkOwnership,
    pub control_channels: Vec<ControlChannel>,
}
```

## Trait 草案

```rust
pub trait VmRuntime {
    fn kind(&self) -> BackendKind;
    fn capabilities(&self) -> RuntimeCapabilities;

    fn prepare(&self, spec: &EnvironmentSpec) -> Result<(), RuntimeError>;
    fn start(&self, id: &EnvironmentId) -> Result<(), RuntimeError>;
    fn stop(&self, id: &EnvironmentId, mode: StopMode) -> Result<(), RuntimeError>;
    fn delete(&self, id: &EnvironmentId) -> Result<(), RuntimeError>;
    fn state(&self, id: &EnvironmentId) -> Result<EnvironmentState, RuntimeError>;

    fn evidence_channels(&self, id: &EnvironmentId) -> Result<EvidenceChannels, RuntimeError>;
    fn exec(&self, id: &EnvironmentId, cmd: &GuestCommand) -> Result<GuestOutput, RuntimeError>;

    fn pause(&self, id: &EnvironmentId) -> Result<(), RuntimeError>;
    fn save(&self, id: &EnvironmentId, target: &SnapshotRef) -> Result<(), RuntimeError>;
    fn restore(&self, id: &EnvironmentId, snapshot: &SnapshotRef) -> Result<(), RuntimeError>;
}
```

注意：这个 trait 是目标形态，不应一次性套到现有代码。短期更适合先引入 backend descriptor/capabilities，再逐段迁移。

## 推荐迁移阶段

### 阶段 R0：文档与能力模型（本轮）

- 固定上述能力词汇。
- 把 `OPEN-ITEMS` 中 vz-native 从 spike 转为生产化路线。
- 不改生产代码。

### 阶段 R1：backend descriptor（低风险代码）

在 `creance-vm` 增加 `runtime.rs`：

- `BackendKind`
- `NetworkOwnership`
- `ControlChannel`
- `RuntimeCapabilities`
- `current_backend_for_platform() -> BackendDescriptor`

先只用于 `/api/status`、诊断和测试断言，不改变行为。

### 阶段 R2：生命周期接口抽出

把现有这些函数背后的平台分叉收拢到统一 facade：

- `setup_instance`
- `up`
- `stop_vm`
- `delete`
- `instance_running`
- `ssh_target`

阶段目标：调用方只依赖 facade，不直接知道 Lima/QEMU。行为仍完全一致。

### 阶段 R3：vz-native backend skeleton

详细生产化任务书见 `docs/BRIEF-2026-12-07-vznative-supervisor.md`。核心变化：spike 不直接产品化，先生成 per-environment supervisor，由它持有 VM/vsock/serial/network attachment；网络按 R4 走 provision NAT + runtime no-NIC。

macOS-only `vznative/`，只实现：

- EFI raw image boot
- seed disk
- serial evidence
- machine identifier persistence
- start/stop/state

网络先不可用或 NAT 临时模式，明确不能用于生产首启。

### 阶段 R4：生产网络形态（已修正）

原假设是 host-held production netstack：透明 TCP/UDP forwarding 到 mihomo、DNS/QUIC/WebRTC 策略、backpressure/reconnect/flow control、foreign frame accounting + escape probes、与 gate evidence 联动。

2026-12-07 复审后修正：**透明 netstack 不再是第一主线**。现有 guest TUN + wire 架构允许 runtime 正常运行态不配置上游 NIC；这比在宿主机重写 TCP/IP 栈更小、更强、更可审计。R4 应先做 wire-only/no-NIC + vsock 控制面，透明 netstack 只保留为未来原始 IP 需求时的备选。完整论证见 `R4-NETSTACK-PRODUCTION-2026-12-07.md`。

未完成生产网络形态前，vz-native 不得成为默认 backend。

### 阶段 R5：vsock evidence/control 与 save/restore

- exec/evidence 从 ssh 渐进迁移到 vsock；ssh 保留 debug fallback。
- macOS 14+ save/restore 进入性能路线。
- APFS clonefile/snapshot 与环境快速复制联动。

## 当前各 backend 能力初判

| Backend | host-held network | vsock | save/restore | 生产状态 |
|---|---:|---:|---:|---|
| Lima vz | ❌ | 🟡 Lima 内部有，但不受 creance 控制 | 🟡 上游 PR 方向存在 | 当前默认（macOS） |
| vz-native | ✅（spike 证实） | ✅（spike 证实） | ✅ Apple API 支持 | spike 完成，未生产化 |
| QEMU/KVM | 🟡 可用 tap/slirp 设计达到受控出口 | ✅ 已有数据面经验 | 🟡 可行但需设计 | 当前默认（Linux） |
| QEMU microvm | 🟡 | ✅/🟡 | 🟡 | 未评估 |
| cloud-hypervisor | 🟡 | ✅ | ✅ | 未评估 |
| Firecracker | ✅/🟡（需自建网络） | ✅ | ✅ | 不适配当前 Ubuntu 桌面形态，远期 |

## 风险与边界

1. 不应把 `VmRuntime` 做成“巨型上帝 trait”。文件共享、provision、gate/evidence 是协作模块，不应塞进 runtime。
2. `exec` 是过渡接口。长期目标是 evidence/control over vsock，而不是永远 ssh。
3. host-held network 不是单纯性能优化，而是安全语义变化；上线必须配完整 escape-test。
4. save/restore 会引入状态一致性问题：磁盘、机器ID、网络连接、gate lease、证据时效都必须一起定义。

## 本轮结论

R1 的最小 descriptor 已落地：`creance-vm/src/runtime.rs` 声明当前平台事实，`/api/status.runtime` 以生成类型暴露；`RuntimeNetworkMode` 也已固化为 boot-time contract 词汇（nat/none），供 QEMU 实验与未来 vz-native 共用。未做后端选择或大重构。真正生产化 vz-native 前，必须先完成 R4 生产网络形态；2026-12-07 复审结论是优先 wire-only/no-NIC，而不是先写宿主机透明 netstack，否则会得到一个“能启动但不能给 agent 用”或“能联网但难审计”的 runtime。
