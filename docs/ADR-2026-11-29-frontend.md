# ADR：前端技术选型（阶段 0，待业主确认）

2026-11-29 · 状态：**提议中** · 约束来源：PRODUCT-PROMPT-0.10 §5 阶段 0、§7.2

## 约束（硬）

1. `serve` 同源直出；无 CDN、无远程资源、无远程字体。
2. 离线可构建——终端用户只需源码 + Rust 工具链（构建产物提交入库）。
3. 不引入重型依赖链（供应链面即攻击面，THREAT-MODEL A 类）。
4. 编译期内嵌进 `creance` 二进制，`build.rs` 生成路由表，不加新依赖。
5. xterm.js 单轨（打包或 vendor 二选一）。
6. Tauri 窗口与 `creance serve` 浏览器模式同一套产物。

## 决策一览

| 项 | 选择 | 备选（否决理由） |
|---|---|---|
| 构建器 | **Vite 5** | esbuild 裸用（缺资产管线）；webpack（重） |
| 语言 | **TypeScript strict** | — |
| 框架 | **React 18（仅核心两包）** | 见下 |
| 状态管理 | **手写 store + `useSyncExternalStore`** | redux/zustand（为这点状态引依赖不值） |
| 样式 | **CSS custom properties token + 每组件 .css** | Tailwind（工具链重+类噪音）；UI 库（主题战+供应链） |
| 测试 | **vitest（单测）+ CDP 驱动（旅程，已建）** | playwright（重，CDP 已验证够用） |
| xterm.js | **npm 打包入产物**（单轨，弃 vendor 路由） | 继续 vendor（版本漂移无锁） |
| 产物嵌入 | `build.rs` 扫 `ui/dist` 生成 `include_bytes!` 路由表 | — |

## 框架决策的论证

候选：React / Vue / Svelte / Solid / 无框架 vanilla。

- **无框架**：现状就是 vanilla（workbench.html），它已经证明了代价——状态同步靠
  `innerHTML` 全量重绘、终端单例全局变量、无组件边界。壳的复杂度（页签×独立 WS、
  抽屉、状态机驱动盾牌）会逼我们手写一个更差的框架。否决。
- **Svelte/Solid**：产物最小，但本项目的施工者是轮换的 AI 会话——训练语料里
  React 代码的量和质显著高于两者，生成质量即维护质量。否决（不是技术劣势，
  是施工适配性）。
- **Vue**：居中，无决定性理由选它。否决。
- **React**：核心供应链只有 `react` + `react-dom`（+dev 的 `scheduler`），
  与「不引重型依赖链」兼容——重的是生态不是核心，纪律上**只许用核心两包**，
  路由/状态/数据层全部手写（这个 app 不需要客户端路由：单窗口页签壳）。
  AI 生成质量最稳，业主竞品（cc-switch、Antigravity-Manager）同栈可参照。

**风险申报**：若业主否决 React 改选他者，阶段 0 损失有限——管线主体
（Vite 配置、build.rs 嵌入、serve 路由、legacy 迁移）与框架无关，
框架仅触及 `ui/src/` 内的组件层。

## 管线架构

```
ui/                     前端工程（仓库内）
  package.json          react+react-dom+vite+typescript+xterm 及 devDeps，全部钉死
  src/                  TS 源码（阶段 0：legacy 迁移壳 + 最小 React 验证组件）
  vendor-legacy/        现有 workbench.html 拆解迁移的过渡形态
  dist/                 构建产物【提交入库】（预焙决策）
crates/creance/build.rs 扫 ui/dist → 生成 assets.rs（路径→bytes+mime 路由表）
serve.rs                / 与 /assets/* 走嵌入路由表；无磁盘点击时零 fs 依赖
```

- **xterm 单轨**：npm 依赖进 bundle；`/static/xterm*` vendor 路由删除，
  旧 vendor 文件删除——单轨。官方 addon 属于同一 xterm 轨；WebGL addon
  按需动态分包，不作为首屏静态成本。
- **dev 体验**：`cd ui && npm run dev` 仅开发者需要；`cargo build` 不需要 node
  （dist 已入库）。CI 加一道「dist 新鲜度」校验（`npm ci && npm run build` 后
  `git diff --exit-code ui/dist`），防产物腐坏——但仓库目前无 CI 配置，
  此校验先落 `scripts/check-ui-dist.sh` 供本地与夜审使用。
- **向后兼容**：`/api/*` 路由零变动；legacy workbench 的 fetch 路径不变。

## 离线构建的诚实边界

「离线可构建」精确含义：终端用户 `cargo build` 离线可行（dist 入库）。
**开发者**改前端需要 npm install（联网一次，lockfile 钉死）。
这与预焙决策一致；若业主要求开发也全离线，唯一路径是 vendor 全部
node_modules（数百 MB，否决）。

## 阶段 0 实施范围（诚实声明）

管线搭建 + **legacy workbench 原样迁移**进管线（不重写——壳重写是阶段 1）。
React 用一个小组件证明通路（状态栏读取 `/api/status` 渲染真实字段），
不为阶段 0 验收造假进度。
