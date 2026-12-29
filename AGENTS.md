# AGENTS.md — creance 仓库的会话须知

所有 AI 会话（执行者、夜审、评审、spike）开工前先读这一页。它不替代
`docs/PRODUCT-PROMPT-0.10.md`，只把散落各处、每个会话都要重新摸索的东西集中起来。
冲突时以 PRODUCT-PROMPT 与 DESIGN-SPEC 为准。

## 1. 开工三件事

1. **声明平台**：macOS 还是 Linux。cfg 门控代码只在本平台编译，「绿」是分平台的
   （PRODUCT-PROMPT §0.1、§7.9）。
2. **环境隔离红线**：永不碰 `~/.creance`、已有 profile、Lima 实例、launchd 服务。
   每条 `creance` 命令（含 `serve`、Tauri 壳）都显式带
   `CREANCE_CONFIG=/tmp/<scratch>/config.json`，端口与业主环境错开，用完即删
   （PRODUCT-PROMPT §0.3）。
3. **读对的文档**：见第 5 节导航。

### 工程决策

从用户在真实环境中要完成的一件事开始，先跑通闭环，再按可复现的失败迭代。明确记录已验证的场景、仍未覆盖的边界和下一次验收条件。原型阶段避免为假想问题堆叠防御或提前抽象，保留必要的安全和数据保护边界。充分利用模型的理解、规划与纠错能力，给它可检查的事实、约束和失败反馈。

保持模块职责清楚、可以独立替换。已有投入不决定后续方案，有实证时允许推翻技术路线。重要决定先调研。发现 Bug 后先用脱敏通用问题检索上游和社区，结合本地版本与复现证据比较方案、代价和适用条件，先写回归再修复。没有可靠先例就写明缺口。保护既有资产、共享环境和实机，把不可逆操作与关键产品取舍的最终决定权留给用户。

### 退役和迁移的五条硬规则

1. **Delete-First**。先固定新合同的回归测试和本轮 Kill List。迁移实现的第一步物理删除待退役文件或符号，用 Rust 编译器、TypeScript 类型检查和全仓搜索列全调用点，迁移到零编译错误。Unity C# 分批迁入的类可先加 `[Obsolete("Retired", error: true)]`，由 Unity 编译器报出所有调用点。禁止新旧并存兜底。范围限于已确认退役的项目代码和文件，保留用户数据、工作区原有改动与有效恢复记录。
2. **Negative Proof Gate**。每轮收尾及每次提交前必须派一名未参与实现的独立只读 research 子代理担任 `kill-list-verifier`。由其在仓库根目录确认 `command -v rg`，执行 `sh -x scripts/check-retired.sh` 中写死的全部 `rg` 命令与文件检查，报告范围、结果和退出码。每条 `rg` 仅退出 1 代表零匹配。命中、扫描出错、漏查或缺少独立复核均阻止提交，测试全绿也不能豁免。改动后重新核验。
3. **Wiring Proof Gate**。同一验证者对本轮新增或改造的上下文、枚举值与账本逐字段记录生产写入地点、真实读取地点及触发路径。持久化字段还要追到落盘、重载和消费。只有声明、默认值、测试写入或只读空账本均不通过。
4. **旧测试同步迁移**。专测退役路径的测试随旧实现一并删除或改写成新合同测试。不得为了编过旧测试保留旧实现、兼容壳、空方法或跳过检查。
5. **防复活**。每退役一条路径，同轮把准确的黑名单和范围写入 [永久清零脚本](scripts/check-retired.sh)，同步更新相关文档或合同测试。开发门禁与 CI 都运行脚本。保留逐条清零证据和读写表，自动门禁不能代替独立审查。

## 2. 命令

| 做什么 | 命令 |
|---|---|
| Linux 日常开发门禁（不替代 CI 或实机验收） | `sh scripts/dev-check.sh`，分工见 [Linux-first 开发与验收](docs/LINUX-FIRST.md) |
| 推送前的复合门禁（不可拆开替代） | `sh scripts/ci.sh` |
| Rust 测试 | `cargo test --locked` |
| UI 类型检查 / 单测 | `cd ui && npm run typecheck && npx vitest run` |
| UI 开发服务器 | `cd ui && npm run dev` |
| UI 构建（产物入库） | `cd ui && npm run build`（生成 `ui/dist` 与 `crates/creance/src/ui_assets.rs`） |
| Linux 桌面编解码与输入 | `sh scripts/check-display-linux.sh`，只用独立 Xvfb，另需 KVM 端到端验收，见 [Linux 验收](docs/LINUX-FIRST.md) |
| dist 新鲜度门禁 | `sh scripts/check-ui-dist.sh` |
| 设计稿 WKWebView 截图（macOS） | `sh scripts/screenshot-wkwebview.sh /tmp/shots` |
| 视觉方向稿对比集（macOS） | `SKINS=1 sh scripts/screenshot-wkwebview.sh /tmp/skin-shots`（不进基线） |
| 截图视觉回归（macOS） | `sh scripts/check-visual.sh`（基线在 `docs/design/baseline/`） |
| 探针清单门禁 | `sh scripts/check-probe-inventory.sh` |
| 本地 .app（内部 dogfood） | `sh scripts/build-local-app.sh` |

设计稿入口：`design-mock.html?s=<屏>&theme=dark|light[&native=1][&skin=mac|soft][&motion=0]`，
屏名见 `ui/src/design-mock/boot.tsx` 的 `screens` 表（`s4` 是故障屏；`s4b` 已不存在，
会回落到就绪屏）。组件陈列：`dev-kit.html`。`skin` 是视觉方向稿皮肤，只存在于
设计稿与组件总览。两者只在 `BUILD_DEVKIT=1` 时构建，生产 dist 不带。

