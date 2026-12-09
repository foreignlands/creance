# 待完成清单（2026-12-06 核实）

每条都按代码现状核实过，不是凭记忆。状态：❌ 未开始 / 🟡 部分 / ✅ 已闭环。
核实基点：`e932986`（macOS arm64）。会话派活时按「让 Devin 阅读本文 + 对应任务书」。

## 一、安全与架构（最高优先级）

| 事项 | 状态 | 入口 |
|---|---|---|
| P0 vz-native spike：macOS 直接驱动 Virtualization.framework，补单出口第二层；同时是 suspend/resume 性能卖点的前提 | ✅（spike 完成，生产化未开始） | spike 分支 `a904534`；生产化任务书 `docs/BRIEF-2026-12-07-vznative-supervisor.md` 已出，下一步需 Mac 实机做 supervisor skeleton |
| P1 指纹纠偏 | 🟡 | `docs/BRIEF-2026-12-02-fingerprint-fixes.md` |
| ├ F7 Datadog 遥测拦截 | ✅ | `TELEMETRY_KEYWORDS` REJECT 已落地 |
| ├ MAIN world + all_frames 注入覆盖、弱断言修复 | ✅（消亡） | 2026-12-06 起 JS 注入整体移除，Worker/iframe/toString 旁路随攻击面消失 |
| ├ F1 GPU 串仍是 Windows Direct3D11（4 处，Linux 环境自相矛盾） | ✅ | 采用任务书 b 的扩展版：删除 GPU/硬件 JS 伪造，真实 Linux 回答优先于自相矛盾伪装 |
| ├ F2 Xvnc 仍固定 1280x800，未跟随伪装分辨率 | ✅ | 已跟随 DeviceProfile；availHeight 不再做 Windows 任务栏假设 |
| └ F6 浏览器仍带 `--no-sandbox` | ✅ | CfT `chrome_sandbox` 改 root-setuid，启动参数已移除 |
| macOS 单出口第二层宿主侧方案 | 🟡 | spike 证明 host-held endpoint 可行；2026-12-07 R4 复审改走 wire-only/no-NIC 主线，透明 netstack 降为备选 |
| control/wire transport 抽象 | 🟡 | 2026-12-07：Linux QEMU ssh-over-vsock 与显式 no-NIC runtime 实验路径已完成云端全生命周期实测（provision NAT → runtime no-NIC → 托管核心正路径 → fail-closed → 恢复 NAT）；wire-ready/健康证据已实现并完成真实 QEMU 状态链补验；QEMU boot contract 已持久化并驱动 `/api/status.runtime` 与后续 ssh 控制面（无 NIC boot 不再要求每个进程重复设置实验 env）。默认仍 NAT/IP/ssh -R；默认切换评审已出：暂不默认，provision seal/reboot 已实现并云端实机验证；2 小时 reauth-aware wire soak 已通过（118/118 小请求、4 次重授权 rc0、三轮 4×10MiB sustained 4/4；约 72 分钟 sshwire 重启一次但 daemon 一个周期内自愈、无探针失败）；sshwire 重启高置信根因已定位为 unattended-upgrade/needrestart 自动重启 libc-linked socat，新 provision 已写入 override（`e2c413e`，既有磁盘需重建获得）；恢复面已落地两层（doctor 显示 runtime request/topology/live contract；`creance runtime-mode nat|none` 持久化恢复/实验入口并在老磁盘上前置迁移警告，env 仅 debug override），仍缺向导式产品化、macOS 等价路线与完整老环境迁移向导；桌面/终端通道已在 no-NIC 实机补验 |

## 二、stage0 / serve（`docs/REVIEW-2026-12-05-stage0.md` 明示保留）

