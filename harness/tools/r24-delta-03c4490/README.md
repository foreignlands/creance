# r24-delta-03c4490 — 第 7 轮夜审（N8 修复批 `fd37b6f`/`084e1ca`/`03c4490`）

- `runs-r7.sh` — 变异台：`REPO=<worktree> sh runs-r7.sh <r7-l1|r7-l3|r7-p1|r7-p2|r7-s1|r7-q1|r7-clean>`，单变异进 /tmp 拷贝、只认点名红；摘要与全量日志在 `evidence/`。
- `fresh-channel.sh` — FRESH 环境的通道+钩子探针（首启 N8 事实 → 种植三钩 → stop+up → 复查 → 清理）；只操作 `/tmp/creance-audit-r7-fresh`。
- `evidence/` — CI 基线（CI_EXIT=0）、变异日志与摘要、FRESH 全链日志（init/setup/up/channel/stop）。