**网络**：业主机器直连 GitHub / crates.io 时常断（超时、connection reset、
transfer too slow）；系统代理在 `127.0.0.1:7897`，但 git 和 cargo 默认不走。
遇到网络失败先走代理再重试，不要当成本地故障排查：

```sh
git -c http.proxy=http://127.0.0.1:7897 -c https.proxy=http://127.0.0.1:7897 fetch origin
https_proxy=http://127.0.0.1:7897 http_proxy=http://127.0.0.1:7897 cargo test --locked
```

端口以 `scutil --proxy` 实际输出为准；代理本身不通时才说明真的没有网。

## 3. 仓库纪律（每条都有过事故）

- **前端改了源码就要重建并提交 `ui/dist`**，否则 `check-ui-dist` 红。只动
  design-mock / dev-kit / `ui/src/ui/components/*.css` 不影响生产产物；动
  `tokens.css`、`next/`、`legacy/`、`main.ts`、`desktop.ts` 会影响。
- **颜色只许用 token**：组件 CSS 出现 hex/rgb/hsl/命名色即被
  `token-discipline.test.ts` 拦截。定义处只有 `tokens.css` 与（待评审的）
  `tokens-modern.css`。改表面或文字色要过 `contrast.test.ts`，不许放宽门槛。
- **界面层四条护栏**（PRODUCT-PROMPT §7）：业务逻辑在 Rust；接口类型从 Rust
  生成；运行时依赖只有 react/react-dom/xterm，桌面使用 WebCodecs 和来宾显示组件；非 Rust 部件逐个记档。
  不要在 TS 里手写状态机、校验、判定规则，也不要手写接口类型去「先凑合」。
- **安全地基只隐身不改动**：gate、egress、serve 安全语义、Tauri 配置、桌面通道
  的改动必须过夜审（`docs/REVIEW-PROMPTS-0.10.md` 甲）。
- **cfg 门控**：引用 `#[cfg]` 符号的测试自身也要在同一门控内；不要用 `#[allow]`
  或删测试消平台错误。
- **诚实**：不伪造进度和通过；未知显示未知；不承诺免封。设计稿里同样适用
  （例如 W4 只画阶段，不画百分比）。
- **秘密**：订阅 token、节点凭据、钥匙串内容不进 commit、文档、截图。
- **提交**：文档与规格直接提交 main；不推送除非业主明确要求；推送前跑 `ci.sh`。

## 4. 设计工作流

1. 先改设计稿（`ui/src/design-mock/`），用截图脚本在真实 WebKit 里出图，
   业主看截图判定。
2. 方向通过后才进生产组件（`ui/src/ui/react/`）与生产页面（`ui/src/next/`）。
3. 过程截图默认写入 `/tmp` 或会话附件，不再长期入库；只有采纳的一组更新到
   `docs/design/baseline/` 作为视觉回归基线。历史过程截图可从 git 历史恢复。
4. 离屏 WKWebView 不推进 CSS 过渡：截图 URL 必须带 `motion=0`（脚本已带）。

## 5. 文档导航

| 想知道 | 读 |
|---|---|
| 当前任务、阶段、验收、交接格式 | `docs/PRODUCT-PROMPT-0.10.md`（§8.0 自审、§8.2 五段交接） |
| 视觉规格（token、组件、逐屏） | `docs/DESIGN-SPEC-0.10.md` |
| 业主怎么工作、谁在协调 | `docs/HANDOFF-2026-11-30-product-review.md` |
| 防谁不防谁 | `docs/THREAT-MODEL.md` |
| 最新架构评审与优先级 | `docs/REVIEW-2026-12-02-architecture.md` |
| 前端选型理由 | `docs/ADR-2026-11-29-frontend.md` |
| 原生界面 spike 数据 | spike 工作树 `docs/SPIKE-2026-11-30-native-ui.md` |
| 文档入口、任务书状态与归档 | [文档索引](docs/README.md) |
| 最新交接（接力清单、待决事项、留在哪里） | `docs/HANDOFF-2026-12-15.md`（上一份是 `docs/HANDOFF-2026-12-14.md`） |
| 真实首启走查与卡点清单 | `docs/WALKTHROUGH-2026-12-13.md`（哪些能走通、哪些会卡住人，均在 macOS 实测） |
| 夜审交接 | [第 14 轮任务书](docs/NIGHT-AUDIT-BRIEF-2026-12-15-R14.md) 在 12 月 15 日交接时尚未启动。范围钉在 `2531c6a`，发现编号从 187 起。历轮结论与待办见[索引](docs/README.md)。 |
| 全量待完成清单（按代码核实） | `docs/OPEN-ITEMS-2026-12-13.md`（接手后核实；`docs/OPEN-ITEMS-2026-12-06.md` 是接手前的历史） |

## 6. 代码地图

| 目录 | 内容 |
|---|---|
| `crates/creance` | CLI、`serve`（回环 HTTP + WS）、终端、桌面桥、escape 探针 |
| `crates/creance-vm` | profile、Lima(vz)/QEMU 生命周期、provision、身份与设备画像 |
| `crates/creance-net` | 出口证据、DNS、wire |
| `crates/creance-proxy` | 订阅导入、节点库、mihomo 运行时 |
| `crates/creance-gate` | 开闸/租期/fail-closed |
| `app/` | Tauri 2 壳（窗口指向进程内 `serve`） |
| `ui/` | Vite + React 18 + TS；`src/next` 生产首跑，`src/legacy` 旧工作台，`src/ui` 设计系统，`src/design-mock` 静态稿 |
| `harness/` | 红队/修复循环 |
