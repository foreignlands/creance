# r28-delta-748dba2 — 第 11 轮（2026-12-15 上午）对 `4f137fe`（F-173..F-177 修复）的独立变异重做

- `mutate28.py`：9 个变体（k1/s1/s4/s5/g1/g2/r1/r2/f1，各覆盖 F-174/173/177/175/176
  的一条），精确字面量、必须恰好命中一次；`--check` 只数锚点。
- `run28.sh`：在 `/tmp/r28-ws`（`git archive 4ba31ed` 的干净树）逐个应用→touch 防
  同秒 mtime 缓存→跑点名测试→从 `4ba31ed` 恢复文件。clean 控制先跑一轮全绿。
- `evidence/`：mut-clean.out（首轮；含 F-182 的 ENOTEMPTY 假红实况）、mut-clean2.out
  （重跑，绿，exit=0）、mut-<v>.out（9 个变体，各红在点名测试，exit=101）、
  run28-driver.log、ci-r28.log（本 worktree 完整 `sh scripts/ci.sh`，CI_EXIT=0）、
  baseline-workspace-test.log（workspace 测试；EXIT=0 取的是 tail 的返回值，作废，
  以 ci-r28.log 为准）。
- 用法：`git archive 4ba31ed | tar -x -C /tmp/r28-ws` 后 `sh run28.sh`（工具链见
  OPERATOR-PROMPT；脚本内已写死本仓库路径）。
