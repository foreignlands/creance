# r29-delta-4ba31ed — 第 12 轮（对象 30ae400/a07aa24）的独立证据

- `mutate29.py`：12 个变异体的精确字面量（n1-n5=F-178、n6-n7=F-181、n8-n10=F-179、
  n11-n12=F-180；n5 是 r17 没有的形状——stop 臂的 busy 子句）。`--check` 只数锚点。
- `run29.sh <variant>`：拷贝本 worktree crates（= 30ae400 代码）到 /tmp/r29-mut，
  应用一个变异，跑点名测试（900s 报警）。`drive29.sh` 全量、`drive29b.sh` 是
  serve 侧重跑（首轮漏拷 ui/src|dist 导致 n1-n7 编译失败，已修）。
- `under-alarm.sh`：perl alarm 包装，防挂死。
- `summarize29.py` → `SUMMARY-r29.txt`：红点/点名对照（结果：12/12 红在点名测试，
  clean 绿 49 过 0 挂）。
- `status-leak-probe.sh` → `evidence/status-leak-r29.log`：F-183 实机探针——隔离
  profile（/tmp/creance-audit-r29，自带空 LIMA_HOME）、release 二进制、只调 GET；
  证 `GET /api/security-check` 无令牌 403 而 `GET /api/status` 无令牌 200 且带
  报告全文（items[].detail 三类样例）。
- `evidence/ci-r29.log`：本 worktree 完整 `sh scripts/ci.sh`，`CI_EXIT=0`。
