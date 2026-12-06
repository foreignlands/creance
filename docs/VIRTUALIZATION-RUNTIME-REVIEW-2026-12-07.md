# macOS/Linux 原生虚拟化高效方案评审（2026-12-07）

目标平台只保留：macOS Apple Silicon、Ubuntu 24.04 x86_64。评价维度：隔离强度、宿主网络所有权、桌面/终端能力、启动/恢复性能、依赖体积、工程成本。

## 结论先行

1. **macOS：主路线应是自有 vz-native runtime。** Virtualization.framework 已是最高效原生路径；Lima vz 本质也走它。我们替换 Lima 的收益不是 CPU 虚拟化性能，而是删掉 hostagent/gvproxy/provisioner 隐式行为面，并拿到 host-held network endpoint、vsock、save/restore 的直接控制权。
2. **Linux：短期继续 QEMU/KVM，但把 QEMU 用法收敛到 microVM-like 最小设备面。** Firecracker/cloud-hypervisor 不应马上替换 QEMU；它们适合 serverless/ephemeral workload，但 creance 还需要 Ubuntu cloud image、Xvnc 桌面、agent 工具链与文件共享，迁移成本高。
3. **性能重点不是“换 hypervisor”。** 实测 vz-native 与 Lima vz 冷启动接近，真正大头是 cloud-init/provision/systemd/工具链安装。性能收益最大的是黄金镜像、snapshot/resume、事件驱动和减少 provision。
4. **VmRuntime 抽象必须先做。** 否则 macOS vz-native、Linux QEMU、未来 cloud-hypervisor 会再次把生命周期逻辑散落得到处都是。

## 方案对比

| 方案 | 平台 | 优势 | 核心缺点 | 判定 |
|---|---|---|---|---|
| Apple Virtualization.framework 直驱 | macOS arm64 | 原生、无额外 VM 管线路由器；支持 filehandle network、vsock、save/restore；release binary 可很小 | objc2 unsafe/生命周期复杂；entitlement 必需；反指纹仍暴露 Apple VZ | **主路线** |
| Lima vz | macOS arm64 | 成熟、cloud-init/ssh/provision 完整；已可用 | hostagent/gvproxy/ControlMaster 行为面大；网络所有权不在 creance；依赖面大 | 过渡 runtime |
| QEMU/KVM | Linux x86_64 | 通用、内核 KVM 性能、cloud image 兼容、设备模型完整、已落地 | 进程/设备面较大；配置复杂；snapshot/resume 需要自己设计 | **短期主路线** |
| QEMU microvm machine | Linux x86_64 | 比完整 QEMU 更少设备面、更接近 Firecracker 思路 | cloud image/设备兼容性要重测；不如 cloud-hypervisor 简洁 | 可作为 QEMU 优化方向 |
| Firecracker | Linux x86_64/aarch64 | Rust、极简设备模型、快照能力强、启动极快 | 只支持 Linux host/guest；设备极少；需要 kernel+rootfs 形态；Ubuntu cloud/cloud-init 适配成本高 | 远期专用 backend，不急于上 |
| cloud-hypervisor | Linux x86_64 | Rust、REST API、snapshot/restore、virtio-fs/vsock 较强 | 文档明确 virtio-GPU 不支持/不稳定；生态小于 QEMU；仍需重做 runtime | 值得 spike，非短期替换 |
| gVisor/runsc | Linux | 启动快、容器密度高 | 不是 VM，用户态内核兼容/系统调用语义不同；不能给 agent 完整 Ubuntu 机器感 | 不符合产品定义 |
| apple/container | macOS | OCI 化、每容器独立 VM 思路值得借鉴 | Apple 生态新项目，目标是容器不是桌面 Linux 工作台 | 借鉴思想，不直接依赖 |

## macOS 细节

### 为什么直驱 VZ 是正解

vz-native spike 已实测：

