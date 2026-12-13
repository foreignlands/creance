# STATE — 2026-12-13T16:00Z（r6 夜审终稿 · 钉 d85d6c0 · 终稿）

> 按第 6 轮任务书（`docs/NIGHT-AUDIT-BRIEF-2026-12-13-R6.md`）覆盖了 2026-11-19 的旧 R6
> 记录（历史在 git）。判词正文在 `harness/state/SUMMARY-2026-12-13-r6.md`。第 5 轮记录在
> STATE-r5.md / SUMMARY-2026-12-13-r5.md（原样保留）。

## 已覆盖（任务书 A–C 全部条目 + 主会话补充 + 一句话结论）

- **基线**：完整 `sh scripts/ci.sh` → **CI_EXIT=0**（`evidence/ci-baseline-r6.txt`，21 个
  test result 全 ok；gate 63 / vm 110 / creance 77 lib 全绿）。
- **A1 F-146 gate（1af67f8）**：结构核实（独立线程/PUSH_BUDGET 20s/单飞双槽/marker 双条件/
  看门狗线程零客体调用）；节流异步化后成立（10s 重试 × 单飞槽，实机日志逐项吻合）。变异
  g1-g4 全红（g3 证明行为测试 `a_held_push_does_not_stop_the_watchdog_from_fusing_and_cutting`
  会在推送搬回线程时红——比主会话自报「两枚只有源码钉」更强；g4 仅有源码钉，行为替身绕过
  真实传输，记录）。残留：**150**（marker 按 is_ok() 落笔，feed_script 丢弃 ExitStatus +
  脚本尾部 `|| true` 盖失败，机制实证 exitprobe；wire 假 marker 可活在 profile 一生）、
  **152**（九处无时限同族站点）。still_owner 竞态复核：推送前查（循环 :272）+ 落笔后查，
  被换代守护的误推 ≤10s 自纠（胜者 marker 不匹配重推）——不立案。
- **A2 F-146 serve（422f2db）**：wait_bounded 预算/双排水/300ms 宽限/64KiB 核实；s1-s3 红
  于预期行为测试；**s4 绿 → 155**（超时→Err 那一跳无测试）；客体侧命令在放弃后存活 →
  **154**（固定路径 + 首行校验的并发截断执行）；槽位分析 64×15min 业主自伤面可接受。
- **A3 F-148（1cea492）**：五条结果行取值正确（命名变量先于清理臂；apt 三态、node fallback
  skipped/ok/failed）；p1/p2 红（rc 钉 + 行为钉 + F-031 钉）；全仓 `rc=$?` 复查无漏
  （余下四行是独立命令或 `cmd || echo rc=$?` 习语）。实机欠账已补：主会话 rebuild 首启
  （失败腿如实）+ **我自己的 FRESH 首启（成功腿如实）**。
- **A4 F-149（1ff2642）**：已修部分属实（PATH preamble 三处一致、wire 文件改读校验、
  curl -q/--noproxy、宿主审计前置 preamble；q1/q2/q3 红，q2 有界红= d85d6c0 生效）；
  数据面 curl 行 104 无 --noproxy 但 config `proxy=` 覆盖环境（本机 curl 实测，
  evidence/curl-precedence.txt）——行为安全、措辞过宽，不改判。**但主会话坐实 ~/.bashrc
  （sshd 非交互先读）与 ~/.ssh/rc 两条绕过**；我在自己 FRESH 实例独立复现 bashrc 通路，
  并坐实第三条 **authorized_keys 强制命令**（command= 完全替换请求命令；serve guest_exec
  显式 ControlMaster=no → 每次 fresh 连接，必中招）→ **151**。chsh 回卷实测封死
  （passwd -S 锁定 + PAM Authentication failure）；~/.pam_environment 实测不被读。
- **A5 N7（a515daf）**：reports_stopped 判定倒向安全边（只有精确「名字+Stopped」才免停，
  其余全走原路径）；n1/n2 红；实机三轮证据核（停机 stop rc=0 <1s、核心归零、普通路径
  不回归）；日志尾 daemon:1 核为 500ms 退役窗口，非残留。名字相近实例不可骗（精确等值 +
  profile 隔离 LIMA_HOME）。
- **B 节（只判断）**：AppArmor `\|\| true` 静默失败、serve 令牌不轮换、F-147 未接线——
  三项复核确认未动、维持记档；agent 面板（which 检测 + 无 npm + ~/.local/bin 不在 PATH）
  → **153**；installer curl 无 -q/--noproxy 随 154 记档（同 uid 无边界）。
