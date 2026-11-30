# FINDING-139: 流程门禁仍未修：`tsc --noEmit` 红且不在 build/test/CI；干净 checkout 的 `scripts/ci.sh` 继续静默跳过 UI 测试并打印 OK；dist 新鲜度检查脚本未接入

- **编号**: 139
- **严重度**: S5（质量/门禁：不直接运行时可达，但"CI 绿"继续不代表 UI/类型/产物正确）
- **攻击面**: A10/测试管线
- **发现时间**: 2026-11-30T00:55:00Z
- **发现者会话**: night-audit-2026-11-30-round2
- **状态**: 待修复（F-129 的 vitest 假绿部分已修：当前真实 vitest **绿**）

## 复现（必须）

```sh
cd creance-audit/harness/tools/r19-process-gates
sh check.sh /tmp/creance-r2 evidence/evidence-process-gates.txt
cat evidence/evidence-process-gates.txt
```

实测（ecea357）：

```
npm test            rc=0  (15 passed)                       ← F-129 的 11 处 token 扫描红已修（正则误报修复）
npx tsc --noEmit    rc=2  (9 errors)                       ← 不在 package.json build、不在 ci.sh、不在 test
  src/desktop.ts(4,17): TS7016 找不到 @novnc/novnc/lib/rfb.js 声明      ← layer 2 新引入
  src/design-mock/shell.tsx(86,33): TS2322
  ... node:fs/node:path 无 @types/node 等 7 条
npm run build       rc=0
ui/dist             FRESH (rebuild byte-identical)
ui_assets.rs        FRESH
scripts/check-ui-dist.sh 存在但 ci.sh 从不调用     ← check-ui-dist 字符串在 ci.sh 出现 0 次
clean checkout (node 有、node_modules 无):
  "node or ui/node_modules unavailable — ui tests skipped ..."
  "ci.sh would continue and print OK"              ← scripts/ci.sh:35-39 逻辑未变
```

- **期望**: 类型检查进入 build/CI 并在当前 HEAD 绿；干净 checkout 要么 `npm ci` 后真跑测试，要么显式失败；提交的 `ui/dist`/`ui_assets.rs` 由 CI 校验新鲜度。
- **实际**: `scripts/ci.sh` 与 `5d9b129` 逐字节相同（本轮 diff 为空），`ui/node_modules` 不在仓库，所以任何干净环境（GitHub runner、新 worktree、夜审）都会跳过 UI 测试继续到 `echo OK`；`tsc --noEmit` 从未被任何脚本调用，当前 9 条 error（含 layer-2 新增的 @novnc 无类型声明）；`scripts/check-ui-dist.sh`（上一轮就存在）没有被 ci.sh 引用，虽然本轮实测产物确实是新鲜的。`cargo fmt --check`、`cargo test --test workbench`、serve 单测、`creance-gate` 24 测试在 pinned 树上均绿。

## 根因猜测

交接文档已记录"ci.sh 在 node 缺失时跳过并报成功"和"tsc/CI 未修"，主会话本轮只修了 token 扫描误报，没有动流程文件（本轮 26 个变更文件里无 scripts/、无 package.json typecheck）。类型错误里 @novnc 声明缺失是 layer-2 直接引入的。

## 未验证想法

完整 `sh scripts/ci.sh`（含 clippy/doc/release build/MSRV）本轮未跑，因此"CI 全绿"仍不能断言；pinned 树上只跑了 fmt + 相关测试 + UI 测试/构建。

## 建议修复方向（供第二天的人参考，非结论）

ci.sh：node/node_modules 缺失时 FAIL（或显式 `npm ci`），并调用 `scripts/check-ui-dist.sh`；package.json 加 `"typecheck": "tsc --noEmit"` 并进 CI；为 `@novnc/novnc` 加 `declare module` 或 @types；给 tests 加 `@types/node`/tsconfig 分 project（避免 test 文件污染 src 类型）。把 F-129 的"真实 vitest 红"状态改为已修复（误报根因是 `\bwhite\b` 匹配 `white-space`）。