- framework start 110–121ms；
- 已初始化磁盘到 shell 约 10s；
- 宿主 Rust release binary 2.4MiB；
- host-held endpoint 可使 guest 无默认 NAT 后路；
- virtio-vsock 可用；
- machine identifier 可持久化。

Apple WWDC23 明确介绍了保存/恢复 VM：`pause` 后调用 `saveMachineState`，磁盘等外部资源单独 clone，之后可恢复。来源：<https://developer.apple.com/videos/play/wwdc2023/10007/>。这直接对应 creance 的 suspend/resume 性能卖点。

Lima 也在做 vz auto save/restore PR（<https://github.com/lima-vm/lima/pull/2900>），说明这个方向是社区共识；但如果我们自己持有 runtime，就不必被 Lima PR 节奏和抽象约束。

### 代价

- `unsafe` 多，必须集中在 runtime backend，不能扩散到业务层。
- entitlement/签名是开发/发布硬门槛。
- DMI 仍暴露 Apple Virtualization Generic Platform，反指纹不因直驱而解决。

## Linux 细节

creance 的目标不是 serverless 高密度短任务，而是“完整 Ubuntu 机器”：systemd、cloud-init、Xvnc、浏览器、desktop agents、ssh/serial/vsock、文件共享、长期运行。QEMU/KVM 虽然重，但最匹配。

Firecracker 官方 FAQ 明确设备模型只有 virtio-net、virtio-balloon、virtio-block、virtio-vsock、serial console、minimal keyboard controller（<https://github.com/firecracker-microvm/firecracker/blob/main/FAQ.md>）。这对极简 serverless 是优势，对 creance 是适配成本。Firecracker snapshot 文档也说明 snapshot/restore 很强，但 network/vsock packet loss、连接状态不保证延续（<https://github.com/firecracker-microvm/firecracker/blob/main/docs/snapshotting/snapshot-support.md>）。

cloud-hypervisor 有 REST API 与 snapshot/restore（<https://github.com/cloud-hypervisor/cloud-hypervisor/blob/main/docs/snapshot_restore.md>），但官方 generic vhost-user 文档明确 virtio-GPU 目前不工作（<https://github.com/cloud-hypervisor/cloud-hypervisor/blob/main/docs/generic-vhost-user.md>）。creance 桌面依赖 guest 内 Xvnc，因此并非硬阻塞；但它说明桌面/图形生态仍不如 QEMU 稳。

### Linux 建议路线

1. 当前 QEMU backend 保留。
2. 将 QEMU 命令行收敛为最小 virtio 设备面，记录每个设备的必要性。
3. 评估 qemu `microvm` machine 是否能运行我们定制 golden image；只做 spike，不承诺替换。
4. 若未来要做秒级 ephemeral coding environments，再单独评估 Firecracker/cloud-hypervisor backend。

## VmRuntime 抽象输入

无论 backend 如何，产品层只应看到这些能力：

```text
create/profile prepare
start/stop/delete
pause/save/restore（可选能力）
serial/console evidence
ssh/exec channel（过渡）
vsock/control channel（目标）
host-held network endpoint 或 managed NAT（能力分级）
identity/persona persistence
resource limits + metrics
snapshot/clone workspace disk
```

能力必须显式分级，而不是假定所有 backend 一样：

- macOS vz-native：host-held endpoint、vsock、save/restore 潜力高；ssh 可以退化掉。
- Lima vz：成熟 cloud-init/ssh；host-held endpoint 无控制权。
- Linux QEMU/KVM：成熟 cloud-init/ssh/vsock；host-held 网络可经 tap/user-net 设计实现。
- Firecracker/cloud-hypervisor：潜在高性能，但 desktop/cloud-init 兼容性待证。

## 最终路线建议

- **先抽象，后替换。**
- macOS 投入 vz-native 生产化；Linux 不急于换 hypervisor。
- 性能路线优先黄金镜像、预 provision、clonefile/快照、save/restore、事件驱动，而不是追逐 microVM 跑分。
