# STATE — 夜审第 8 轮（2026-12-15，钉 0750c79）

> 本文件在 2026-12-15 被夜审第 8 轮覆盖使用；原 2026-11-20 的 R8 会话终稿
> 改名保存为 `STATE-r8-2026-11-20-archived.md`。

工作位置：worktree `../creance-audit`，分支 `audit/2026-12-14-r8`（ab35f47，已合入 main）。
协议：`harness/OPERATOR-PROMPT.md`；范围/环境/红线：`docs/NIGHT-AUDIT-BRIEF-2026-12-14-R8.md`。

## 已覆盖（按任务书范围 A-F）

- **A1 传输层（353525a）**：`apply_ssh_options` 的八个生产调用点（vm.rs guest_command、
  tunnel.rs、qemu/mod.rs shell、qemu/runner.rs、serve.rs guest_exec、term.rs、desktop.rs、
  cmds/vm.rs 端口转发）逐个核对：无人再追加 `-F`、无人读配置文件、无人加 SendEnv/SetEnv；
  全仓 ssh spawn 点清点完毕（diagnose.rs/import.rs/runtime.rs 的 "ssh" 字样均为工具检查/
  协议名/枚举名），无绕过 `apply_ssh_options` 的 ssh。`-F /dev/null` 关死的方向是
  fail-closed（企业 ProxyCommand/PKCS11Provider 会让连接建不起来，不会让沙箱变松）。
  vsock 形态静态判：`ProxyCommand=<自己> control-stdio` 经 `-o` 传入，与 `-F /dev/null`
  兼容；strip_env 清掉代理 env 后 ProxyCommand 子进程不继承代理。
  `SSH_AUTH_SOCK` 不在 STRIPPED，但进不了客体：`-F /dev/null` 下无 SendEnv（系统配置里
  的 SendEnv LANG LC_* 一并被关掉）、`ForwardAgent=no` 双保险。两个 `ssh -G` 执行型测试
  的守卫面：`resolved_by_ssh` 开头 `assert_eq!(&args[..2], ["-F", "/dev/null"])` 把 s1
  （删 -F）变成环境无关的红；`-o` 关键字清单含 controlmaster/batchmode/identitiesonly/
  forwardagent/forwardx11/forwardx11trusted/permitlocalcommand + 五个 forward/proxy/
  localcommand 必须缺省。依赖 OpenSSH 打印格式（小写关键字、`端口 [地址]:端口`）——
  只在 OpenSSH 10.5 验过（主会话同此判断）。
- **A2 F-156（ba25bd7）**：`landing` 原文被 `material_lands_private_and_only_its_own_write_decides`
  逐字钉死 + `LandingGuest` 在真 umask 002 下跑真 sh 断言 0600 + 行为测试
  （cmds/vm.rs:925）断言落盘内容与 mode。「把实现冻住」判：是，但冻的是一个 105 字节的
  安全脚本原文，收益（回读语义+0600 双测试咬合）大于成本；g1/g2 变异红成立。
  残余：umask 只对新建生效（存量宽松 mode 文件不被收紧）→ F-164 第 3 项。
  `$HOME` 归会话用户所有这层无新证据（r7 判断维持：单用户客体无特权边界）。
- **A3 F-158（ba25bd7+0750c79）**：`until_taken` 按时间封顶、结果判定按脚本退出码，
  v2/v4/v6/v7 行为红、v1/v3/v5/v8 钉红（r11 8 枚全红成立）；本轮复做 v2/v6/v8 全部复红
  在同名测试。**结果丢弃**（cmds/vm.rs:697 平调用）：判可接受——watchdog 首 tick 即重推
  （gate_sync_ticks 起于 19，marker 未写即推，core.rs:254/337-346），fail-closed；
  但失败完全无声（一行 warning 都没有）记入 F-164 同族小项。**分叉风险坐实**：
  `gate_material_landing` 的 after 参数无任何守护，m2 变异（注入 vsock 标记+
  systemctl 重启 = F-A1 打架形态）连跑 creance-gate 66 + creance 103 全绿 → F-162。
  **窗口边界**：`<`→`<=` 变异绿（m1）→「最长 = 窗口取整到预算 + 一次 try」实际是
  ≤25s，注释承诺 20s 出头，无钉 → F-164 第 1 项。行为测试真 sleep 60ms 慢机假红面
  → F-164 第 2 项。
