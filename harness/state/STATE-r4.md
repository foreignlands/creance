# STATE — 2026-12-13T09:05Z（r4 夜审中段快照 · A/B 主体已完成）

## 已覆盖（任务书条目 + 一句话结论）

- **基线**：本 worktree（`audit/2026-12-13` @ 997d6df，代码 = 7cd94f5）`sh scripts/ci.sh`
  完整跑通 **CI_EXIT=0**（rust 278 项、ui gates + check-ui-dist fresh、app lock、release）。
- **A1 F-135**：未变——serve.rs:264/291/320 仍 `!=` 非常量时间（gate 侧反而有 constant_time_eq，
  serve 无）。残留成立，无新暴露。
- **A2 F-136**：未变——serve.rs:241-247 body（≤1MiB）先读后过 POST 门（:260）；实机复现
  64 条半开连接占满槽位，第 65 条合法请求 `503 Busy`（evidence/live-serve-smoke.txt 所在轮
  的独立运行，见 F-136 复核段）。
- **A3 F-130**：托盘 quit 仍 `app.exit(0)` 无清理（main.rs:218）；`CREANCE_WEB_URL`（:146）与
  `CREANCE_AUTOCLICK`（:179）仍在生产二进制；PATH `unsafe set_var`（:108）；IPC external
  窗口 + 空 capabilities 未变。新增：app.lock 单实例（fail-open：锁文件打不开则 None 继续，
  main.rs:120-133）；control-stdio vsock ProxyCommand 模式在锁之前分流（:83-96，正确）。
- **A4 F-124/125/127（22101b3 租期重做）**：修复主体真实（hard cap OPEN_MAX=30min、
  streak≥2 才续约、close_with 清证据、recorded 快照判词、101s/5min 浸泡测试存在）。
  变异矩阵重做结果：**mu2/mu4 被抓红，mu1/mu3/mu4b/mu5 四枚全绿漏网** → F-143；
  **epoch 重入生产洞（探针红：旧代际 DE 样本判死新代际 JP 授权）** → F-142。
  **5 分钟浸泡：绿**（clean 副本，306.15s 全程 Open，SOAK_EXIT=0，evidence/soak5.txt）；
  101s 浸泡 CI + clean 副本两轮均绿。
- **A5 F-137**：`/tmp/creance-j1-1213/evidence/` 在本轮审查时点为**空目录**，主会话首启验证
  尚未产出 j1-desktop-* 证据 → 「真实 Xvnc + RFB 首帧 + noVNC 已连接」**无法判词，维持未验证**。
- **B1 gate 提交**：22101b3（租期，见上）、4c1a38b（wire readiness = .wire-synced 标记 +
  pidfile 活性 + PORT 期望串，可被同 uid 伪造但 wire 是 display-only 不作授权输入，mod.rs:139-143
  注释如实）、af9f648（首轮 tick 即推送 gate_sync_ticks=19 起步，行为合理）、cf41bd5
  （endpoint 改派后 daemon 重建：record.proxy_port 不匹配 → close+删 record+清隧道+重 spawn，
  F-028 run_id 交接防割wire）。
- **B2 serve 首启端点**：静态 + 实机 14/14 PASS（fresh scratch profile）：攻击 Host GET / 403
  无令牌；回环 GET / 出 48hex meta；攻击 Origin+盗来令牌 403；无令牌 POST 403；带令牌 init
  200 幂等；setup-progress idle；events 环无令牌泄露（环内容仅 action/ok/error/run_id，
  fetch 错误串不含 userinfo）；config-reset 备份 0600（实测 stat）；WS term 无令牌不 101；
  serve-token-<port> 0600；死端口陈旧令牌文件被启动清理；异端口令牌 403。生命周期锁跨进程
  实证（外部持 flock → CLI stop 报「另一个 creance 进程」）；serve 内 stop vs up 的窗口由
  命令层 flock 兜底（后到者 409）。setup/up 的执行路径未跑（会创建真 VM），门禁形态与 init 同门。
- **B3 runtime**：macOS `runtime-mode none` fail-fast（vm.rs:666-670 拒绝 + CLI 测试
  `runtime_mode_none_is_rejected_on_macos` 在本轮 CI 绿）；boot contract 绑定 live qemu
  pid+start token（runtime.rs:235-243）；vsockctl/stdio_bridge Linux-only 静态审（连接 5s
  上限、fd 所有权干净）——**未实机验证**（无 Linux）。
