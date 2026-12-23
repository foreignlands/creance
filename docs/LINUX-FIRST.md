# Linux-first 开发与验收

**日常在 Linux 开发，按平台分别验收。** 云端 Linux 是主开发环境；Mac 保留为
Lima/vz、WKWebView 和桌面体验的真机验证环境。CLI、Rust 业务逻辑和 React 工作台
共用一套实现，不把 macOS 分支删掉，也不为 Linux 另建一套 UI。

## 开发顺序

1. **先建立可重复的首启基线。** 从当前 main 小批合入通用维护修复。在任何普通
   Linux 开发机上，从编译出来的 CLI 启动工作台，验证新 profile → 状态/内嵌页面
   → 初始化，但不跟真实订阅、账号、QEMU 或桌面工具链绑定。
2. **P1 完成一条单环境旅程。** 以 Rust 的状态和接口为准，从现有 P1 分支分批接入
   工作台、终端和错误反馈，不直接合整个原型。先做合成 profile 的可重复验证，再做
   QEMU/KVM 和 macOS 真机验证。未闭环前保留 legacy 入口。
3. **P2 做可恢复的向导，再做多环境。** 用户刷新、取消或重启后，按能确认的事实恢复，
   不把选中过节点当作联网验证通过。先做单 profile 的完整旅程，之后再加多 profile。
4. **P3 做可安装、可交接的试用包。** 优先验证首启必需组件的随包交付，确保来源和哈希
   可核对；整盘模板、签名及外部分发单独排期。合入代码不等于发版。

## 证据分层

| 场景 | 在哪里跑 | 通过意味着什么 |
|---|---|---|
| 快速开发门禁 | 云端 Linux；Rust、Node 22 与锁定依赖 | 工作区构建及 lint、API 类型、CLI 本地首启 HTTP/资产和 UI 测试通过。没有运行虚拟机。 |
| 合并门禁 | GitHub PR 的 Linux 和 macOS 作业 | 目标提交在各平台通过托管门禁，包括 Tauri 编译检查；不代表 app/VM 实际启动。 |
| Ubuntu 运行验收 | 有 QEMU 和可访问 `/dev/kvm` 的 Ubuntu x86_64 | 验证 J1 首启、J2 日常工作台、J3 故障与恢复。缺 KVM 时明确标未验，不以软件模拟或 CI 顶替。 |
| Mac 回归 | Apple Silicon 真机，Lima/vz、WKWebView | 验证 J1–J3、托盘、关窗再开、终端续用和视觉基线。macOS CI 不能替代。 |
| 发版 | 独立的打包/验收流程 | 新安装、更新和校验和通过；未签名包仅内部试用，正式分发另行确认。 |

J1–J3 的细则见 [产品规格](PRODUCT-PROMPT-0.10.md)。交接记录 commit、平台和
后端，分别写清通过、失败和未跑，附上最小复现或测试命令。未跑的测试不写成通过。

## 云端从零开始

准备 Rust toolchain、Node 22、npm、Git 和 ripgrep。Linux 门禁还需要 Python 3.11+、dpkg-deb、gpgv、openssl 和 ldd，用于离线验证桌面安装器。签名样本随仓库提供，不需要下载桌面应用。然后从干净分支运行

```sh
(cd ui && npm ci)
sh scripts/dev-check.sh
```

改了前端先运行 `(cd ui && npm run build)` 并提交生成物；新鲜度门禁比较提交
中的产物。快速门禁不替代 `sh scripts/ci.sh`。它不碰已有 profile，也不需要
代理订阅或账号。局部调试必须显式使用独立 `CREANCE_CONFIG`，不要复用宿主的
日常配置。云机缺 `/dev/kvm` 时继续做开发与接口验证，不绕开硬件验收。
