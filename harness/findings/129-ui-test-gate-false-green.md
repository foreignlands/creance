# FINDING-129: UI 测试门禁假绿：`ui/node_modules` 缺席时 CI 跳过 vitest；一旦真实安装，token-discipline 在当前 HEAD 立即失败 11 处

- **编号**: 129
- **严重度**: S5（质量：CI/测试门禁失真，不直接运行时可达）
- **攻击面**: A10/测试管线
- **发现时间**: 2026-11-29T16:10:00Z
- **发现者会话**: night-audit-2026-11-29/T4
- **状态**: 待修复

## 复现（必须）

```sh
sh scripts/ci.sh 2>&1 | sed -n '/== ui tests ==/,+3p'
# 在含 node 的 /tmp 副本中：
# cd ui && npm ci && npm test
```

本机基线 `sh scripts/ci.sh` RC=0，但输出为 `node or ui/node_modules unavailable — ui tests skipped`；在 `/tmp` 副本执行 `npm ci && npm test` 后 vitest 真实运行，结果 1 failed/1 passed：token-discipline 列出 `design-mock/mock.css` 与 10 个 `ui/components/*.css` 的 `white` 字面量，共 11 处。npm audit 另报 5 个依赖漏洞（2 moderate、1 high、2 critical，未逐条核实可达性）。

- **期望**: 设计闸门 a77067c 所要求的 UI 单测在 CI 中要么真实通过，要么让 CI 红/明确不可声称覆盖。
- **实际**: CI 绿不代表 UI 测试通过；当前 HEAD 的真实 UI 测试是红的。

## 根因猜测

`scripts/ci.sh` 用 `[ -d ui/node_modules ]` 作为可选条件；仓库不提交 node_modules，干净 checkout 默认跳过。token 扫描白名单只排除 `legacy`，未排除 `design-mock`，同时新组件 CSS 大量使用 `white`。

## 未验证想法

npm audit 的 5 个漏洞是否影响构建时/运行时未分析；不作为独立安全结论。

## 建议修复方向（供第二天的人参考，非结论）

CI 环境显式 `npm ci` 或在缺失依赖时失败；修正 token 扫描范围/组件 token 用法，使测试真实变绿后再谈门禁。审计文档中所有“CI 绿”应标注是否含 UI 测试。