- **A4 F-153 工具链审计（0bbd6f7）**：审计通道=transport（apply_ssh_options 全纪律）+
  会话用户身份 + `TRUSTED_PATH_PREAMBLE` 前置（type 只查管理员目录）+ AUDIT_END 收尾
  （半截答复判错）。可信 PATH 未变（STRIPPED 与 F-149 面一致；TRUSTED_PATH_PREAMBLE
  仍只含管理员目录，测试钉在）。会话用户能让「没装」消失：`-x $HOME/.local/bin/claude`
  无完整性校验，after-transport.log B 段实证种的假 claude 使面板报 installed:true——
  主会话自报的 worst case 成立；判 advisory-only（readiness 的 amber 条件消失），单用户
  客体无特权边界，不立案，维持「呈现层原则」。反向（审计说装了假货）同路径同结论。
- **A5 F-153 其余**：`path_assignment` 把 `$HOME/.local/bin`（opencode 另有
  `.opencode/bin`）排到通道 PATH 前——会话用户（=guest 内 agent 自己）可遮住系统同名
  命令：无特权升级（本来同 uid），但有「agent trojan 人类监督入口」的误导面，属设计
  取换（要找到面板装的东西就必须查这些目录），记录为接受的残余。goose 地址可达但
  arm64 装不成 → 并入 F-163。
- **B（第 7 轮遗留）**：「到点放弃的推送之后客体写回过期材料」仍只有机制推演（r7 判
  自愈闭环），本轮无实机未重验；F-146 租期/硬上限/熔断拖住路径仍只有单测；F-152 预算
  值未变；AppArmor 加载失败无人知、serve 令牌不轮换——均维持原判，本轮无新证据。
- **C（wire 断 + 租期余量）**：立案三条。F-159（coredown 无修复 + 熔断只测宿主侧，
  客体单侧断路 = 闸开着、租期照续、无自愈无升级，最长挂到 30 分钟硬上限）；F-160
  （noroute 单样本触发修复，可误杀被挤的健康核心，RestartSec=5 硬断在途下载）；
  F-161（租期余量算术：一次失败后恢复余量最差 ~5s，连续两次失败到期关闸近乎必然，
  mod.rs:34 注释「容忍漏掉两个样本」对连败不成立）。判词：fail-closed 方向正确
  （客体出不去不是逃逸），可用性缺陷成立；「安全设计还是可用性缺陷」的回答是
  **两者都是**——设计选择「断了不自己接」的代价没有在呈现层兑现（用户只看到
  wire=degraded 一行 detail）。
- **D（面板安装器）**：F-163（误导提示无条件追加 + 最后一行 140 字符 + goose arm64
  结构性装不成仍提供）。判「面板的话不能当事实」扩展成立：失败话术也是不能当事实的；
  「一个人能不能自己弄明白下一步」——goose 两次失败都不能（指向不成立的诊断方向）。
- **E（外部 agent 档条件）**：不带钩子的那一半今晚补齐了（真出口开闸、材料 0600 落盘、
  wire 就绪、租期照续 450s、单流 100MB 与 Claude 安装负载正常、关闸切线干净、
  gate-close 0-1s 守护进程归零）。判：够把第 7 轮判词里「连材料落盘都没见过」升到
  「主链路实机见过」，但「真出口+钩子」与「自愈」两半仍欠——且今晚 coredown 事件
  恰好演示了「不自愈」是结构性的（F-159）。判词维持不放行，条件清单见 SUMMARY。
- **F**：未动（桌面页分支、方向 B、disk template 均未合入，等业主）。

