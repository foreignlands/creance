# 执行计划：VmRuntime、网络证据链与产品化清理（2026-12-07）

本文合并两类任务：

1. `docs/OPEN-ITEMS-2026-12-06.md` 与 ROADMAP 中尚未闭环的残留项；
2. 业主 2026-12-07 新增的 9 条调研/产品化要求。

执行原则：能在云端 Linux 完成的自审、调研、设计、测试先完成；不阻塞等业主。只有真实订阅验证、macOS 最终实机验收、视觉方向选择、是否推送/发布，才留给业主。

## 一、残留任务盘点（当前理解）

### 已闭环但文档未更新

- P0 vz-native spike：已完成，结论为“可行，核心价值是网络拓扑所有权”；证据在 spike worktree 的 `docs/SPIKE-2026-12-06-vz-native.md`（本地 spike 分支 `a904534`，未推送未合并）。
- xterm WebGL/背压、异步 setup、生命周期锁、结构化 `/api/check`、安全检查持久化、统一 TS API client：已完成。

### 仍然有效的主要残留

1. `network-verify` 真实订阅正路径：必须业主在 macOS 跑一次，AI 无法自闭环。
2. legacy 工作台 React 化、⌘K、React xterm/noVNC、Tauri 原生质感。
3. 多环境/profile、空态/加载/错误态系统化、诊断包 UI。
4. 外部工件 pin + SBOM、配置/状态迁移、快照与 crash-safe 写入。
5. 签名公证：业主明确暂缓，但发布流程要预留位置。
6. 性能：黄金镜像、suspend/resume、事件驱动、bench/性能预算。
7. `docs/design` 与历史 markdown 膨胀治理。

## 二、新增任务归并

| 业主要求 | 归并工作流 | 交付 |
|---|---|---|
| 1. 完备计划后推进 | 本文件 | 执行计划 + 状态更新 |
| 2. ISP/DNS/WebRTC/RTT/TCPing/BGP 防泄露 | 网络证据链评审 | `docs/NETWORK-LEAK-REVIEW-2026-12-07.md` |
| 3. 云端 Linux 自审测试后再通知 | 验证纪律 | `sh scripts/ci.sh` + 可用 scratch 实机链 |
| 4. Claude Cage 最新迭代 | 竞品调研 | `docs/COMPETITIVE-REVIEW-2026-12-07.md` |
| 5. 多 coding agent 编排器、Orca、Cherry Studio | 同上 | 同上 |
| 6. kiro crew / kiro cli 接入借鉴 | 同上 + agent registry 路线 | 同上；不支持多机/云服务 |
| 7. macOS/Linux 原生虚拟化高效方案 | runtime 调研 | `docs/VIRTUALIZATION-RUNTIME-REVIEW-2026-12-07.md` |
| 8. 高颜值开源前端 UI 调研 + demo | UI 选型 | `docs/UI-LIBRARY-REVIEW-2026-12-07.md` + 本地 demo/截图 |
| 9. GitHub 二进制发版预备 | 发布工程 | release workflow 设计/低风险落地 |

## 三、执行顺序

1. **计划与状态修正**：先把过时 open-items 状态修正，避免后续会话按旧事实派活。
2. **调研批**：竞品、UI、虚拟化、防泄露四路顺序调研；所有数据必须给来源，严禁编造。
3. **VmRuntime 抽象预备**：先写设计与边界，再做不改变行为的低风险代码整理；不把 spike 直接并入主线。
4. **UI demo 预备**：做可比较的轻量视觉方向 demo/截图，供业主快速选择；不直接重构生产界面。
5. **release 预备**：在签名公证暂缓前提下，准备矩阵构建、artifacts、checksums、SBOM 的流程设计；能安全落地的先做。
6. **全仓质量审查**：代码 + 文档，修复确定项，其余列清单；清理冗余 markdown 但不删除仍有历史/审计价值的记录。
7. **验证与汇总**：Linux 全量 CI；能用 scratch 验证的做 scratch 验证；最后一次性列出业主事项。

## 四、VmRuntime 预备的既定方向

业主已确认“预备 VmRuntime 抽象”。原则：

- 不把 vz-native spike 代码直接并入生产。
- 先定义 runtime 能力边界：create/start/stop/delete、console/evidence、network endpoint、vsock/control、snapshot/suspend、identity/persona、resource metrics。
- 现有 Lima/QEMU 路径保持行为不变；vz-native 作为后续 macOS runtime backend。
- Linux 短期仍以原生 QEMU/KVM 为主；同时评估 cloud-hypervisor/Firecracker 是否值得引入。
- 网络目标按 R4 修正为 wire-only/no-NIC + vsock/ssh 控制面；host-held endpoint 与透明 netstack 只保留为未来原始 IP 需求备选。

## 五、明确不做

- 不做多机管理、云服务、控制平面 SaaS。
- 不在本轮正式上线签名公证。
- 不承诺反指纹“免疫”；所有防御评审按可防御/可缓解/不可防御分级。
- 不把调研中的 UI 库直接大块引入生产；先看接入成本和审美方向。

## 六、最后需要业主的事项（预备清单，最终汇总时复核）

1. 在 macOS 用真实订阅跑 network-verify 正路径。
2. 对 UI demo 选择视觉方向。
3. 决定是否推送/发布对应 GitHub Release 流程。
4. 决定是否接受 vz-native 生产化的分期路线。


## 2026-12-07 后续修正

R4 网络路线复审完成：优先 wire-only/no-NIC + vsock 控制面；透明 netstack 降级为未来原始 IP 需求的备选。详见 `R4-NETSTACK-PRODUCTION-2026-12-07.md`。

### 2026-12-07 N2 状态修正

Linux QEMU provision/runtime 双阶段实验已完成云端全生命周期验证：provision NAT、runtime 显式 no-NIC、ssh-over-vsock 控制面、ssh -R wire、fake-ip DNS、自托管核心正路径、fail-closed与恢复 NAT均实证。默认行为仍未切换；wire-ready 健康建模与 vz-native 默认化评审属于下一阶段。

### 2026-12-07 vz-native supervisor 预备

### 2026-12-07 boot contract 预备完成

QEMU 现在把每次 boot 的 network/control/pid/start-token 原子记录为 `boot-contract.json`；`/api/status.runtime` 只在 pid/start-token 匹配且 qemu 存活时暴露 active contract，legacy 工作台显示当前/默认形态。无 NIC boot 后续 ssh 控制面从 contract 继承，显式 `ip` 会 fail-fast。这是 N4 默认切换前的必要状态建模，不等于默认切换。

生产化任务书已写入 `docs/BRIEF-2026-12-07-vznative-supervisor.md`：核心是 per-environment supervisor 持有 VZ VM/vsock/serial/network attachment，网络沿用 provision NAT + runtime no-NIC，初期 wire 复用 ssh -R over ssh-over-vsock。云端低风险预备已把 `RuntimeNetworkMode` 固化为共享 boot contract；后续必须 Mac 实机按 G0-G10 验收矩阵推进。
