# r30-delta-6cea56c — 第 13 轮（2026-12-15）审计对象 `6cea56c` 的工具与证据

- `mutate30.py` / `runs30.sh` — 独立变异（干净 `git archive 6cea56c` 工作区）。
  变体：m1/m2/m4/m9/m11（主会话 r19 的 l1/l2/l4/l9/l11 原字面量重做）、
  s1（run_stop 去掉 catch_unwind）、s2（stop 臂问成 Check）、s3（盲区探针：
  挂接应答丢 run_id，**预期存活**——结果即 F-184）。结果 `r30-<v>.out`：
  clean 与 7 个变体红在点名测试、s3 存活 52/52。
- `probe30.py` / `probe30.sh` / `probe30-17931.log` — 实机 GET-only 探针
  （自己构建的 `6cea56c` debug 二进制、隔离 profile、端口 17931，结束杀进程
  删目录）。A 段：免令牌 status 只带 brief（0/3 标记、item keys = id,layer,
  outcome）、报告端点 403/200、events 无报告文字、GET / 的 meta 令牌两步读
  成立（D12）。B 段：带令牌 `/api/stop` 在空 profile 上真跑命令 → 409 +
  事件 (stop, ok=false, run_id 有)；无令牌 stop 403。
- `pty-fd-probe/main.rs` — pty 子进程描述符观测（path-dep 到干净树）：
  子进程持 3 个从端描述符 → F-186。
- 工作区与构建产物在 `/tmp/creance-audit-r13/`（ws30、target30、fdprobe），
  用完未清（下次构建可复用）；探针的 profile 目录已删。