- **B4 provision gen2/3**：sshwire 系统 unit 非 root 运行（User={username}+NoNewPrivileges，
  ConditionPathExists=/dev/vsock）；needrestart override 双花括号经 format! 渲染正确；
  resolved 全局 drop-in（DNS=1.1.1.1+~.）guest 内合理；chrome_sandbox chown root:root +
  chmod 4755 在 && 链内、zip 供给链 sha256 钉值——顺序与属主正确，失败路径整体回滚（rm -rf）
  不留无主 setuid。**未实机验证**（Linux 供给路径）。
- **B5 端口改派 d939b64**：relocate 只换自己的端口（bind 探测→绑 0 拿新口），不碰未知监听；
  跨文件写半截失败方向 fail-closed（keychain 已写/store 未写 → applied 比对失配 → 闸保持关，
  注释如实；start_managed 次轮自愈）；cf41bd5 daemon 重建衔接（daemon.rs:40-70）。
- **B6 终端背压 e48ada9**：ACK 解析限 `{"creance":"output-ack","bytes":u64}`；acknowledge
  saturating_sub 无负溢出；超发 ACK 只能解除应用层节流，宿主内存由 WS TCP 背压+8KiB 泵缓冲
  界住；Text/Binary 通道分离防混淆。desktop.rs 无信用协议但两侧都是阻塞写（管道/socket 缓冲
  界内存）；WS 帧上限 1MiB（ws.rs:104）。均自伤面，无新洞。
- **B7 逃逸探针白名单 01bb083**：放行条件=精确文件名 `serve-token-<u16>` + check_private_file
  （0600/普通文件）+ 内容 trim 后恰 48 hex；lookalike/加料/0644 三个负例有测试（escape.rs:1075-1110）。
  guest 侧洗白需 guest 可写路径进扫描域（默认 environment_dir 在 profile 外）+ 挂载尊重 chmod
  0600 —— 后者**未实机验证**。
- **B8 界面管线**：check-ui-dist 双向（npm build 后 git porcelain 必须 0 脏）本轮 CI 实跑通过；
  CSP 分支按 root asset 同源选择（TOCTOU 注释如实）；token 只进 meta + sessionStorage 无令牌。

## 进行中（无——本轮收口）

## 下一步（按序 3 条）

1. 收 5 分钟浸泡结果；若绿则 A4 完全收口。
2. ~~写 SUMMARY~~ 已完成：`SUMMARY-2026-12-13-r4.md`（三档判词/清单/残留/未验证/清理）。
3. 清理 scratch、提交 harness/（audit(r4): 前缀，不 push）。

## 关键记忆（≤10 条）

1. F-142 洞的机制：close_with 在 epoch+=1 **之后**覆写 ev.epoch=新值；result 不携带代际，
   异步 spawner 迟写即可冒充新代际（core.rs:18/:554/:456-461）。
2. cargo test 的位置过滤器是**子串**不是正则——变异器要用多个 filter 词（本轮踩过）。
3. 变异矩阵四漏网全与「文本在场/形状计数」钉 + 宽松 deadline 有关（mu1 的 3s 窗口容忍
   1.5s lease 续约一次）。
4. events 环只存 action/ok/error/run_id，error 串取响应 JSON 的 error 字段——fetch/doctor
   的 error 不含 URL userinfo/令牌（fetch.rs:132/137 只放 host/status）。
5. 生命周期锁在**命令层**（cmd_setup/stop/up/runtime-mode 各自 acquire）——serve 的
   in-process Mutex 只是进程内去重；跨 CLI/serve 由 flock 兜底，实测成立。
6. serve 令牌页对「无 Host 的 HTTP/1.0」仍放行（Tauri 探针兼容分支）——维持第 3 轮记录。
7. j1 主会话的 evidence 目录本轮时点为空：F-137 判词只能写「无法支撑」。
8. /tmp/creance-j1-1213 与 creance-j1* Lima 实例是主会话的，未触碰。
9. 变异副本工作区在 /tmp/creance-audit-r4/mut/ws（crates 全拷 + 根 Cargo.toml/lock），
   CARGO_TARGET_DIR=/tmp/creance-audit-r4/mut/target 共享增量编译。
10. config-reset 备份权限=继承原 config（write_private_config 0600→rename），实测 0600。

