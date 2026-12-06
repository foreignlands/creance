# 高颜值开源前端 UI 项目评审（2026-12-07）

方法：多轮搜索 GitHub/npm 公开数据；npm peer dependency 与修改时间用 `npm view` 实测。creance 当前约束：React **18.3.1**、Vite、运行时依赖只允许 react/react-dom/xterm/noVNC，颜色必须走 token。因此“好看”不能单独决定选型。

## 对比表

| 项目名称 | 设计风格 | 技术栈与接入成本 | 近期活跃度 | 核心缺点 |
|---|---|---|---|---|
| **shadcn/ui** | 极简、Linear/Vercel 风、重留白和层级；适合开发工具 | React + Tailwind + Radix/Base UI；组件代码复制进仓库，可完全定制；但我们需要引入 Tailwind/手工移植 pattern | GitHub 搜索页显示约 130k stars；`shadcn@4.24.1` 2026-12-04 发布 | 不是传统 npm 组件库；需要自己维护复制后的组件；默认审美已被大量 SaaS 使用，容易同质化 |
| **HeroUI**（前 NextUI） | 现代、圆润、玻璃感/渐变，视觉最“精致消费级” | React Aria + Tailwind v4；npm 实测 `@heroui/react@3.2.8` 要求 React >=19、tailwindcss >=4 | npm 修改时间 2026-11-22；GitHub 搜索页显示约 31k stars | React19 + Tailwind v4 双重迁移；默认风格偏营销/消费级，可能与 creance 的“可信工作台”不够克制 |
| **Mantine** | 中性企业工具风，组件密集、信息密度高 | React 组件全家桶；npm 实测 `@mantine/core@9.9.0` 要求 React ^19.2、`@mantine/hooks` | `9.9.0` 2026-12-04 发布；GitHub 搜索页显示约 32k stars | React19 迁移；组件体系庞大，容易把 creance 变成 generic admin；样式所有权弱于 token 自研 |
| **Radix Themes** | 克制、系统中立、Accessibility-first | React 16.8–19 都支持；npm 实测 `@radix-ui/themes@3.3.0` peer 兼容 React18 | npm 修改时间 2026-01-31，明显不如前三者活跃 | 预styled 体系仍会带来依赖和视觉惯性；组件覆盖不如 Mantine；近期维护节奏需警惕 |
| **Base UI + 自有 token** | 无预设视觉，视觉完全由 creance 掌控 | unstyled/headless primitives；npm 实测 `@base-ui-components/react@1.0.0-rc.0` 支持 React 17/18/19 | npm 修改时间 2026-07-15 | 只解决交互/可访问性，不解决美观；仍新增运行时依赖，需要修改现有 ADR 护栏 |
| **Square UI / shadcn 模板集** | 高质量 dashboard 模板，适合借鉴布局密度和视觉层次 | Next.js + shadcn/Tailwind 模板；适合临摹结构，不适合作为依赖 | GitHub 搜索页显示约 6.2k stars | license 标为 Other 且含 Pro 引流；不能直接当组件库；Next.js 模板与 Vite/Tauri 不完全匹配 |
| **Plane/Twenty/Dub 的 UI 包** | Linear/Notion 式生产力工具风 | 开源产品内部设计系统，适合研究信息架构、表格、命令菜单、空态 | 未逐一量化核实 | 不是独立稳定库；抽取成本高，许可证/依赖需逐案审 |

## 客观判断

### 不建议整体引入 Mantine/HeroUI/Radix Themes

原因不是它们不好，而是 creance 已经有明确设计系统方向：

- token 纪律已经入 CI；
- 业务逻辑必须在 Rust，UI 要克制；
- 当前 React 是 18.3.1，Mantine/HeroUI 最新版都要求 React 19；
- 引入整套 styled library 会让界面审美受第三方默认值牵引，也会增加包体与审计面。

### 推荐路线：**shadcn/ui 作为设计语言和组件模式参照，Base UI 作为可选 primitives**

1. 不把 shadcn CLI 生成的整套 Tailwind 体系直接搬进生产。
2. 先临摹它的 density、spacing、command palette、dialog、tabs、empty states，把组件落到我们现有 `ui/src/ui/components/*.css` token 体系。
3. 若发现键盘导航/focus trap/aria 成本过高，再单独评审引入 Base UI；它兼容 React18 且不带视觉风格，比 Mantine/HeroUI 更符合架构。
4. Square UI/Plane/Dub 只作为视觉参考，不作为依赖。

## 三个可给业主看的视觉方向

我会在 demo 里做三种简化方向：

1. **Linear/Plane 极简工作台**：深色侧栏、低饱和、密集信息、强调证据状态。推荐默认。
2. **HeroUI 现代圆润**：圆角更大、玻璃感、柔和渐变。更漂亮但可能不够“安全工具”。
3. **Mantine 企业效率**：高密度表单/表格/按钮，功能清晰但审美普通。

## 最终建议

**不要选“组件库”，选“视觉系统路线”。** creance 的最佳路线是：自有 token + shadcn/Linear 风格参照 + 必要时 Base UI 补交互 primitives。这样既保留差异化审美，也避免为了 React19/Tailwind v4 做一场与产品价值无关的大迁移。
