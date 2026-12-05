# 待完成清单（2026-12-06 核实）

每条都按代码现状核实过，不是凭记忆。状态：❌ 未开始 / 🟡 部分 / ✅ 已闭环。
核实基点：`e932986`（macOS arm64）。会话派活时按「让 Devin 阅读本文 + 对应任务书」。

## 一、安全与架构（最高优先级）

| 事项 | 状态 | 入口 |
|---|---|---|
| P0 vz-native spike：macOS 直接驱动 Virtualization.framework，补单出口第二层；同时是 suspend/resume 性能卖点的前提 | ❌ | `docs/BRIEF-2026-12-02-vz-native.md` |
| P1 指纹纠偏 | 🟡 | `docs/BRIEF-2026-12-02-fingerprint-fixes.md` |
| ├ F7 Datadog 遥测拦截 | ✅ | `TELEMETRY_KEYWORDS` REJECT 已落地 |
| ├ MAIN world + all_frames 注入覆盖、弱断言修复 | ✅ | provision.rs `fingerprint_injection_leg_is_present_and_armed` |
| ├ F1 GPU 串仍是 Windows Direct3D11（4 处，Linux 环境自相矛盾） | ❌ | `crates/creance-vm/src/deviceprofile.rs` |
| ├ F2 Xvnc 仍固定 1280x800，未跟随伪装分辨率 | ✅ | 已跟随 DeviceProfile；availHeight 不再做 Windows 任务栏假设 |
| └ F6 浏览器仍带 `--no-sandbox` | ✅ | CfT `chrome_sandbox` 改 root-setuid，启动参数已移除 |
| macOS 单出口第二层短期宿主侧方案 | ❌ | 等 P0 spike 结论 |

## 二、stage0 / serve（`docs/REVIEW-2026-12-05-stage0.md` 明示保留）

- **network-verify 正路径未端到端验证**——需业主在 macOS 用真实订阅跑一次；唯一阻塞「首启可信」的验证缺口，AI 无法自闭环
- setup 仍是同步长请求，不是跨重入可恢复的异步任务
- up/setup/stop 跨进程互斥不完整
- `/api/check` 无结构化分阶段结果
- 安全检查结果持久化、完整 `vm_state` 枚举、显式出口 drift 布尔
- `ui/src/api/client.ts` 统一客户端未抽取（`types.gen.ts` 已生成且有新鲜度测试，底座已就位）
- `docs/design` 体积膨胀未治理

## 三、前端与产品

- **legacy 工作台（vanilla JS）仍是已配置用户看到的主界面**——Shell/Sidebar/TabBar/Drawer/StatusBar/CommandPalette 已生产化（`ui/src/ui/react/shell.tsx`），但尚未组装成真实工作台。前端最大的未竟事项
- ⌘K 命令面板只有设计稿，未接真实命令
- xterm/noVNC 的 React 封装未做
- Tauri 原生质感未做：毛玻璃侧栏、overlay 标题栏+红绿灯避让、原生菜单 ⌘K/⌘T
- 多环境支持（后端先行，UI 目前按单环境设计）
- 空态/加载/错误态系统化、文案集中、VoiceOver 走查

## 四、生产级 / 发布（试用前必须）

- **签名+公证未做**——`scripts/build-local-app.sh` 产物会被 Gatekeeper 拦，同事装不上
- Tauri updater：自动更新 + 签名校验 + 回滚
- mihomo/Ubuntu 镜像的外部工件 pin + SBOM（CfT 已有 sha256 pin，模式可复制）
- 配置/状态文件版本化迁移；破坏性操作前磁盘快照（APFS clonefile）；crash-safe 写入
- 托管 CI：`.github/workflows/ci.yml` 已存在 ✅；J1/J2 真实旅程自动化验收未做
- 一键导出诊断包（`diagnose.rs` 有基础，未接到 UI）

## 五、性能卖点（全部未开始）

- 预构建黄金镜像：首跑 10–20 分钟 → 分钟级，单项收益最大
- suspend/resume 秒级恢复（依赖 vz-native，macOS 14+）
- virtio 内存 balloon、APFS clonefile 秒开新环境
- 事件驱动替代 `/api/status` 轮询（待机功耗趋零的前提）
- xterm WebGL 渲染 + 背压（spike 已暴露 flood 输出问题）
- `bench/` 目录 + CI 性能预算门禁 + 公开可复现的对比数据

## 建议顺序

1. 业主在 macOS 用真实订阅验证 network-verify 正路径（唯一非 AI 闭环项）
2. F1/F2/F6 指纹纠偏：小改动、负收益转正，一个执行者会话可完成
3. P0 vz spike：同时解锁安全缺口与性能卖点
4. 签名公证：决定同事能否试用
5. legacy 工作台 React 化：决定产品卖相