## 会话统计

- 本轮新发现：**2**（F-142 S4、F-143 S5），均带确定性复现与证据文件。
- 残留复核：F-135/F-136 未变成立；F-130 主体未变+两处新增注记；F-124/125/127 修复主体确认+
  两项新发现；F-137 无法判词（证据未产出）。
- CI 基线：本 worktree CI_EXIT=0（完整 ci.sh，非管道尾部）。

---

# STATE 续 — 2026-12-13T10:30Z（r4 续：j1 证据落盘后的补判词与新发现）

## 已覆盖（续）

- **A5/F-137 补判词（结案）**：`/tmp/creance-j1-1213/evidence/` 只读评审（未写未启）。
  判词=**桥接通路成立；产品现状下用户到不了可用桌面（非 PASS）**。K1（timeout 300 截断 +
  无条件 toolchain-done，provision.rs:421；Xvnc/openbox 缺失、claude install.sh 返回 HTML
  喂 bash、客体无 sudo）证实原预判；K2（Chrome No usable sandbox，AppArmor userns，provision
  零处理）与 K3（desktop 页零布局 CSS，本轮 grep 证实；#desktop-screen 高 0 → 画布 0×0）
  为新缺口。补齐后 rfb-probe.jsonl 线级成立（RFB 003.008、ServerInit 2560×1440、93 矩形
  27ms 2.1MB）。判词附录写入 findings/137 条目尾节。折价：K1 补装/K2 AppArmor/K3 CSS
  均不来自产品。
- **F-144（S4，新）重启后闸门假就绪**：产品正路径 stop→up→proxy-start→gate-open 全 rc=0，
  宿主 wire=ready，客体 curl 全超时、ip rule 只剩 [unresolved]。机制链（我的独立判定）：
  egress.path 的 PathExists 在每次开机激活时因遗留 ~/.creance-wire 立即触发（provision.rs:564/
  :583）→ 核心先于 cloud-final 供给重放启动（boot log 10:04:29.5 < 10:04:29.85）→ 重放的
  `systemctl restart systemd-networkd`（provision.rs:471）清规则/拆 creance0 → 重放不重启
  核心（M-094 设计）→ 开闸后材料标记匹配不推送 → 永不自愈；wire 健康判定（core.rs:32-78）
  只看宿主侧三件。第②步精确内核行为未变异验证；首启免疫解释自洽（provision.rs:526 exit 1）。
- **F-145（S5，新）sshwire 在 Lima/vz 崩溃循环**：/dev/vsock 在 vz 客体存在 →
  ConditionPathExists（provision.rs:270）放行 + 无条件 enable（:285）→ socat 起不来 →
  NRestarts=199/10min。「Inert until a host connects」注释被证伪。
- **判词调整**：同事试用 → **不放行**（K1–K3 + F-144 是试用第一天必撞的三件事）；外部
  agent 维持不放行（条件扩充）；内部自用维持放行（新增 5 条知情，核心是「重启后勿信
  wire=ready」）。

## 进行中（无）

## 下一步（按序 3 条）

1. F-144 机制第②步分层观测（networkd restart 前后 `ip rule` diff；creance0 归属）+
   `systemctl restart creance-egress` 自愈验证 + 「改选节点触发材料重写自愈」验证。
2. K1–K3 产品化复验：全新首启「向导直达可用桌面」（toolchain-done 按资产缺失不落盘、
   desktop CSS、AppArmor userns 策略）。
3. F-142/F-143 修复后回归（本轮变异器可直接复用：run_mutations.sh + probe_epoch_reentry.rs）。

## 会话统计（终稿）

- 本轮累计新发现：**4**（F-142 S4、F-143 S5、F-144 S4、F-145 S5）；F-137 判词结案
  （桥接成立/产品现状不可达桌面）。
- 残留复核终态：F-135/F-136 未变成立；F-130 主体未变；F-124/125/127 修复主体确认+两新发现；
  F-137 判词=非 PASS；30min 硬顶实机行为已见（到期自动关闸；状态面同族问题归 F-144 注记）。
- 环境清理终态：无我方进程/监听；未起 VM；j1 环境与证据目录只读未触碰；
  /tmp/creance-audit-r4 已删；主仓 crates/app/ui/scripts/docs 零改动。
- 提交：两笔 audit(r4): 前缀提交在本分支（不 push）。
