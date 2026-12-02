# 评审：指纹级隔离可行性与原生技术栈（2026-12-02）

评审人：Devin（前端审美会话，顺带通读方案）。范围：`THREAT-MODEL.md`、
`BAN-DEFENSE-STUDY-2026-11-21.md`、`B-CLASS-RESEARCH.md`、
`SPIKE-2026-11-30-native-ui.md`（spike 工作树）与 `crates/` 相关实现。
只评审，未改任何产品代码。行号以 main `a7b49b3` 为准。

## 结论

架构方向对，**账号间不可关联**这一层是做得最扎实的。但有两处要先处理：

1. **P0** macOS（主验收平台）的单出口只有 guest 内一层，威胁模型里的
   「双层 fail-closed ✅」在 macOS 上不成立。
2. **P1** 浏览器指纹注入目前制造的矛盾比它掩盖的多，是负收益。

## 1. 「指纹级隔离」分四层

| 层 | 对手 | 结论 |
|---|---|---|
| L-A 囚笼不可逃、宿主不可达 | 威胁模型 A 类 | Linux 达成；macOS 缺第二层（§2） |
| L-B 账号间不可关联（CLI） | 封号主信号 | 路线正确，大部分落地；两个缺口（§3） |
| L-C 浏览器指纹 | B 类 L1 | 当前做不到，且实现自相矛盾（§4） |
| L-D 网络 | IP 信誉 | 取决于用户代理质量；产品只能测量与告警（B-CLASS L3） |

## 2. P0：macOS 单出口只有一层

- QEMU/Linux：guest iptables（egress-lock）+ slirp `restrict=on` 拓扑层，双层。
- macOS/Lima vz：`crates/creance-vm/src/vm.rs:356-377` 明写 Lima 后端
  「has no restrict equivalent — a no-op there」。只剩 guest iptables
  （`lima.rs:57` 的 usernet /32 表）。
- 威胁模型自己声明 guest root 不是信任边界。guest 内提权（内核/setuid 漏洞）
  → 清空 iptables → 经 Lima usernet NAT 以**宿主真实 IP**直连。这是最强的
  关联信号，也直接违背「单出口」产品承诺。
- 处置：
  - 短期：调研宿主侧可行的补丁（例如 usernet/gvisor-tap-vsock 侧过滤、
    宿主 pf 针对 VM 流量的规则），并在 `THREAT-MODEL.md` 如实把 macOS
    标成「单层」，直到补上。
  - 中期：直接用 Virtualization.framework（§5），网卡用
    `VZFileHandleNetworkDeviceAttachment` 由 Rust 进程持有，只把流量交给
    mihomo——guest 物理上没有第二条路。

## 3. L-B 账号间不可关联

已做对：per-env 持久 device_id（`crates/creance/src/cmds/identity.rs:164`）、
专属出口、种子化 hostname/用户名（`guestprofile.rs`）、时区跟随出口
（`provision.rs:106-109` 的 `~/.creance-tz`）、不改 body（天然避开
`apiBaseUrlHost` 上报）。

缺口：
1. **遥测拦截未落地**：BAN-DEFENSE §四.B 的 Datadog REJECT（唯一可无损封的
   通道）在 `crates/` 中搜不到，只存在于文档。
2. **用户群同构**：所有 creance 用户 = 同一 Ubuntu 镜像/内核/arch/node
   版本/包管理器，遥测里是一个「creance 用户群」级聚类。不可完全消除，
   应记入威胁模型并评估镜像/版本的轻度多样化是否值得。

## 4. P1：浏览器指纹注入（`deviceprofile.rs`、`provision.rs`）

现状问题，逐条可复现：