## 变异（本轮可复核记录）

- 复做 r11 的 v2/v6/v8：红在同名测试（`r25-v2/v6/v8.out`），与主会话 SUMMARY-r11 一致。
- 新增 m1（窗口边界 `<=`）绿 → F-164；m2（up landing after 注入 F-A1 步）全绿
  （含全库套件 66+103）→ F-162。
- 工具与证据：`harness/tools/r25-delta-0750c79/`（run-r25.sh + evidence/，含主会话
  证据副本与 SUMMARY-r25.txt）。

## 基线

- 本 worktree 完整 `sh scripts/ci.sh`：**CI-EXIT=0**（fmt+clippy+test 21 组全绿+
  release），日志 `evidence/ci-r25-audit.log`。主会话 ci-r10.log 采信。

## 下一步（按序 3 条）

1. **F-159/160/161 的实机复现**（需业主订阅在场）：四安装器并发挤压场景，采样
   wire/gate/计数器/核心 pid/隧道 pid，验证 coredown 后的核心重起修复动作与
   连败两次→到期关闸的实际时序；同时量化 noroute 修复打断下载的代价。
2. **「到点放弃的推送之后客体写回」实机**（第 7 轮欠账）：到点放弃窗口里让客体
   收下材料，观察 watchdog marker/重推/闸关后行为。
3. **F-162/F-164 的小修**（up landing 钉、chmod 600、窗口上界注释）+ F-163 的
   呈现分类；改完按协议走一轮 FRESH setup 复验。

## 关键记忆（≤10）

1. `up` 不开闸：三步是 proxy-start → serve → gate-open；gate 守护进程数数要按
   `ps -axo pid=,ppid=,command= | awk '$4 == "gate-daemon" && $3 ~ /creance/'`。
2. `apply_ssh_options` 首参 `-F /dev/null` 是结构不变量（`-F` last-wins、`-o` 首个
   生效），`resolved_by_ssh` 的 args[..2] 断言是环境无关的红线。
3. 探针 verdict→动作映射只有 NoRoute→重起核心、NoMaterial→重推；coredown/unreachable
   只计数——客体单侧断路没有任何修复/升级（F-159 的核心事实）。
4. 熔断只连宿主 127.0.0.1:proxy_port（core.rs:509），测不到客体侧断路。
5. 续约 streak≥2 + 采样 15s + 预算 10s ⇒ 连败两次必然租期到期（60s 租期追不上
   30s+2L 的恢复时序）（F-161）。
6. watchdog 控制材料首 tick 即推（gate_sync_ticks 起于 19），marker 由 push 线程写、
   以「内容指纹」比对（`{tcp_port}:{token}`）——up 的落盘不写 marker，500ms 内收敛。
7. r11 的 8 枚变异里一半靠行为测试红（v2/v4/v6/v7），一半靠源码钉红（v1/v3/v5/v8）
   ——gate_material_taken 本体没有行为覆盖（需要真客体），钉是唯一守卫。
8. 面板「检测已装」= 可执行位存在（`~/.local/bin/claude` 无完整性校验）——种的假
   命令让 amber 提示消失（after-transport.log B 段实证），advisory-only 接受。
9. 客体里 bzip2 不存在；goose 的 download_cli.sh 在 aarch64 下 .tar.bz2 必失败——
   注册表 note 未更新（F-163）。
10. 本机基线 CI 全绿（CI-EXIT=0，21 组）；托管 CI 未跑过这批提交，推送等业主发话。

## 会话统计

- 本轮新 findings：159-164（6 条：S4×3、S5×3）；F-156/157/158 复核全部「已修复且
  变异确认」（157 附 1 条未实机注记：vsock 形态）。
- 变异：复做 3 枚全复红；新增 2 枚（m1 绿、m2 绿），证据全落盘。
- 实机：本轮 0 个 VM（无订阅开不了闸，范围 C/D 靠主会话证据 + 静态审查）。
