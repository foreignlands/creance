# 竞品与多 agent 产品评审（2026-12-07）

方法：以 GitHub/官网公开页面为准；GitHub API 当前被 rate-limit，星级不作为硬数据引用。本文只记录已查到的页面事实和可借鉴方向，不编造未核实指标。

## 一句话结论

竞品正在从“启动一个 agent”转向 **持续工作流控制面**：会话恢复、分屏、多账号、移动/消息入口、后台子代理、diff review、插件/MCP 生态。creance 不能照抄大而全控制面；我们的差异化仍应是：

> **多 agent 接入体验 + 本地隔离 runtime + 出口/身份证据链。**

generic orchestration 本身已高度拥挤，Vibe Kanban 甚至宣布 sunsetting；没有安全地基的编排 UI 不是护城河。

## 1. Claude Cage：最近的迭代方向

来源：

- repo：<https://github.com/lee-xeo/claude-cage>
- releases：<https://github.com/lee-xeo/claude-cage/releases>

截至检索，最新公开修复版为 **v0.2.5（2026-12-03/04 修复包）**。公开 release note 显示方向包括：

- 终端/工作台连续性：重开工作台恢复上次分屏布局；终端可重命名；项目图标/颜色。
- 账号体验：多账号同时登录时验证码路由到当前账号终端；Claude Desktop 原地更新并恢复窗口。
- 主机模式：优先使用主机工具执行本机命令，同时保留客机 Bash；可记住内置命令/文件工具授权。
- 网络诊断：切换网络后预热首次建连较慢的代理节点；区分中转连接与最终出口；浏览器连接中断区分 SSH 认证/配置/传输故障。
- 多实例与远程：多实例浏览器画面走各自连接；支持向 Linux ARM64 服务器安装 Cage。
- 插件市场：README 描述插件 = MCP + 扩展，用于给 Claude 能力和定制工作台。
- 移动端/消息接续：README 描述手机接续电脑任务。

### 可吸收

1. **会话连续性**：终端布局/会话恢复是工作台真实价值，比更多设置卡重要。
2. **故障分型**：网络/SSH/传输/配置分开呈现，避免“失败”一锅端。这与我们结构化 `/api/check` 方向一致。
3. **插件=MCP+UI 扩展**：可作为远期生态接口，但必须先有审批/证据模型。
4. **原地升级恢复窗口**：发布工程应考虑状态恢复，不只是二进制替换。

### 不应照抄

- “主机模式”扩大宿主权能，和 creance 的最小宿主暴露原则冲突。若做，只能是显式审批、单次授权、可审计的宿主能力，而不是默认模式。
- 多机/云部署业主明确暂缓。
- Cage 是 Claude 特化；creance 已定位为多 agent 通用工作台。

## 2. Orca（stablyai/orca）

来源：<https://github.com/stablyai/orca>、<https://github.com/stablyai/orca/releases>

公开 README/Release 显示方向：

- “run a fleet of bots with your own subscription”，支持 Claude Code、Codex、Grok、Agy 等。
- Slack/Linear/GitHub 发起任务，返回 PR；本地、远程 runtime、移动端。
- Chat UI 与 raw CLI 双形态，对话可在两者间迁移。
- agent 可拆分任务、启动 worker agents，在各自 workspace 工作。
- diff review、逐行评论、反馈回 agent。
- 近期 release 提到 multi-repo source control view、WSL 2.0、rounded tabs、image annotation、自动账号切换、Gemini/Antigravity 等支持。

### 可吸收

- **Chat 与 Terminal 双形态**很有价值：CLI 保真，Chat 负责任务语义和状态；不要二选一。
- **review loop**（diff + line comment + feedback）是 coding agent 工作台核心，不只是终端外壳。
- 账号切换/多账号命名是强需求，但 creance 必须绑定 persona/出口证据，不只是进程级切换。

### 不适用

- Slack/mobile/remote runtime 是控制面/云服务方向，本轮不做。
- fleet/bot 的大规模编排会把产品拉向 Devin/Orchestrator，而不是“本地安全工作台”。

## 3. Cherry Studio

来源：<https://github.com/CherryHQ/cherry-studio>、<https://github.com/CherryHQ/cherry-studio/releases>

公开 README/Release 显示方向：

