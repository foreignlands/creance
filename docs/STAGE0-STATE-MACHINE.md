# 就绪状态机设计（阶段 0 产出）

2026-11-29 · 依据 4.3 规格 + 实机复现事实（UI-AUDIT-2026-11-29.md）细化。
规则二的落实：每个指示标注**现有后端字段**或**需新增字段**。

## 状态枚举

```
未配置 ─▶ 前置检查 ─▶ 创建中(x/y) ─▶ 已停止 ─▶ 启动中 ─▶ 联网验证中 ─▶ 🟢 就绪
                                       │           │          │
                                       │           │          ▼
                                       │           │       🟡 降级
                                       │           ▼          │
                                       └──────────  🔴 故障 ◀─┘
```

实机发现必须建进模型的两个中间态：
- **开闸中**：wire 建立需 20-40 秒（daemon tick 节流，实机测量）——「已开闸」
  与「开闸中」不分开，用户会在开闸后立刻判读为故障。
- **核心离线**与**环境停止**是两个独立维度：`c up` 不重启核心而 `c stop` 停核心
  （走查新发现），「VM 运行 + 核心死」是真实存在且必须可表达的组合。

## 状态定义与数据来源

| 状态 | 进入条件 | 数据来源（现有/需新增） |
|---|---|---|
| 未配置 | `config.json` 不存在或无可达节点 | 现有：`config::load` 错误 + store.nodes==0（`/api/status` 已暴露 nodes/sources） |
| 前置检查 | 向导第 1 屏 | ✅ `/api/doctor` 已暴露结构化 `{status,name,detail}[]`；创建前阻塞 fail 项 |
| 接入代理 | 向导第 2 屏 | ✅ `/api/nodes` + `selected` + import/select + `/api/network-verify` 已接入向导；最近成功观测证据已持久化并在 legacy 状态卡展示 |
| 创建中 | setup 进行中 | ✅ `/api/setup-progress` 暴露粗粒度阶段（镜像下载/建盘/收尾）；setup 仍非异步任务，跨重续跑与 provision 内细粒度进度仍需新增 |
| 已停止 | 实例存在但未运行 | 部分现有：`/api/status.vm_running` 布尔；完整 `vm_state` 枚举仍需新增 |
| 启动中 | up 进行中 | ✅ `/api/status.up_in_flight` + `/api/up` 返回 `run_id` + `/api/events[].run_id`；run_id 已带进程 nonce，不再跨 serve 重启复用；CLI 并发/跨进程互斥仍需新增。当前 stop/setup 在启动在途时返回 409，避免把半途环境撕开，后续需要真正的取消/超时语义 |
| 联网验证中 | 核心启动→出口观测→开闸的序列 | 现有：`core_running`（已有）；需新增：开闸状态 |
| 🟢 就绪 | 环境运行 + 闸开 + 出口证据在有效期 + 安全检查通过 | 见下方字段表 |
| 🟡 降级 | 就绪但有一项以上警告 | 警告列表（下表） |
| 🔴 故障 | 环境停止/启动失败/出口异常断网 | 原因字段 + 推荐动作 |

## 状态栏指示的数据来源（规则二逐条）

| 指示 | 后端依据 | 现状 |
|---|---|---|
| 闸状态（允许联网/断开/开闸中） | gate daemon 控制 socket 的 status 动作（控制桥已暴露 status）；lease 剩余在 daemon 内存 | ✅ `/api/status` 已暴露 `gate: {state, lease_remaining_s, opened_at}`（另带 reason/epoch/open_for_s/max_open_s/counts） |
| 出口 IP/国别 | 最近一次 `observe_full` 证据 | ✅ 证据持久化到 `state/exit-evidence.json`，`/api/status.exit: {ip,country,observed_at,corroborated}`；legacy 状态卡已展示 |
| 出口是否漂移 | 证据与 exit-bind 锚定的比较 | 部分现有：`/api/status.exit_bind` 已暴露 `{mode,scope,ip,country_code}`；显式 drift 布尔/原因字段仍需新增 |
| VM 运行态 | `limactl list` / qemu 进程 | ✅ `/api/status.vm_state: missing/stopped/running`（另保留 `vm_running` 布尔） |
| 核心运行态 | `service::running` | ✅ 现有：`core_running` |
| 节点已选/已应用 | store + applied | ✅ 现有：`selected/applied/route` |
| 安全检查 | 最近一次 escape-test 结果与时间 | ✅ escape-test 结果持久化到私有 `state/security-check.json`，`/api/status.security: {passed,total,contained,escaped,not_enforced,ran_at,items[]}`；缺失表示从未运行或 setup 已作废旧结果，不表示干净 |
| 身份 | config timezone/locale + guest hostname | ✅ 部分现有：`timezone/locale`；hostname 需新增 |

## 迁移的触发源

| 迁移 | 触发 |
|---|---|
| 就绪 → 降级 | 安全检查过期/未跑；出口证据过期；闸 lease 将尽（续租修复前的诚实话术） |
| 就绪/降级 → 故障 | 闸关闭（租期到期/异常熔断）；核心偏离配置；VM 异常停止 |
| 故障 → 恢复中 | 用户点了唯一推荐动作（重启核心/重新开闸/重建环境） |
| 任何 → 故障 | 出口证据跳变到大陆/锚定外地区（自动断网是既有行为，界面只需如实反映） |

## 阻塞项 1 对状态机的直接影响

租期 90 秒无续租意味着**「就绪」状态最长存活 90 秒**——状态机的第一优先修复
不修好，盾牌永远绿不起来。续租实现后，「闸 lease 剩余」不作为状态栏主指示，
但仍必须由 `/api/status` 暴露给盾牌详情与诊断；状态栏主文案替换为
「持续取证中」的隐式健康。

首启完成判定只允许一个事实源：`/api/status.onboarding_complete`（可加载配置 +
完成过一次完整 up 的 readiness marker + 当前实例仍存在）。前端不得再自行拼接
`configured/environment_ready`；否则坏配置或重建后的旧 marker 会把用户导回错误界面。