| # | 问题 | 位置 |
|---|---|---|
| 1 | 4/5 的 GPU 串是 `Direct3D11`（Windows），而 UA/`navigator.platform` 是 Linux；Apple Silicon 上 guest 是 aarch64，却报 Intel/NVIDIA 显卡 | `deviceprofile.rs` `GPUS` |
| 2 | `screen` 伪装 1920×1080 等，但 Xvnc 固定 `1280x800` 且 `--start-maximized`：窗口明显小于「屏幕」；`availHeight - 40` 是 Windows 任务栏假设 | `deviceprofile.rs` `INJECT_JS`；`provision.rs:104` |
| 3 | 内容脚本未声明 `match_origin_as_fallback`/`match_about_blank`：`about:blank`/`srcdoc` iframe 与 Worker/OffscreenCanvas 读到真实 llvmpipe | `provision.rs:268` manifest |
| 4 | 只覆写函数自身 `toString`；`Function.prototype.toString.call(fn)` 直接露出源码 | `INJECT_JS` `nativeish` |
| 5 | canvas/WebGL/audio 渲染哈希对所有 creance 用户恒同（同一软件渲染栈）——跨账号、跨用户可聚类 | 架构性 |
| 6 | 浏览器 `--no-sandbox` 启动 | `provision.rs:112` |
| 7 | 测试钉住失效：`|| s.contains("world")` 让 manifest 断言恒真 | `provision.rs:1372` |

建议（一致性优先于伪装）：
- persona 是「一台说得通的 Linux 机器」：GPU 只选 Mesa/Linux 串，或不伪造
  GPU（llvmpipe 在 Linux VM/RDP 用户里真实存在，至少自洽）。
- Xvnc `-geometry` 取 persona 的屏幕值；去掉 `-40`。
- manifest 补 `match_origin_as_fallback: true`；Worker 路径单列评估。
- 去 `--no-sandbox`（需要给 guest 配 user namespace 或 setuid sandbox）。
- 修 #7 的测试。
- 真正的「指纹级」只有引擎补丁级浏览器（Camoufox 路线）能做到，维护成本
  长期化。对 Claude Code 场景，浏览器只在 OAuth 登录时短暂暴露，优先级
  低于 L-A/L-B。产品文档如实写边界（与 B-CLASS 决策点 3 一致）。

## 5. 原生技术栈

| 部件 | 评价 |
|---|---|
| Rust 核心 | ✅ |
| Tauri + WKWebView | 保留到 1.0。spike 实测 footprint 121 vs 575 MB、启动 0.6 vs 3 s 均是 Tauri 占优；iced 路线 5–8 周且有终端洪水背压问题。用 Tauri `windowEffects`（sidebar 材质）+ 原生菜单补质感，2026-12-02 现代化设计稿已按此留好结构 |
| **Lima（Go，brew 安装）** | **最该替换的非原生件**。`objc2-virtualization`（MIT/Apache，0.3.x，活跃）直接调 Virtualization.framework |
| mihomo（Go） | 保留。Rust 生态对 vless/reality/hysteria 覆盖不全 |
| QEMU（Linux） | 合理 |

直接用 Virtualization.framework 的收益：
1. 拓扑级单出口（补 §2）。
2. 原生 virtio-vsock 替 macOS 上仍在用的 `ssh -R` 数据面（ROADMAP 0.7 第 9 条）。
3. 去掉 root 常驻的 lima-guestagent 面（`sock-lima-guestagent` 探针）。
4. per-persona 持久 `VZGenericMachineIdentifier`、MAC。
5. 用户免装 brew/lima。

代价：签名 + `com.apple.security.virtualization` entitlement；自管 Linux
内核/EFI 启动与磁盘镜像；一个单独放开 `unsafe_code` 的 crate（工作区默认
deny）。SMBIOS 仍不可注入（Apple 边界不变）。

## 6. 优先级

1. P0 macOS 出口第二层：短期调研 + 威胁模型如实标注；中期 Virtualization.framework spike。
2. P1 修浏览器注入矛盾（或先关注入），修 #7 测试。
3. P1 落地 Datadog 拦截 + 对应 escape 探针；威胁模型补「用户群同构」。