- Windows/macOS/Linux AI workstation：多模型、agents、knowledge base、图像、自动化。
- Agent 有 instructions、workspace、model、tool permissions。
- Skills、MCP servers、scheduled tasks、messaging channels。
- v2.2.x 增加 local agents beta：接入本地 Claude Code、Codex、ACP-compatible agents，带 permissions、session controls、usage reporting。
- 支持导入 Claude Code/Codex/OpenCode 历史；统一桌面构建；mobile 版本。

### 可吸收

- **Agent Services 注册/权限/会话控制**模型：creance 的 registry 不应只是“命令+图标”，还要有 capabilities、permissions、session lifecycle。
- **ACP-compatible agent** 是重要标准化趋势；应评估作为 cli/desktop/web 之外的第四类接入协议。
- 历史导入/会话迁移是真实用户痛点。

### 不适用

- 多模型聊天、knowledge base、图像生成不是 creance 的核心战场；不要做全能 AI 客户端。
- Cherry Studio 的广度和插件生态很大，但安全边界弱于我们的 runtime 目标。

## 4. Kiro Crew / kiro-cli

来源：

- <https://github.com/kirodotdev/kirocrew/>
- <https://kiro.dev/blog/introducing-kiro-crew/>
- <https://kiro.dev/docs/crew/installation/>

公开资料显示：

- Kiro Crew 是本地持久 workspace/自主 agent layer，底层默认通过 kiro-cli 的 KAS v3 engine，走 Agent Client Protocol（ACP）。
- 功能包括 persistent memory、scheduled jobs、background subagents、self-learning、多 session orchestration。
- 入口包括 web dashboard、terminal、Slack/Discord/Telegram 等 messaging channels。
- Delegation 可把并行研究/实现交给 isolated subagents，再汇总到 parent conversation。

### 可吸收

- **ACP 应列入 creance agent 接入协议评估**：比每家 CLI 的终端适配更可持续。
- **persistent workspace + background jobs + delegation** 是多智能体产品共同方向；creance 可先做单机、单环境、可审计版本。
- kiro cli 应进入 agent registry，但优先级低于已验证 Linux 可用的开源 CLI。

### 不适用

- self-learning / memory 是数据和隐私边界重灾区，不应默认开启。
- 多机、云、消息网关本轮不做。

## 5. Vibe Kanban / Conductor / Crystal 类编排器

来源：<https://github.com/BloopAI/vibe-kanban/tree/main>、<https://vibekanban.com/>

Vibe Kanban 页面明确写着 **“Vibe Kanban is sunsetting”**。其核心设计仍是重要参照：

- kanban issue 计划；
- 每个 workspace 一个 branch、terminal、dev server；
- diff review/inline comments；
- 内置 browser/devtools/device emulation；
- 支持 10+ coding agents；
- PR 创建与合并。

这验证了三点：

1. 多 agent 编排器需求真实存在；
2. 这块竞争极拥挤，且商业持续性不稳定；
3. 只做“worktree + terminal + diff”不是护城河。

creance 可吸收：

- 每个 agent workspace 的生命周期模型；
- review-first UX；
- dev server/browser preview 与 agent 会话并列。

不应吸收：

- 大而全 issue tracker/团队协作/云服务。

## 6. 对 creance 产品路线的具体影响

### 近期应做

1. **agent registry 升级为 capability registry**：
   `cli/desktop/web/acp` 四类；每类声明 install/check/launch/session/permissions。
2. **接入协议预留 ACP**：kiro/ACP-compatible agents 是未来标准化方向。
3. **工作台优先做会话连续性**：恢复终端布局、agent 会话状态、失败原因分型。
4. **diff/review loop 做轻量版**：不必一开始做完整 Git 工作台，但至少显示 agent 修改摘要和命令输出证据。
5. **网络错误分型**借鉴 Cage：中转连接、最终出口、SSH/传输、配置错误分开。

### 中期可做

- ACP adapter 或 ACP gateway，跑在 guest 内但受宿主审批约束。
- 单机后台 subagent/并行任务队列；每个 subagent 绑定独立 workspace/persona/出口，不做云。
- 插件=MCP+UI 扩展，但宿主能力调用必须走审批与审计。

### 明确不跟进

- 全能模型聚合聊天客户端；
- 云控制面/多机管理；
- 默认主机模式；
- 黑盒 self-learning memory。
