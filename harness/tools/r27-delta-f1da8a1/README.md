# r27-delta-f1da8a1 — 第 10 轮夜审的变异重做与探针

- `mutate27.py`：17 个变异规格（m01–m17），每个 old 字面量必须恰好匹配一次，
  否则拒绝动手。`check/apply/restore` 三个子命令。
- `runs27.sh`：clean 与 mutate 两个模式。每个变异：apply → 只跑点名的
  测试（libtest 过滤器）→ restore → `git diff --quiet -- crates` 校验树是
  字节级干净的。restore 的文本校验若拒绝（如 m02 的 `exit 0` 不唯一），
  回退 `git checkout -- crates`。
- `probe15/`、`probe15b/`：FINDING-174 的独立探针。probe15 是普通 bin
  （main 线程直接调 pidfile 公共 API），probe15b 是 libtest 里 1:1 复刻的
  forged-file 测试（可加 settle sleep / ps 延迟 / --nocapture 插桩）。
  两者都以 path-dep 指向本仓库 crates/creance-vm，独立 target 目录，
  `[workspace]` 脱离本工作区。
- `evidence/`：clean 基线（r27-clean-*.out）、逐变异日志（r27-m*.out）、
  probe 输出（probe15-HEAD.out、probe15-m15.out、m15-workspace-5runs.out）、
  汇总（SUMMARY-r27.txt）。

注意：变异会临时改 `crates/`（任务书明令重做变异）；每一步之后树都被
git 校验/恢复为字节级干净。诊断性变异 m15b/m15e/m15f/m15g 只在排查
FINDING-174 时用过，未入库。
