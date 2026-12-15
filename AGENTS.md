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

## 2. 命令

| 做什么 | 命令 |
|---|---|
| Linux 日常开发门禁（不替代 CI 或实机验收） | `sh scripts/dev-check.sh`，分工见 [Linux-first 开发与验收](docs/LINUX-FIRST.md) |
| 推送前的复合门禁（不可拆开替代） | `sh scripts/ci.sh` |
| Rust 测试 | `cargo test --locked` |
| UI 类型检查 / 单测 | `cd ui && npm run typecheck && npx vitest run` |
| UI 开发服务器 | `cd ui && npm run dev` |
| UI 构建（产物入库） | `cd ui && npm run build`（生成 `ui/dist` 与 `crates/creance/src/ui_assets.rs`） |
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
  生成；运行时依赖只有 react/react-dom/xterm/noVNC；非 Rust 部件逐个记档。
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
| 待执行的任务书 | `docs/BRIEF-*.md` |
| 最新交接（接力清单、待决事项、留在哪里） | `docs/HANDOFF-2026-12-15.md`（上一份是 `docs/HANDOFF-2026-12-14.md`） |
| 真实首启走查与卡点清单 | `docs/WALKTHROUGH-2026-12-13.md`（哪些能走通、哪些会卡住人，均在 macOS 实测） |
| 当前一轮夜审的范围与环境 | **第 14 轮的任务书已写好、尚未启动**（钉在 `2531c6a`，分支 `audit/2026-12-15-r14` 从第 13 轮的分支开出再合入 main，findings 从 187 起；任务书是 `docs/NIGHT-AUDIT-BRIEF-2026-12-15-R14.md`）。范围是第 13 轮的后续（`6750b66`：F-184 应答与 `stop_arm`、F-185 resize 的折叠、F-186 从端描述符与会话的护栏；宿主侧伪终端模块、终端通道、 serve 一层，不动安全核心）。在它报告之前，这些修复都算「待夜审」。**第 13 轮已结束**（提交 `2de3214` 在审计分支 `audit/2026-12-15-r13`，结论在该分支的 `harness/state/SUMMARY-2026-12-15-r13.md`，findings 184 到 186 在同一分支，已修）。第 12 轮已结束（提交 `160d99c` 在审计分支 `audit/2026-12-15-r12`，结论在该分支的 `harness/state/SUMMARY-2026-12-15-r12.md`，findings 183 在同一分支）。它把第 11 轮的 F-178 到 F-182 复核为：178、179、180 已修复且变异确认（`/api/stop` 的残窗和申报一致），181 修的是端点、没修内容（另立 183），182 已修复；F-183 已修复（`564bac4`）。第 12 轮的任务书是 `docs/NIGHT-AUDIT-BRIEF-2026-12-15-R12.md`。第 11 轮已结束（提交 `673020c` 在审计分支 `audit/2026-12-15-r11`，结论在该分支的 `harness/state/SUMMARY-2026-12-15-r11.md`，findings 178 到 182 在同一分支）。它把第 10 轮的 F-173 到 F-177 复核为：174、175、176、177 已修复且变异确认，173 已修复但只做到看得见、计数又可被复位（另立 179、180）；另立 178 到 182，已全部修复（`a07aa24`）。第 11 轮的任务书是 `docs/NIGHT-AUDIT-BRIEF-2026-12-15-R11.md`。第 10 轮已结束（提交 `0d1e4cf` 在审计分支 `audit/2026-12-15-r10`，结论在该分支的 `harness/state/SUMMARY-2026-12-15-r10.md`，findings 173 到 177 在同一分支）。它把第 9 轮的 F-165 到 F-172 复核为已修复（F-166、167、168、169、172 变异确认；F-170 证据不足；F-171 只有静态），另立 173 到 177，已全部修复（`4f137fe`）。第 10 轮的任务书是 `docs/NIGHT-AUDIT-BRIEF-2026-12-15-R10.md`。第 9 轮已结束（提交 `33d052b` 在审计分支 `audit/2026-12-15-r9`，结论在该分支的 `harness/state/SUMMARY-2026-12-15-r9.md`，findings 165 到 172 在同一分支）；它把第 8 轮的 F-159 到 F-164 都复核为「已修复且变异确认」。第 9 轮的任务书是 `docs/NIGHT-AUDIT-BRIEF-2026-12-15-R9.md`。第 8 轮已结束（结论在审计分支 `audit/2026-12-14-r8` 的 `harness/state/SUMMARY-2026-12-14-r8.md`，findings 159 到 164 在同一分支）。第 8 轮的任务书是 `docs/NIGHT-AUDIT-BRIEF-2026-12-14-R8.md`（第 7 轮在 `docs/NIGHT-AUDIT-BRIEF-2026-12-14-R7.md`，第 6 轮在 `docs/NIGHT-AUDIT-BRIEF-2026-12-13-R6.md`，第 5 轮在 `docs/NIGHT-AUDIT-BRIEF-2026-12-13-R5.md`，第 4 轮在 `docs/NIGHT-AUDIT-BRIEF-2026-12-13.md`。协议本身在 `harness/OPERATOR-PROMPT.md`） |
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