- **主会话补充（本轮中途送达）**：F-149 绕过两通路（采纳并入 151，独立扩展 authorized_keys/
  chsh/parse_verdict 盲区/LC_* 判断）；F-146 残留站点（独立枚举得九处并入 152）；主会话
  修复中（未提交，不在钉内）。其修法判断：shell+PermitUserRC 覆盖两条已坐实通路，缺
  authorized_keys 收权（151 第 1 条）；parse_verdict 矛盾检测防加行不防全吞，只配当纵深。
- **FRESH setup 实机**：本轮做成（init→setup→up 全 rc=0，隔离 profile）。实例上完成
  bashrc/chsh/authorized_keys/首启日志四项实验后已回收。

## 进行中

无（终稿）。

## 下一步（按序 3 条）

1. **151 的修法补齐**：authorized_keys（连同 ~/.ssh）root 化并开机重放——这是三件套里
   唯一还没在修复中的；StrictModes 接受 root 属主需实测一次。
2. **152 修复**（guest_script 默认预算 + feed_script 拒绝 None）与 **150**（推送脚本改
   「临时文件+mv+读回」或传输层查退出码；wire expected 掺入会换的成分）。
3. **153/155 小修**：注册表 detect 查全落点 + codex/gemini 依赖如实；155 补 route 层
   超时测试或文本钉。

## 关键记忆（本轮学到的非显然事实，≤10 条）

1. Ubuntu 的 bash 对 sshd 起的**每个非交互命令**先读 ~/.bashrc（登录 shell /bin/bash 包裹
   一切：`sh -s` 也先过 bash）——「ssh 通道不带登录 profile」的直觉在这个镜像上是错的。
2. lima 的 authorized_keys 是 0644 用户自有；`command=` 强制命令在 fresh 连接上完全替换
   请求命令；limactl shell 复用 ControlMaster 时不会重读——只有新建连接（serve 的
   guest_exec 正是）必中招。
3. 供给账号密码锁定（passwd -S = L）使 chsh 改回失败（PAM Authentication failure）——
   「登录 shell 钉 /bin/sh」这腿实测是稳的。
4. `feed_script` 从不看退出码（有界分支 `Ok(Some(_)) => break false` 丢弃 ExitStatus）；
   无界分支的 wait_with_output 同样只取 stdout——所有 `guest_script*.is_ok()` 都只意味着
   「传输进程及时返回」。
5. 推送脚本尾部 `systemctl --user … || true` 让「材料落笔失败」也退出 0——即使传输查了
   退出码也查不出；marker 的 wire expected 只有 proxy_port，假 marker 无法靠换 token 自愈。
6. curl 的 `--config` 里 `proxy=` 覆盖环境代理变量（本机实测 exit 7 打到 config 指向的死
   代理）——行 104 无 --noproxy 是安全的，但提交信息措辞过宽。
7. gate 侧材料推送变异里，只有「预算本身」（g4，SessionGuest 的传输实现）没有行为测试
   守护——StallingGuest 替身绕过真实传输，预算的守护是 `guest_script_within(` 计数==3
   的源码钉。
8. n7-stop 实机日志尾的「gate daemon: 1」是 daemon.rs 500ms 逐 record 轮询的退役窗口，
   不是泄漏。
9. 本机 ~/.pam_environment 在该 Ubuntu 24.04 镜像不被读（/etc/pam.d 只指向 root 文件）；
   `AcceptEnv LANG LC_*` 仍让 LC_* 进客体环境（未见解析面，低危记档）。
10. 主会话任务书表格列的 `mutation-r5/ci-s4.log`、`ci-n7.log` 实际不在盘上——「本机跑过
    完整 CI」无法核对其基线，独立 CI_EXIT=0 替上。

## 会话统计

- 本会话发现：**6**（150 S4、151 S4、152 S3、153 S4、154 S5、155 S5）；累计 155。
- 变异：**15 枚注入，14 红 1 绿**（绿=155 的守护缺口）；全部红在预期测试，测试名在
  `evidence/m-*.log`；clean 基线绿。另复核主会话 p/s/q（红名齐全）与 g 系列（仅计数）。
- 实机：FRESH setup 一台（已回收）；实验四项（bashrc 坐实/authorized_keys 坐实/chsh 封死/
  首启日志两机互证）。
