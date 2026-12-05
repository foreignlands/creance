# Stage-0 首启与 serve 评审收口（2026-12-05）

范围：本会话依据 `060a831` 之后的首启/serve/API 遗留清单逐项复核；未使用子会话或子代理。平台为 Linux x86_64；macOS cfg 门控代码未在本机编译验证。

## 已确认并修复的问题

| 问题 | 证据 | 处置 |
|---|---|---|
| 核心 readiness 永远 timeout | scratch profile 手工启动 mihomo 后，控制 socket `/configs`、`/proxies/PROXY`、`/rules` 均可答；失败原因是 `honest_routing` 仍按“只有一条 MATCH”判定，而生成配置已有两条遥测 REJECT | 生成端与判定端共用 `TELEMETRY_KEYWORDS`；严格接受“两条 REJECT + 最终 MATCH,PROXY”，插入/重排/翻转均判离 |
| `running_instance` 名不副实 | 原实现只拼接实例名并恒返回 `Ok`，导致 `/api/check` 在环境不存在时也尝试开闸 | 改为真实 `instance_running` 判定；无 live marker 时返回“环境未运行” |
| 节点选择不等于联网验证 | 首启原只调用 `/api/proxy/select`，无法证明核心、出口观测、绑定或开闸成功 | `/api/network-verify` 串联 close/select/start/observe/bind/open；工作台节点选择也改走该事务 |
| 出口绑定可假成功 | `bind_missing` 对大陆或缺证据地点静默不绑定，但调用者仍返回成功 | 绑定后用 `exit_policy.evaluate` 复核，非 Passed 即失败 |
| 出口证据观测完即弃 | 状态机无法展示“最近验证到哪里” | 成功观测写入私有 `state/exit-evidence.json`；`/api/status.exit` 与 legacy 状态卡展示 |
| 坏配置误入首启循环 | `configured=false` 与“尚未初始化”无法区分 | `/api/status.config_error` + 修复屏；`/api/config-reset` 先备份损坏文件再写默认配置，并清除旧出口证据 |
| up `run_id` 跨 serve 重启复用 | 原 counter 每个进程从 1 开始，stale 页面可能错配历史事件 | run_id 加入进程启动 nonce，仍保持 JS number 可精确表示 |

## 本机验证

- scratch profile 负路径实机请求 `/api/network-verify`：修复前为“代理核心启动超时”；修复后核心 readiness 通过并进入出口观测，假节点按预期失败为“联网验证失败：出口观测失败……请求不会改为直连”。
- scratch `/api/status`：节点选择后 `core_running=true`、`applied=true`、gate closed；停止核心后无 scratch mihomo 残留。
- 单元测试覆盖：config-reset 备份/恢复、exit evidence roundtrip、出口政策拒绝大陆/未绑定观测、空节点不变更状态、无 live marker 不开闸、rules 判定接受真实三规则并拒绝翻转/插入/旧形状。

## 仍未闭环（按计划保留）

- 无真实订阅/节点秘密，本机不能证明 network-verify 正路径端到端成功；需要业主在 macOS 用真实订阅验证。
- setup 仍是同步长请求，不是跨重入可恢复的异步任务；progress 是粗粒度阶段。
- up/setup/stop 的跨进程互斥仍不完整；run_id 只解决事件错配，不是全局锁。
- `/api/check` 仍是命令式薄封装，无结构化分阶段结果。
- 统一 `ui/src/api/client.ts` 尚未抽取。
- 安全检查结果持久化、完整 `vm_state` 枚举、显式出口 drift 布尔仍缺。
- `docs/design` 体积膨胀未治理。