- ~~network-verify 正路径未端到端验证~~ ✅ 2026-12-07：业主提供的两个真实订阅已在云端 Linux 分别完成导入、选节点、`/api/network-verify` 200 与 US 出口绑定；macOS 实机仍建议在下次自然使用时复核，但不再是唯一阻塞项
- ~~setup 仍是同步长请求~~ ✅ `/api/setup` 已按 run_id 异步化，重载/重复点击可恢复等待；生命周期互斥已由命令层文件锁补齐
- ~~up/setup/stop 跨进程互斥不完整~~ ✅ 2026-12-06：命令层以 profile 内 `state/lifecycle.lock` 的 OS 文件锁包住整个生命周期命令，CLI 与任意 serve 进程共用同一边界
- ~~`/api/check` 无结构化分阶段结果~~ ✅ 2026-12-06：返回 config-load/egress-build/proxy-transport/gate-open 分阶段状态；旧客户端仍有顶层 error 摘要
- ~~安全检查结果持久化未做~~ ✅ 2026-12-06：escape-test 写入私有 `state/security-check.json` 并经 `/api/status.security` 暴露；`vm_state` 枚举与配置指纹 drift 布尔已进 `/api/status` ✅（出口证据 drift 仍由 exit policy/escape 探针分层表达）
- ~~默认代理端口被占用无恢复入口~~ ✅ 2026-12-07：启动托管核心自动改派空闲回环端口，gate daemon 记录并跟随 endpoint 重建；CLI 也补充 `--host-download` 解首次订阅导入鸡生蛋
- ~~`ui/src/api/client.ts` 统一客户端未抽取~~ ✅ 已抽取并由 next/boot/statusStore/FirstRun 使用；legacy vanilla JS 仍保留自有封装，随 React 化淘汰
- `docs/design` 体积已治理（2026-12-07：过程截图移出当前树，仅保留 baseline；历史可从 git 恢复）

## 三、前端与产品

- **legacy 工作台（vanilla JS）仍是已配置用户看到的主界面**——Shell/Sidebar/TabBar/Drawer/StatusBar/CommandPalette 已生产化（`ui/src/ui/react/shell.tsx`），但尚未组装成真实工作台。前端最大的未竟事项
- ⌘K 命令面板只有设计稿，未接真实命令
- xterm/noVNC 的 React 封装未做
- Tauri 原生质感未做：毛玻璃侧栏、overlay 标题栏+红绿灯避让、原生菜单 ⌘K/⌘T
- 多环境支持（后端先行，UI 目前按单环境设计）
- 空态/加载/错误态系统化、文案集中、VoiceOver 走查

## 四、生产级 / 发布（试用前必须）

- **签名+公证未做**——业主明确暂缓；`scripts/build-local-app.sh` 产物会被 Gatekeeper 拦，同事装不上
- Tauri updater：自动更新 + 签名校验 + 回滚
- 外部工件 pin + SBOM：mihomo 已有 sha256 pin；Ubuntu 镜像 pin/SBOM 与 release manifest 未闭环
- 配置/状态文件版本化迁移；破坏性操作前磁盘快照（APFS clonefile）；crash-safe 写入
- 托管 CI：`.github/workflows/ci.yml` 已存在 ✅；Tauri app lockfile 已纳入 `scripts/ci.sh` ✅；release workflow 已静态收紧但未真实 tag 验证；J1/J2 真实旅程自动化验收未做
- 一键导出诊断包（`diagnose.rs` 有基础，未接到 UI）

## 五、性能卖点（全部未开始）

- 预构建黄金镜像：首跑 10–20 分钟 → 分钟级，单项收益最大
- suspend/resume 秒级恢复（依赖 vz-native，macOS 14+）
- virtio 内存 balloon、APFS clonefile 秒开新环境
- 事件驱动替代 `/api/status` 轮询（待机功耗趋零的前提）
- ~~xterm WebGL 渲染 + 背压~~ ✅ 2026-12-06：WebGL renderer 懒加载；输出 ACK credit 使 serve 在浏览器落后时停止读取 guest stdout
- `bench/` 目录 + CI 性能预算门禁 + 公开可复现的对比数据

## 建议顺序

1. 业主在 macOS 用真实订阅验证 network-verify 正路径（唯一非 AI 闭环项）
2. VmRuntime 抽象 + vz-native 生产化分期：先做 control/wire transport 与 wire-only/no-NIC 双阶段网络，透明 netstack 不再默认第一主线
3. 签名公证：决定同事能否试用
4. legacy 工作台 React 化：决定产品卖相
