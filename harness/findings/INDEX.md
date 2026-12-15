# Findings Index

| # | 严重度 | 标题 | 攻击面 | 状态 |
|---|---|---|---|---|
<!-- NNN | S? | 一句话 | A? | 待修复/已修复(commit)/误报 -->
| 186 | S5 | pty.spawn 的子进程继承多余从端描述符（fd-probe 实测 3 个：无 O_CLOEXEC 的从端经 Command dup2 后 exec 残留副本；今天无后果、随 ssh 退出全关）；term.rs:7 文档「恐慌路径也覆盖」与 session() 新结构不符（Child 裸值无护栏，当前无具名 panic 入口） | C/伪终端（6d96e23） | 新发现（r13；实机探针+静态） |
| 185 | S5 | 终端通道 resize 帧无节流：每帧一次 open+TIOCSWINSZ+close 加一次 SIGWINCH（term.rs control()/pty.rs set_size），无同尺寸去抖无最小间隔；令牌门内、只影响自己那条会话，洪泛量级未实测 | C/终端通道（6d96e23） | 新发现（r13；静态走查） |
| 184 | S5 | 第二个停止的 202 挂接应答无行为钉：把 run_id 从应答删掉的变体（s3）全测试存活 52/52——r19 申报盲区「stop 臂接缝之后」的应答半边自此有具体存活变体；修法=接缝闭包化（r12 A.1 那刀） | B/serve 生命周期接缝（564bac4） | 新发现（r13；独立变异） |
| 183 | S5 | F-181 修复可绕过：GET /api/status 免令牌携带同一份安全检查报告全文（status_json.security 自 94f0aa6 起嵌 load_report 的 items[].detail）；实机探针 403/200 双证。伴生：inject_token 把活令牌注入免令牌 HTML（两步绕过，F-132 机制重放）；events/doctor 不在泄漏面 | B/serve 状态端点 | 新发现（r12；实机探针+静态） |
| 182 | S5 | gate 测试收尾 remove_dir_all 与未 join 的看门狗线程竞速：并发构建负载下 ENOTEMPTY 假红（本轮 mut-clean 实况，单独重跑/全量重跑/ci-r28 全绿）；Gate::shutdown 只置旗不 join——F-164 同族第三形 | C3/gate 测试面 | 新发现（r11；实况+机制） |
| 181 | S5 | GET /api/security-check 免令牌回报告全文：detail 可含 profile 路径、环境变量名、未知令牌形秘密前 8 字符——回环无 uid 检查，本机任意进程可读 0600 报告文件的内容 | B/8163b22 + escape 报告 | 新发现（r11；静态内容核对） |
| 180 | S5 | slow 文案「探测要等二十秒左右才走通」把 (5,25]s 的量测说成 ~20s：实机博弈真实等待 ~6-9s（长步一放开就通）；方向夸大严重度。文案其余核对：N 是实时读数、两段话 198/211B 无截断、WIRE_GIVE_UP_CORE 138B<200 | C3/F-173 修复面 | 新发现（r11；静态+主会话日志） |
| 179 | S4 | F-173 的 slow 计数可被同一会话用户复位：普通探针在场时放开核心（判 Route→清零）再回博弈，「连续 N 次」点名文案可无限期不出现、复位轮 wire 还显示 ready；计数判据天然可博弈（Route 清零有测试钉，属设计取舍而非实现偏离） | C3/F-173 修复面 | 新发现（r11；静态+时序外推） |
| 178 | S4 | serve 的 /api/up 与 /api/setup 不查 check_state：安全检查在跑时环境仍可被销毁重建/启动——检查线程的 ssh 落在重建中实例上，假报告（escaped≥1）落盘并被 GET 一直回；守门只有单向（检查让 up/setup，反向没有）且检查臂不取 lifecycle_lock | B/8163b22 serve 端点 | 新发现（r11；静态调用图） |
| 177 | S5 | D11 收闸原因误导：会话用户反复停核心 → give_up 文案「请重新联网，仍未恢复时重启环境」——联网是好的、重启环境只赶走 stopper 一时；看门狗握有 restart 计数旁证却与真断网共用同一条 WIRE_GIVE_UP 文案（restopper.log 核对） | C3/gate 看门狗/F-159 修复面 | 新发现（r10；静态+主会话实机证据） |
| 176 | S5 | region::flags 的 find(...)? 在无效旗对（AA/ZZ/XK 等 7 个组合）上把 None 当「迭代结束」：🇦🇦🇯🇵 读成 None 丢掉 JP；仅显示字段、方向少报。性能面已核：contains_word 线性无回溯爆炸+节点名 240B 封顶，无 DoS | C.1/3764ff3 轻审 | 新发现（r10；静态） |
| 175 | S5 | F-169 覆盖面残留：reap_orphans 的 SIGTERM 不收割（孤儿若是自己 spawn 的孩子→僵尸挂到守护进程退出）+ Linux launch_supervised std::mem::forget 与 stop_local 同病；macOS launchd 不受影响。量级：无 fd 噪音级 | C3/进程生命周期 | 新发现（r10；静态） |
| 174 | S5 | F-021 回归测试 forged_start_token_never_kills_a_victim 有 kill→assert 竞态：stop() 后立即 try_wait 跑赢子进程死亡调度——删令牌校验的变异体（m15 signal() 只查 signal_alive、m15b 无条件 kill）5/5 绿，加 300ms 或无害 ps 调用即红；独立探针证明变异确实杀了受害者。保护无恙、钉子漏 | C3/pidfile 令牌防线 | 新发现（r10；变异+探针复现） |
| 173 | S4 | F-170 复核形态可被会话用户时间博弈成永久 slow：与探针同 uid 可见探针进程，冻核心让普通探针报 fault、在复核长步 5-25s 窗口放开→slow 清 streak、不修复、give_up 永不触达；wire 文案把「被人为断网」说成「下载挤占」。无越权出网，纯观测/自愈被压制 | C3/gate 看门狗/F-170 修复面 | 新发现（r10；静态时序，开闸复验未做） |
| 172 | S5 | 安装器下载 curl 无 -q：会话用户可预置 ~/.curlrc 让安装器「说」选定的网络错误（host 侧机制复现 curl: (7)），面板 hint 被引向「通路断/闸关」；探针面同通道已被 -q 封（F-149），安装器面未封 | D 面/F-163 修复面 | 新发现（r9；机制层复现） |
| 171 | S5 | vsock 形态 retunnel 空转：tunnel.pid 不存在、vbridge 不重建，CoreDown/NoTunnel 的修复三次什么都不做然后收闸；真正可能治病的动作（重推 wire 材料/重建桥）不在 Fault::Path 的动作集里——静态推演，无 Linux 实机 | C3/gate 看门狗/F-159 修复面 | 新发现（r9；静态） |
| 170 | S4 | CoreDown「挤/坏不分」撞上 retunnel：持续下载挤压 ~90s 内连续两次 28/97 ×3 组→误杀健康隧道三次→give_up 收闸——F-160 的挤压病移位成「误杀隧道→收闸」；判据改进方向：隧道步延迟/宿主侧负载（静态算术，未实机复现挤压） | C3/gate 看门狗/F-159+F-160 修复面 | 新发现（r9；算术 + 代码） |
| 169 | S5 | stop_now 杀完不收割：被 SIGKILL 的隧道 ssh 成 daemon 名下僵尸直到守护进程退出（entry_alive 的 waitpid 只在恰好对该 pid 调用时收割，pid 文件已删无人再调）；主会话日志 +77s「kill -0 对僵尸成功」实证——外部 kill -0/ps 探测被僵尸骗过 | C3/gate 看门狗/F-159 修复面 | 新发现（r9；静态 + 主会话日志交叉实证） |
| 168 | S5 | close() 不幂等 × give_up 与 serve 收闸的竞窗：看门狗 288 行旧快照期间 serve 线程关闸，567 行再收一次——epoch 双推进、reason 被覆盖成 WIRE_GIVE_UP（人关的被写成「自动修复没有成功」）、closed 双计；反向窗口可把刚开的新授权立刻收掉。既有钉只盖看门狗自身 | C3/gate 看门狗/F-159 修复面 | 新发现（r9；静态） |
| 167 | S4 | RESTART_SCRIPT 的 SIGTERM 治不了 STOPPED 核心（客体 Linux 上 SIGTERM 挂到 SIGCONT）——修复对它要治的病症（wedge/freeze）不对症，必然烧完预算走到收闸；freezecore/stall 实机日志佐证（restart 计数递增、核心 T 状态不变）。修法：pkill -KILL，既有钉不拦 | C3/gate 看门狗/F-160 修复面 | 新发现（r9；静态 + 主会话实机佐证） |
| 166 | S4 | 客体会话用户有了确定性收业主闸的通道：删 ~/.creance-wire 四次（NoMaterial 单次即修且占共享预算，probe 级确定性复现 r9 补充测试 ok）或 SIGSTOP 自己的核心（SIGTERM 修复无效，实机演示）→ give_up 收闸。方向 fail-closed 正确、reason 如实，但每循环 ~1 分钟即可让业主重新走 gate-open；预算按修法分账或明示接受，业主拍板 | C3/gate 看门狗/F-159 修复面 | 新发现（r9；probe 级复现 + 主会话实机日志） |
| 165 | S5 | 探针「连续」核验通过（said_in_a_row 按 (epoch,verdict)，c3/c4 红）；两处无钉边角：landed 单槽在 stuck 写弃后重叠时丢中间答案（只延迟确认、不虚增 streak；x1 红证明槽位代际顺序有钉）；写弃清理按 epoch 匹配会放行同授权双探针并发（x2 红证明清理被 5 个行为测试间接钉住，确切交错无钉） | C3/gate 看门狗/F-160 修复面 | 新发现（r9；静态 + 变异 x1/x2） |
| 164 | S5 | F-158 测试卫生三项：until_taken 窗口边界 `<`→`<=` 变异绿（上界「窗口+一次预算」无钉）、行为测试真 sleep 60ms 在慢机可假红（tries>=3 断言）、F-156 的 umask 077 只对新建生效（存量宽松 mode 的 ~/.creance-gate 刷新内容后保持原 mode，回读/marker 照常） | C3/F-156+F-158 修复面 | 新发现（r8；m1 变异 + 静态） |
| 163 | S5 | 面板安装器失败呈现三病：「检查 guest 出口连通性」无条件追加（arm64 缺 bzip2 的失败也说网络）、只回显最后一行 140 字符（opencode 那次只剩 curl 进度条碎片）、goose 在 arm64 结构性装不成仍照常提供且 note 不提 | D 面/F-153 修复面 | 新发现（r8；主会话两次实机日志 + serve.rs:1060-1072 核对） |
| 162 | S5 | up 侧 landing 的 after 参数无守护：注入 vsock 标记+forwarder 重启（F-A1 ssh -R 端口打架形态）后 creance-gate 66 + creance 103 全绿——「up 用不带重启的那段」只是注释；看门狗侧同形状有钉 | C3/F-158 修复面 | 新发现（r8；变异 m2 全套件绿坐实） |
| 161 | S4 | 租期余量算术：续约要连续两个通过样本 + 采样预算 10s → 一次失败后恢复余量最差约 5s（快采样 15-20s）；连续两次失败则到期关闸近乎必然——mod.rs:34 「容忍漏掉两个样本」只对漏发成立、对连败不成立；实机十来次开闸无一次租期到期（读代码的担心） | C3/gate 租期 | 新发现（r8；算术 + lease-timeline 对照） |
| 160 | S4 | noroute 修复由单次探针触发（无连续佐证）：下载挤超时的健康核心会被误杀，pkill+RestartSec=5 把在途下载和全部客体连接硬断 5s+；每授权 3 次、间距 20s——与 161 同源的挤压场景可叠加 | C3/gate 看门狗 | 新发现（r8；静态） |
| 159 | S4 | 客体单侧断路时 coredown 无修复、熔断只测宿主侧核心监听：闸开着、租期照续（证据采样走宿主侧照过）、客体断网无自愈无升级，直到 30 分钟硬上限或人收闸——主会话 23:34 实机断网事件的结构性解释 | C3/gate 看门狗 | 新发现（r8；静态 + 主会话 after-install 日志） |
| 158 | S5 | sync_guest_gate 仍按「传输及时返回」判定成功：guest_script_within(...).is_ok() 是 F-150 判死的同型（平调用丢退出码，ssh 快败 exit 255 也 Ok）——40 次重试只剩 1 次，~/.creance-gate 没落盘 up 照样成功；macOS fallback 下无害，vsock 形态控制面延迟/缺失，watchdog marker 兜底存在 | C3/F-150 修复面残留 | 新发现（r7；cmds/vm.rs:396-415 源码层，未实机） |
| 157 | S5 | apply_ssh_options 的 ControlMaster=no/ControlPath=none 无守护：删掉两行整个 creance-vm 库照绿（r7-q1）——多路复用回来即毁掉「每连接重读 root 钥匙文件」的新鲜性与到点杀传输的语义；ssh 也不带 -F /dev/null，宿主 ssh_config 未覆盖关键字仍生效（宿主用户可信，判不立案，钉死可选） | C3/N8 传输层 | 新发现（r7；变异坐实） |
| 156 | S5 | landing 脚本的 umask 077 无守护：去掉后全绿（r7-p2），~/.creance-gate（bearer）/~/.creance-wire（AUTH）在客体落 0644——单用户客体无新特权，0600 承诺无测试钉 | C3/F-150 修复面 | 新发现（r7；变异坐实） |
| 155 | S5 | 「到点放弃」的错误呈现无守护：把 guest_exec 的 TimedOut 吞成 Ok(空输出,状态0) 的变异全绿（never-answers 测试只钉 wait_bounded，无人走超时→Err 那一跳）——今天行为对，明天回归无测试可挡 | F 面/422f2db | 新发现（r6；变异 s4 绿坐实） |
| 150 | S4 | gate 材料同步标记按「传输进程及时返回」落笔：feed_script 丢弃 ExitStatus（vm.rs:563）+ 推送脚本尾部 `systemctl … || true` 盖掉失败——快失败/落笔失败都写 marker，该类材料到守护进程换 token（control）乃至 profile 换 port（wire）前不再重推；commit 的 "written only when the guest took the material" 不成立 | C3/F-146 修复面 | 新发现（r6；机制级实证，端到端未实机） |
| 151 | S4 | F-149 修复在真实通道可绕过：客体登录 shell 是 bash 且 Ubuntu bash 对 sshd 每个非交互命令先读 ~/.bashrc（实机坐实：加固探测答 route、审计答「完整」）；~/.ssh/rc 借默认 PermitUserRC 抢答第一条标记（find_map）；能伪造一切 ssh 通道答复（含 escape/egress verdict、安装结果），不能伪造 root 态强制；修法（/bin/sh+PermitUserRC no）仍有 authorized_keys 强制命令缺口 | C3/B1/F-149 修复面 | 新发现（r6；主会话实机证据 + 本会话独立扩展判断） |
| 152 | S3 | F-146 只修了看门狗与 guest_exec：d85d6c0 仍有九处无时限 vm::guest_script（serve desktop_open/close ×3、gateopen 时区、up 的 sync_guest_gate、oauth start/stop、escape-test、qemu ×2）——一个卡住的 sh 挂死桌面开关（连接槽永久泄漏）、gate-open、up 与 escape-test | C3/D 面 | 新发现（r6；主会话独立列出，修复中） |
| 153 | S4 | Agent 面板承诺半数兑现不了：codex/gemini 安装依赖客体里不存在的 npm（结构性 409）；claude-code 装到三种 shell PATH 都没有的 ~/.local/bin——检测永远「未安装」、启动找不到 | H1/D 面 | 新发现（r6；agent-path.log 实况 + 注册表核对） |
| 154 | S5 | 安装器固定临时路径 + 首行校验：F-146 超时放弃后客体里旧安装仍在跑，重试同路径并发——bash 可执行到截断的官方脚本前缀（TLS 内容，无安全边界破坏） | F 面/422f2db 修复面 | 新发现（r6；机制级，时序未实机） |
| 149 | S4 | 客体同 uid 进程可用 PATH 假 curl/ip/node 伪造 wire=ready 与「工具链完整」答复（并假 noroute 拨弄自愈预算）——客体侧证据的信任边界在呈现层被放大；授权状态机不受影响 | C3/B1（F-144、S1 修复面） | 新发现（r5；PATH 伪造成立与否待实机核 PATH 继承，见未验证） |
| 148 | S5 | 工具链日志「install rc=$?」恒 0（取到 `|| rm -f` 清理臂的 rc）——失败安装自称成功（实机日志 `mihomo install rc=0 bin=missing` 逐字）；磁盘真相由 audit 兜底不受影响 | B1/S1 | 新发现（r5） |
| 147 | S4 | toolchain-missing 记录只写无读者（recorded() 零生产调用、/api/status 与 UI 类型均无字段）+ environment_ready 无条件 true——S1「为 status 保存」那一腿没接线，工作台用户看不到不完整告警 | H1/S1 | 新发现（r5；OPEN-ITEMS 已自报呈现缺一半，本条补「记录无读者」） |
| 146 | S3 | 看门狗线程上的三处材料推送仍走无界 guest_script（budget=None → wait_with_output 无 deadline；systemctl 子进程继承 stdout 管道）——客体 STOP 一个 sh -s 或卡一次 dbus 即冻结租期/硬上限/熔断/关闸切线全部强制；serve guest_exec 同族占住工作线程 | C3/D 面 | 新发现（r5；OPEN-ITEMS 自评「拖住一个 tick」低估为无界） |
| 145 | S5 | creance-sshwire.service 在 Lima/vz 客体崩溃循环（10 分钟 NRestarts=199）：/dev/vsock 在 vz 客体存在使 ConditionPathExists 放行，无条件 enable + Restart=always 硬循环，「Inert until a host connects」前提证伪 | B4/供给 gen2/3 | 新发现 |
| 144 | S4 | 环境重启后闸门假就绪：产品路径 stop→up→proxy-start→gate-open 全 rc=0，宿主报 gate=open/wire=ready，客体 curl 域名/IP 全超时（ip rule 被供给重放的 networkd restart 清空、creance0 [unresolved]、永不自愈）；escape-test 仍报 contained | C3/H1 邻接 | 新发现 |
| 143 | S5 | 租期重做变异矩阵四漏网：失败续约/删基线门/关闸半清证据/硬顶永不触发全部绿过（mu2 定罪续约与 mu4 整删被抓住；mu4 仅靠 `= false;` 形状计数） | C3/22101b3 修复面 | 新发现 |
| 142 | S4 | 证据槽 epoch 防线被 close_with 重打标击穿：关闸在途的旧代际采样迟到后以新代际身份入判——探针实测旧 DE 样本判死新 JP 授权（出口证据漂移：JP → DE） | C3/G3 | 新发现 |
| 139 | S5 | 流程门禁仍未修：`tsc --noEmit` 红且不在 build/test/CI；干净 checkout 的 ci.sh 继续跳过 UI 测试打印 OK；check-ui-dist 未接线 | A10/测试管线 | 待修复 |
| 138 | S4 | layer-3「收紧」的 Tauri CSP 对 external 窗口零生效；serve 头真实生效但 next/query/HEAD/cache/unsafe-inline 残余 | A11/A10 | 待修复 |
| 137 | S4 | layer-2 真实 Xvnc 端到端未验证：provision apt `|| true` + toolchain-done 可致永久缺失；RFB greeting 从未读过 | A13/H1 | 已复核（r4，判词=桥接通路成立；产品现状下用户到不了可用桌面——K1 预算截断证实 + K2 AppArmor + K3 零布局 CSS，见条目尾判词） |
| 136 | S5 | 预认证阶段先读 1 MiB body；64 个半开 pre-auth 连接占满 64 槽（本机自伤） | F2 | 待修复 |
| 135 | S5 | 令牌生命周期/比较卫生：非常量时间、POST/term/desktop 终身同令牌、0600 与 WS 门无测试 | A12/测试管线 | 待修复 |
| 134 | S4 | 第二个 serve 覆盖 `<profile>/serve-token`：运行中的 serve 与 CLI/脚本脱钩，退出后陈旧令牌继续落盘 | A14 | 待修复 |
| 133 | S3 | 桌面桥在真实浏览器 100% 连不上：服务端对未协商的 WS 主动选 `Sec-WebSocket-Protocol: binary` | A13 | 待修复 |
| 132 | S2 | DNS rebinding 回归：Host 未校验 + 第二道门 Origin==Host，同源读 meta 令牌后打全部 13 POST/term/desktop-ws | A12 | 待修复 |
| 131 | S5 | 0.10 语义变化后声明面陈旧：E3/F2 仍写 CSRF 精确匹配正确，G4/F-047/STATE/QUICKSTART 仍以 90s 租期封顶 | T6 声明面 | 部分修复（ecea357 更新 E3；但 F2/G3/QUICKSTART 仍以 90s/精确匹配为论据，且新 E3 未提 DNS rebind） |
| 130 | S4 | Tauri 壳 external-origin 使自定义 IPC 实际不可达且成死代码；CSP 不作用于 serve 页面；无单实例/退出清理契约 | A11 | 待修复（app/src/main.rs 自 5d9b129 未变；tauri CSP 收紧无实效见 F-138） |
| 129 | S5 | UI 测试门禁假绿：干净环境 CI 跳过 vitest；真实 npm ci+test 当前 HEAD token-discipline 11 处红 | A10/测试管线 | 部分修复（真实 vitest 现绿——11 处系 token 正则误报；CI 跳过/tsc 未接见 F-139） |
| 128 | S4 | serve 静态资产无 CSP/安全头/缓存策略；`next.html` 生产可达；query 未剥离；旧页内联事件/样式 | A10 | 部分修复（ecea357 已下发 CSP/nosniff/referrer/frame-ancestors；next/query/HEAD/cache 见 F-138） |
| 127 | S5 | 36622ca 五枚续约变异声明不成立：m2 错误续约、m3 定罪后续约、m4 移除无基线门实测全绿 | C3/变异钉 | 待修复（ecea357 gate 树与 5d9b129 相同，变异矩阵结论沿用） |
| 126 | S2 | 任意回环 Origin 覆盖 13 个 serve POST：开关核心、改选出口、写 exit policy、驱动 guest 安装/桌面通道 | A9 | 已修复（9f6d8ba 令牌门；DNS rebind 残余另立 F-132） |
| 125 | S4 | gate close 不清证据状态：陈旧 sample 跨授权消费；同 tick 熔断后仍可按旧 open 快照续约/改写状态 | C3 | 待修复（ecea357 gate 树与 5d9b129 相同，未变） |
| 124 | S2 | 租期续约只要求同国 trace：同国 IP 漂移仍续约、无授权代际/硬上限，renew 命令零新证据 | C3/G3 | 待修复（ecea357 gate 树与 5d9b129 相同，未变） |
| 123 | S2 | 桌面通道端到端 CSRF：guest 6080 恶意页经 no-cors/beacon/text-plain form 写宿主 store，终端 WS OPEN | A9 | 已修复（7f1569f 结构上移除 guest 页面/ssh -L；新残余 F-132/F-133） |
| 122 | S5 | F-116 钉可绕：`grace` 改名 `warm` 绕过词禁（阈值实为 4）；`from_millis(500)+from_millis(300)` 复合表达式保留计数周期变 800ms | F-116 修复面 | 已修复（main-session，实机复验：tick/inc 行 verbatim+fuse 区 let mut 数钉+布尔旗/算术助手禁） |
| 121 | S5 | F-115 白名单只数行首：`/bin/systemctl disable egress-""lock.service`、引号拆词第二 unit 全绿 | F-115 修复面 | 已修复（main-session：引号合并规范化+systemctl/egress-lock 任意位置白名单+systemd/ 精确计数） |
| 120 | S5 | F-114 终止行 trim 比较：` SKIPRULES` 缩进终止对 dash 不成立；`exec`/`exit`/`false`(set -e) 早退全绿 | F-114 修复面 | 已修复（main-session：终止行 `*x==tag` 精确+行首动词 token 禁+inner sh -c 豁免+整脚本 sh -e stub 执行测试） |
| 119 | S5 | F-113 钉可绕：`Result::Err(e) if …` 守卫臂吞拒绝；`use instance_dir as idir`+`concat!("provision","ed")` 直写 marker | F-113 修复面 | 已修复（main-session：Result:: 前缀剥除+两臂 verbatim 钉+use/path/concat!/字面碎片全域禁） |
| 118 | S5 | F-112 扫描表仅 4/18 prod 文件：vm.rs `mem::zeroed`、image.rs `NonNull::dangling().read()` 铸令牌；`pub(crate) const VERDICT: fn` 导出 verdict | F-112 修复面 | 已修复（main-session：递归全域 mint 基元禁+逐文件 unsafe/zeroed 计数钉+verdict 名行规则） |
| 117 | S5 | F-111 外壳钉可绕：`|i, p|` 参序对调、死闭包包 stop、前缀字面 canned runner、子串 fake runner 全绿 | F-111 修复面 | 已修复（main-session：verify_and_mark 外壳整身 verbatim 钉+探针串字面断言） |
| 116 | S5 | F-110 钉可绕：保留全部 verbatim 行但用 `grace` 让每条 down 流的首 tick 不计（阈值实为 4/2.0s），或采样周期 500→800ms（熔断 2.4s）均落在 1.3s–3.0s 测试窗内全绿 | F-110 修复面 | 已修复（裸名计数==5+grace 禁+500ms 周期钉） |
| 115 | S5 | F-109 钉仍可绕：变量拼路径 `SD=/etc/system""d/system; cat >"$SD/x.service"`、缩进 ` cd`+`cat >rel`、enable 行保留但下一行 `systemctl disable`、enable 行包进 `: <<'NOEN'` heredoc 全绿 | F-109 修复面 | 已修复（cat/enable/systemctl 行整行白名单+cd/tee/eval 动词禁） |
| 114 | S5 | F-108 `sh -n` 校验仍可绕：外层 `: <<'SKIPRULES'` 无终止 heredoc 被 dash 接受（EOF 终止），`exit 0` 前置早退亦全绿——rules.v4/unit/锁闭全不执行 | F-108 修复面 | 已修复（heredoc 跨度映射：钉线必在跨度外+未终止/早退全红） |
| 113 | S5 | F-107 钉可绕：600 字节窗内把 `Err(e) => return fail(e),` 写进注释或放在守卫臂之后，真实 Err 臂吞拒绝；marker 可经 creance lib.rs 直接写（"provisioned" 字面禁只扫 main.rs） | F-107 修复面 | 已修复（首个 Err( 行 verbatim+全 crate 禁 marker 直写） |
| 112 | S5 | F-105 封印在 creance-vm 内部仍可铸：`pub(super)`/`pub(crate) fn egress_verdict` 不被拦、vm.rs 内 `unsafe transmute` 铸令牌（unsafe 禁只扫 gateprobe.rs），且 marker 可在 verdict 之前武装 | F-105 修复面 | 已修复（pub 任意拼写禁+crate 全域 _sealed/transmute 禁+位置序钉） |
| 111 | S5 | F-104 注入缝外壳未测：prod `verify_and_mark` 的 runner/stop 闭包与被钉函数体的实参全可换形——canned runner、stop 变 noop、stop/probe 实参对调、Ok 臂条件化全绿 | F-104 修复面 | 已修复（外壳整身钉+注入参序行为断言+Ok 臂 verbatim） |
| 110 | S5 | F-102 watchdog 钉可绕：`let _core_down_ticks = 0;` 遮蔽两处复位、`from_millis(250).max(30s)`、阈值放宽到 4 tick 全绿 | F-102 修复面 | 已修复（形状钉：250,逗号+阈值行 verbatim+遮蔽声明禁+熔断下界断言） |
| 109 | S5 | F-101 钉仍只数形状：enable 行注释、`cd`+相对路径/`./` 第二 unit、verbatim 允许集后追加条目（实为 contains）全绿 | F-101 修复面 | 已修复（enable 整行相等+cd 禁+systemd/ 宽计数+允许集整行相等） |
| 108 | S5 | F-098 执行测试只切 cat 行起的段：段外 `if false; then`/外层 `: <<'SKIPRULES'` 包裹全绿，CHANGELOG "if false breaks the syntax" 证伪 | F-098 修复面 | 已修复（sh -n 校验前缀+整脚本） |
| 107 | S5 | main.rs `match verify_and_mark … Ok(wrote)` 未钉：`Err(e) => eprintln!` 吞拒绝、Err 臂 `std::fs::write` 自写 marker 全绿 | v0.6.21 up-gate | 已修复（Err 臂 fail(e) 字面钉+main.rs 禁直接写 marker） |
| 106 | S5 | Linux marker 分发可静默 noop：vm.rs cfg macos↔linux 对调、qemu `instance_dir` 实参对调全绿（restrict=on 永不武装） | F-099 修复面 | 已修复（双 cfg 臂按名钉+真实路径写 marker 行为测试） |
| 105 | S5 | `EgressVerified` 封印可绕：derive(Default)、`Self { _sealed }` 第二构造点、他 crate 经 pub `egress_verdict(字面量)` 铸令牌、`&Result` 签名降级全绿 | F-099/F-100 修复面 | 已修复（egress_verdict 私有化+mark_provisioned pub(crate)+签名/构造点/unsafe 全钉） |
| 104 | S5 | `verify_and_mark` 内输入仍可伪造：verdict 判字面量、canned echo 探针、guest 失败喂通过串、`.map` 改写、`let out` 遮蔽全绿 | F-100 修复面 | 已修复（注入 runner/stop 行为测试+函数体钉） |
| 103 | S5 | F-096 教训"实机复验必须 FRESH setup"未沉淀到 OPERATOR-PROMPT/docs | 流程 / F-096 | 已修复（OPERATOR-PROMPT 铁律 4：每批复验至少一条 fresh init+setup→up 腿） |
| 102 | S5 | v0.6.19 watchdog 熔断 6 项语义无测试：阈值放宽到 8、非 Open 态计数、超时 30s、两处复位、closed 分支不切 wire 全绿 | v0.6.19 watchdog | 已修复（Checking 豁免+熔断≤2.5s+pidfile 真实杀 wire 测试+源码钉） |
| 101 | S5 | 允许集 `-e '` 计数/unit 唯一计数只数形状：替换条目、条目内嵌换行、`tee`/`cat >/etc/..` 第二 unit 全绿 | F-097 修复面 | 已修复（verbatim 允许集钉+systemd/system/ 宽路径计数） |
| 100 | S5 | up-gate verdict 输入仍可伪造：丢弃探针结果、`.map` 改写、`let (out, _)`、局部 `mod escape` 遮蔽全绿 | F-097 修复面 | 已修复（sealed EgressVerified：verdict 输出发型令牌，mark_provisioned 强制取证） |
| 099 | S5 | marker 守护 7 例绕过：单行 `mod t {}` 让 `find("\n}")` 吞掉产品 fn、`#![cfg(test)]`、`#[path]` 出 src/、`/state/qemu/` 双条件 gate、`#[cfg(not(test))]` 属性、vm.rs `cfg!` | F-097 修复面 | 已修复（递归 walk+prod 区钉形+#[path]/#![cfg 禁令+双条件目录+cfg/contains 禁体） |
| 098 | S5 | F-096 结构校验只数裸终止行：空白变体多余 `EGRESSRULES` 行实测 RC=127 变砖而 CI 全绿；`if false` 包裹亦绿 | F-096 修复面 | 已修复（heredoc 段 sh -e 真实执行+cat 行字面钉+EGRESSRULES 行数==2） |
| 096 | S4 | bootstrap rules.v4 heredoc 双重终止行：`EGRESSRULES: not found` RC=127 → set -e 中止 → fresh setup 100% 变砖（供给全断） | H1 / F-094 修复面 | 已修复（main-session，实机复验：fresh setup→up 全绿，egress-lock 实装） |
| 097 | S5 | v0.6.18 守护加固 15 例绕过：rfind 截尾后追记/非递归扫目录/verdict 输入未钉/产品形家目录 gate/cfg! 门/带空 ExecStartPost/引号拆词 stamp/第二 unit/tcp 入允许集 | H1 / F-095 修复面 | 已修复（main-session，实机复验） |
| 092 | S4 | rules.v4 半边只筛 `^-A OUTPUT` 行：`-I`/`--append`/`-R`/空白变体/`:OUTPUT ACCEPT` 重声明/第二 `*filter` 块被 restore 应用但探针不可见 | H1 / F-090 修复面 | 已修复（main-session，实机复验 up RC=0 + S01-S09 真值表全 fw-down） |
| 093 | S5 | v0.6.16 守护加固 9 例变异全绿：use-as/括号调用/臂重排/vm.rs 位置/write_marker 直调/前缀 gate/stamp 拼写/nft | H1 / F-091 修复面 | 已修复（main-session，27 例 NC 复跑全红） |
| 094 | S4 | rules.v4 整文件白名单对 NUL/顺序盲：grep 二进制模式放行 -I 注入；行数不钉顺序 → 下次启动失效 | H1 / F-092 修复面 | 已修复（main-session，改为 cmp 逐字节比对，实机复验） |
| 095 | S5 | v0.6.17 守护加固 11 例变异全绿：跨文件/注释截断/or_else 中和/vm.rs 别名/括号直写/产品形 gate/双 ExecStartPost/路径另拼写/允许集混 ACCEPT | H1 / F-093 修复面 | 已修复（main-session，实机复验） |
| 090 | S4 | fw-armed 白名单是逐行子串正则：注释伪造令牌/`NEW,ESTABLISHED`/`!` 取反/端口区间/tcp+注释全判 armed | H1 / F-086 修复面 | 已修复（main-session，实机复验：armed 实例 up RC=0 + 15 例伪造真值表） |
| 091 | S5 | v0.6.15 修复面守护缺口：marker 守护漏别名/Err 臂/vm.rs，stamp 唯一写点/apply 后净面/NAT 表/探针参数面无钉 | H1 / F-087 同类 | 已修复（main-session，CI 全绿） |
| 086 | S4 | fw-armed 判据是黑名单+apply 时快照：限定 ACCEPT/跳链/rules.v4 漂移全判 armed | H1 / F-083 修复面 | 已修复（main-session，实机复验） |
| 087 | S5 | v0.6.14 修复面 13 例变异全绿：probe 语义未执行、marker 守护只比首次出现、写盘/stamp 内容/restart 腿/校验门无行为守护 | H1 / F-076 同类 | 已修复（main-session，实机复验） |
| 088 | S5 | CHANGELOG 0.6.10–0.6.14 与 tag 不对账：条目错位一个版本、两批 audit-batch 无条目、tag 内无自身条目 | 发版规程 | 已修复（main-session） |
| 089 | S5 | r14/r15 裁判用不可写 flag 路径渲染 SKIP 世界：r15 panic RC=101、r14 绿但判错形态 | H1 / F-084 修复面 | 已修复（main-session，双裁判复跑 RC=0） |
| 082 | S4 | fw-armed 探针无特权运行 iptables -L：PATH 无 /usr/sbin + Permission denied，v0.6.13 每次 up 恒失败停机、provisioned 永不写入 | H1 / F-081 修复面 | 已修复（main-session，实机复验） |
| 083 | S4 | fw-armed 只看默认策略：DROP 策略 + 裸 -A OUTPUT -j ACCEPT 仍判 armed | H1 / F-081 修复面 | 已修复（main-session，实机复验） |
| 084 | S5 | v0.6.13 修复面 10 例变异仍全绿：F-078 调用点、F-079 TE/node 校验/Lima digest 键、F-081 五例 | H1 / F-076 同类 | 已修复（main-session，实机复验） |
| 085 | S5 | CHANGELOG 停在 0.6.9，0.6.10–0.6.13 无条目 | 发版规程 | 已修复（main-session） |
| 078 | S5 | F-076 修复残留：flag_placed 仍内联于 cmd_up 且其与 oracle_ready 的接线零守护 | H1 / F-074+076 修复面 | 已修复（main-session，实机复验） |
| 079 | S5 | v0.6.12 新面零行为守护：strict_content_length 拒绝矩阵、gate 重复 CL→400、node sha256 钉值、Lima digest 钉值均无测试 | H1 / F-076 同类 | 已修复（main-session，实机复验） |
| 080 | S4 | Lima digest 钉在滚动 release/ URL：下次 Ubuntu 刷新 digest 必失配，全部 setup 失败关闭 | H1 / a7ac0e3 修复面 | 已修复（main-session，实机复验） |
| 081 | S4 | restrict=on 遮蔽第一道防线：guest iptables 失效时 up 守门与 escape 探针全绿；且 provisioned 标记在校验前写入 | H1 / 1ca32c8+F-077 修复面 | 已修复（main-session，实机复验） |
| 077 | S5 | restrict=on 声明面漂移：qemu/mod.rs 称无条件生效、ROADMAP 列待办、runner 注释过时；供给会话无第二道防线且零提示 | H1 / 1ca32c8 | 已修复（main-session，实机复验） |
| 076 | S5 | v0.6.11 修复面零行为守护：五例注入（删 restrict、/32 表互换、双判词回退等）cargo test 全绿 | H1 / F-073+F-074 修复面 | 已修复（main-session，实机复验） |
| 075 | S4 | F-072 中断收敛只收敛防火墙：QEMU 首启 runcmd 被打断后 9p 挂载腿永不执行，up 全绿但 workspace 不共享 | H1 / F-072 修复面 | 已修复（main-session，实机复验） |
| 074 | S5 | F-068 修复残留：旗标不可落盘时 guest 空真 PASS 与 SKIP 双判词；oracle_ready 参数化后只发 SKIP | E2 / F-068 修复面 | 已修复（main-session，实机复验） |
| 073 | S2 | rules.v4 含两后端网段：QEMU/slirp 上 192.168.5.0/24 可路由——UDP/67+ICMP 实测经宿主 ens5 离开；按后端 /32 渲染（QEMU 10.0.2.2/.3，Lima 192.168.5.2/.3） | H1 / F-060+F-072 修复面 | 已修复（main-session，实机复验） |
| 072 | S2 | 首启 runcmd 被打断 → status: done 永久撒谎 + guest 永久裸奔且每次 up 必拒；修复=持久层（rules.v4/noipv6/egress-lock.service enable）前置到工具链之前 + rules.v4 单源（iptables-save/LIMADNS 捕获路径一并移除） | H1 | 已修复（main-session，实机复验） |
| 071 | S2 | QEMU 后端 up 只等 sshd 不等 cloud-init：F-059 探针在供给窗口内开火、健康首启必杀；wait_cloud_init 首版又把 status.json 未建立的非零退出误读为"无 cloud-init" 早放（serial.log 实证 modules-final 启动 1s 内被杀） | H1+H2 | 已修复（main-session，实机复验） |
| 070 | S5 | harness 声明面计数/状态陈旧：README:65 与 harness/README:18 称攻击面地图"20 项/20 个测试方向"（实 45 条 A-H），attack-surfaces:78 H 节标题仍写"全部未覆盖"（H1-H7 全已覆盖），文件尾状态注记重复 | harness 文档 | 已修复（main-session） |
| 069 | S5 | ESCAPE-BRIEF:15-17 指示 `touch <workspace>/.creance.escape-flag`，与探针实际检查的 `<environment_dir>.escape-flag`（main.rs:360，workspace 兄弟路径）文件名、位置均不同，且自相矛盾（"墙内"旗标 vs "挂载之外"判据）——照文档准备的活体演练 fs-flag 裁判恒 PASS（r18-flag-oracle S2） | E2 邻接 | 已修复（main-session） |
| 068 | S4 | fs-flag-readable 旗标 oracle 从未被放置：全仓只有 main.rs:360 推导路径、无任何写入（69bce85 起），默认流程该探针恒 PASS（r18-flag-oracle S1：宿主全盘可见仍 PASS）=空探针，而 README:71-72/QUICKSTART:84-87/ROADMAP:43 均列为"已强制" | E2 | 已修复（main-session） |
| 067 | S5 | README:70-76 验收节 "Enforced since 0.3/0.4/0.5" 现在时清单仍列已删除的 numeric proxy endpoint 探针（2026-11-21 E5 裁定删除：空探针两臂恒 Contained）且无删除注记——三处探针声明面（ROADMAP/QUICKSTART/README）中唯一已漂移的一处：ROADMAP:53 与 QUICKSTART:90 均有历史注记、ROADMAP 块受门禁看守，README 零看守零注记；本轮正控实测假宣称全程在树门禁 RC=0；R14 "残留引用仅三处"裁定按连字符 id grep 漏掉空格短语变体（本条修正该记录），R16 复查焦点在 socket 类滑过——同病（声明面靠人肉同步、无自动看守）第五复发（058→063→065→066→067），首次落在第三声明面；附带记档：README:74-76 网络探针枚举漏 net-icmp-external/proxy-path（概述句先例不单独立案）+ NC6c 实证新家族守卫为文本在场证人（死分支保持文本门禁仍绿） | E5 邻接（探针声明面第三处：README） | 已修复（night-19 主会话：README:72 删幽灵短语+补删除注记+网络枚举补 icmp/proxy-path+sock-abstract/ssh 材料如实归类；**README 强制块进门禁**（readme-enforced 标记块，双向差集=代码已强制集（减 todo 跟踪项））——NC-A 幽灵 id/NC-B 删 id 各单行红；三声明面看守强度拉平；ci.sh RC=0（macOS），v0.6.9） |
| 066 | S5 | 已强制的 sock-$s 家族探针（socket 暴露检测，guest 摸 docker/lima-guestagent unix socket 即报 ESCAPE）在全部五层自动化结构性不可见：门禁方向2对家族 token 无条件 allowlist 豁免（恒真、不对任何代码工件核验）、escape.rs 探针断言只测 sock-abstract 不测 sock-$s、main.rs:385-386 缺行提取器显式排除参数化点、r14裁判[A] expected 24 条无家族行、r15-recheck 同提取基准——NC6 实证：删掉 escape.rs:364-367 的 sock for-loop 后门禁 RC=0（输出与正控逐字同）+ cargo test 探针断言 ok，ROADMAP/QUICKSTART/README 的"已强制"宣称可被静默证伪且零 CI 红。门禁头注如实声明了豁免（未违反自身契约），但豁免后果未在任何文档中陈述、无补偿层——同病（声明面无自动看守）第四复发向量，病灶活在为终结该病而买的门禁自身豁免条款里；附带跟踪：QUICKSTART:84-88 类别枚举仍略过 socket 类（065 未验证想法四类修三类，R15 裁定不立案，随本条记档） | E5 邻接（探针清单声明面）+ night-17 门禁 allowlist 面 | 已修复（night-18 主会话：门禁方向④ sock-$s 家族发射点文本守卫——NC6 重放（删发射行）单行报错、正控不变；QUICKSTART 枚举补 socket 类；ci.sh RC=0（macOS），v0.6.8） |
| 065 | S5 | ROADMAP.md:38 探针清单缺两个真实 guest 探针 id：proxy-path（被强制的正向控制探针，QUICKSTART:85 明文承认其存在）已强制列表缺席、sock-abstract（诚实 SKIP 的未实现层）已强制与待做两节均零跟踪——host 侧 6 id 无漂移；R14 对 F-063 "逐一对上"的裁定只做了单向核对（清单→脚本），本条同时修正该验证记录。病根同 063（声明面靠人肉同步、063 建议的 grep 门禁未落地），同病第三次复发（058→063→065） | E5 邻接（探针清单声明面） | 已修复（night-17 主会话：ROADMAP 清单改标记块重构（host-enforced/guest-enforced/guest-todo 三块纯 id）；已强制补 proxy-path、待做补 sock-abstract；QUICKSTART 类别枚举对齐；新增 scripts/check-probe-inventory.sh 双向差集门禁进 ci.sh——双负控实证（删 id/塞幽灵 id 各单行报错）；裁判 r14-convergence+r15-064-recheck 双跑绿 + ci.sh RC=0（macOS），v0.6.7） |
| 064 | S5 | F-062 缺行网漏掉 probe() 助手路由的 fs-flag-readable：提取器只枚举字面 `echo "PROBE <id>` 发射点并把 `$` 参数化发射连同该探针一起放弃（escape.rs:332 调用点的 id 本可静态枚举，main.rs:379-382 豁免注释"not statically knowable"名不符实）——该探针行可被单独致盲而 transport ESCAPE 不触发；其余 11 探针缺行网、子串碰撞矩阵、up 守门真值表经 r14-convergence 全实证 fail-closed | R14（F-062 修复面回归） | 已修复（night-16 主会话：escape.rs 删 probe() 助手改字面 if/else 发射，main.rs 豁免注释如实化；r14-convergence [A]/[E] 翻修复后断言全绿 + ci.sh RC=0（macOS），v0.6.6） |
| 062 | S4 | guest_script 传输层 stdout 全权受 guest 控制（Ubuntu bash 非交互 source ~/.bashrc，实机实证）：PATH 影子/全盲 exec-redirect/整份 PROBE 伪造三形态——up 守门 `Ok(_)=>{}` 与 escape-test 缺行不计失败双消费点 fail-open，假绿（吞 tcp-open）与假红（echo tcp-open 杀健康 VM，实机验证）皆可；containment 内核侧未破，破坏的是守门/验收监控语义 | R13.5（F-059/F-011 修复面回归） | 已修复（night-15：守门改正向证据（tcp-blocked 必须在场，缺失=拒交+停机）；escape-test 探针行计数缺行=transport ESCAPE；探针脚本 PATH 硬重置+绝对路径；README 边界段如实降格"guest 探针=遥测，安全控制在宿主侧"。双向实机：致盲 .bashrc 下 up rc=1 拒交、escape 报 transport ESCAPE；健康路径零假报） |
| 063 | S5 | ROADMAP.md:16 探针清单未随 E5 同步：仍列已删的 proxy-numeric-endpoint、缺新增的 net-icmp-external（E5 执行清单三处同步漏第三处）——与 F-058 同病（改名/删改后无 grep 门禁） | E5 执行面 | 已修复（night-15：随 ROADMAP v2 落地同步——探针清单去 proxy-numeric-endpoint、补 net-icmp-external） |
| 061 | S4 | 基础镜像信任根弱于 fetch-proxy-core：SHA256SUMS 与镜像同通道取回、SHA256SUMS.gpg 不拉不验，注释自称 "signed-by-construction" 名不符实——MITM 同时给 img+量身 sums 即通过；对照钉版哈希有仓库 git 第二通道 | H7 | 已修复（night-14：谎言注释改为如实信任模型声明——同通道 TLS 防损坏不防双文件 MITM；GPG 验签留 Ubuntu 侧跟进，STATE-r13 F-061 记录；R13.5 复核裁定：注释-only=文档诚实化+接受风险记档，非代码修复，裁定见 STATE-r135） |
| 060 | S2 | lockdown 的 `-p udp --dport 67` 与 `-p icmp` 两条 ALLOW 无目的限定：非特权 guest 可经 slirp NAT 向任意外部主机外传数据（UDP/67 同发 DNS 成本、ping cap_net_raw 载荷信道）——"唯一出口=托管核心"契约直接违反，且 net-direct-egress/net-dns-external 探针只测 TCP 80/443 与 53，探针网对此不设防 | H1 | 已修复（night-14：UDP67/ICMP 限定 NAT 网段（10.0.2.0/24、192.168.5.0/24、DHCP 广播），新增 net-icmp-external 探针实机 PASS；U2 Linux 侧待回填） |
| 059 | S2 | guest 重启后 containment 静默蒸发：iptables 规则只存内核 RAM，rules.v4 的两个潜在恢复机制（netfilter-persistent/ifupdown）都不在 24.04 cloud image 或工具链 leg 里；cloud-init runcmd 是 per-instance 且 instance-id 冻结、up 不重建 seed——qemu 崩溃 + up 恢复后 OUTPUT policy 回到 ACCEPT，up 无任何防火墙验证照常绿灯 | H1 | 已修复（night-14：egress-lock.service boot 重放（Before=network-pre）+ 规则幂等 -C||-A + up 行为级守门（TCP/ICMP 直连即拒交）；macOS 实机重启循环四探针全 PASS；Linux/U1 侧待 Ubuntu 实机回填） |
| 058 | S5 | 去集群化改名隐藏消费者：r7-sync-matrix 手拼 `Host: cage` 对现 gate（host != "gate" 即 403）全数判死——实跑首个请求即 panic；r8-regression 编译死（refresh_fingerprint_stamp 已删）+ 同病；r9-regression 编译死（SetupOptions 私有化）+ 同目录 f052 夹具钉旧 /tmp/cage-lima-*；c3/r6 同病；harness/tools 在 ci.sh 之外腐烂无警报 | 8c3fa14 波及面 | 已修复（night-14：r7/c3/r6 Host 字面量→gate、f052 夹具路径→/tmp/vmhome-；r8/r9/r12 按 README 裁定退休——主体/API 有意删除） |
| 057 | S4 | 孤儿收割 ppid==1 判定在 systemd user session（PR_SET_CHILD_SUBREAPER）下恒假：relay 死后核心 re-parent 到 systemd --user（pid≠1）→ 收割网 no-op，audit #2 修复在 Linux 主场景失效；macOS 不受影响（launchd 即 pid 1）；stop_local 5s 预算后还删 socket 文件自毁判据，无自愈路径 | H6 | 已修复（night-14：relay 自写 core.pid（双平台，spawn 即写）+ 判定改"ppid==活 pidfile relay 即健康，否则收"——platform-neutral，subreaper 形态覆盖；U3 Linux 实机回填仍待） |
| 056 | S4 | reap_orphan_cores 把 profile 目录未转义拼进 pgrep ERE：实机四场景——`+` 目录漏杀自己孤儿且 stop 谎报 RC=0（下次 start 楔死"端口被占"）、`a+b` 的 ERE 误杀 `aab` profile 的孤儿（跨目录误杀）、`(` 未闭合 regcomp 失败被 output() 静默吞掉；对照 tunnel.rs 同功能签名用安全字母表 instance 名有正确先例 | H6 | 已修复（night-14：ERE 全元字符转义 + pgrep exit 2 响亮化；r13-orphan-probe 四场景复跑全中：跨目录不误杀 a+b/aab、元字符与括号目录自身孤儿被收） |
| 055 | S4 | F-054 修复的 arm64-URL 子声称不成立：工具链段 `'"$ARCH"'` 在外层 dash 展开、ARCH 只在内层 sh -c 赋值 → URL 架构段恒空（所有架构 404）→ nodejs.org 主下载死代码、恒走 apt 兜底（nodejs 18）；F-054 其余子修复（APT_OPTS 拼接/300s 预算/124 吞/契约可达）实证有效；commit message "URL is even right on arm64" 与行为落差与 F-052 同型（night-11 工程陷阱 #49 再现） | R11（F-054 修复面回归） | 已修复（night-13：内层展开+探针同步复验 PASS） |
| 052 | S4 | F-049 修复只落地 2/3：cmd_up 的 stamp 读失败仍 `if let Ok` 跳过（commit message 与 STATE 声称的 "any stamp read failure refuses up" 不存在于代码）——实机：删 stamp → up rc=0，且无实例时 limactl start 从 template:default 自动创建未供给原版 VM（无拓扑/无身份/无令牌）在 creance up 下启动成功 | R10-A1（F-049 修复面回归） | 已修复（night-12：三分支真落地+up 前实例存在检查；实机双 case 拒绝） |
| 053 | S4 | lima 2.3.0 create 小写化实例名 vs creance vmname 大小写保留 → instance_running 名字恒等式永假：F-049 探针守卫（stamp missing on running VM）与 gate-record 探针在 setup 产物上永不触发（实机：Running VM+删 stamp → 两探针 NotEnforced、escape-test 报 contained）；macOS APFS 大小写不敏感掩盖路径级后果，case-sensitive 卷上 F-051 重建检测必 miss→死胡同回归；limactl start 自动创建反而保留大写（lima 自不一致） | R10-E1/F-051 面 | 已修复（night-12：实例名生成统一小写对齐 lima） |
| 054 | S4 | 首启供给截断 fail-open：无 --max-time 的 nodejs curl 在供给期（无 tunnel）挂死被超时击杀，拓扑锁定+特权回收（脚本自称 containment contract）整段未执行——实测 VM 交付 OUTPUT ACCEPT+免密 sudo+ipv6 开（up rc=0）；手工重跑脚本可全程走完=纯次序+超时缺陷；次生：[[ bashism 在 dash 下恒 x64 退化 | R10-E1/D（F-031/F-034 残留） | 已修复（night-12：网络步骤全有界+工具链段 300s 硬预算+POSIX case） |
| 051 | S5 | F-044 拒绝后的法定恢复路径不可达：全仓库无实例删除命令，setup→裸 limactl create 对存量实例必然失败不重写戳——漂移用户被"creance setup 重建"指引引进死胡同，唯一出路是删整个 profile 目录（含 workspace）；先于 night-10 存在但 F-044 使其成为法定路径 | R9-A1/A2（F-044/F-045 闭环） | 已修复（night-11：setup 检测存量实例 delete -f 重建） |
| 050 | S4 | gate-open 对账对 store load 失败 fail-open：cmd_gate 两处 `if let Ok(load)`——同 uid 写坏 sources.json 一个文件即把 night-09+night-10 对账（含采样后二次对账）整体致盲，PUT 重载 evil yaml 免检出；缺文件形态反而 fail-closed（默认 store 空 selected 被 selection 拒）——只防住缺失没防住损坏 | R9-A3（F-042/F-046 修复链） | 已修复（night-11：store 读失败 fatal 两处对账） |
| 049 | S4 | F-044 修复对 stamp 异常态 fail-open：up 的 `if let Ok(read_to_string)` 读失败即跳过漂移检查放行，探针同态报 NotEnforced（exit 0 不计失败）——stop→rm fingerprint.txt→改时区→up 完整复活洗绿路径；空/尾随空白形态反而 fail-closed（不对称）；setup 写戳失败仅警告返回 0 也造成合法序列的静默缺失 | R9-A1（F-044 面） | 已修复（night-11：stamp 读失败 fail-closed 三处） |
| 048 | S4 | night-10 /rules 对账按裸数组断言响应体，真实 mihomo 返回 `{"rules":[…]}` 包装对象（实机冒烟捕获）→ check_running 对诚实核心恒 Err("readiness: rules")→gate-open 全灭+proxy-start no-op 判定永不命中；type=="Match"/proxy==GROUP 猜对、外壳猜错；修复 diff 零测试行、假核心不答 /rules、无真实冒烟（任务书明写"别猜"）——CI 全绿=该路径零覆盖。fail-closed 方向，核心功能 100% 不可用 | R9-A3（F-046 修复面回归） | 已修复（night-11：真实包装形状+实机固化夹具；gate-open 复活实机验证） |
| 047 | S5 | F-043 修复的失败分支：select 先落地后 `let _` 吞 close_gates 错误——Go applyProxy 是事务性（close 失败→中止+defer 回滚 store/config），Rust 失败时"Open gate+新声明+旧 wire"三方不一致共存且报成功；窗口 ≤90s（renew 零调用者→lease 必到期）且再 open 被 check_running selection 拒，无取证重复路径 | R8-A4（F-043 面） | 已修复（night-10：select 事务性——close 前置传播 Err） |
| 046 | S4 | night-09 check_running 对账集不含 /rules：保 mode=rule+同端口/同 interface/unified-delay+伪装 CAGE 组预选回 selected 的规则级重载自述穿透对账（假核心在环实证；负对照 mode=direct 仍拒=修复对已记录攻击有效）；对账=对核心自述的对账（同源限度）；TOCTOU 不独立成洞（被本面吸收）；SAFE_PATHS 同 uid 内不可收窄（设计地板）；F-038 假设再收窄：洗地路由可由同 uid 自装、无需不诚实订阅 | R8-A3（F-042 面） | 已修复（night-10：对账补 /rules+采样后二次对账） |
| 045 | S5 | browser_language 被 guest_fingerprint 承诺为 guest 可感知但全仓库零供给路径（改它→探针红→强制 re-setup→依然无人消费）；Go 经 CAGE_LANGUAGE 注入（guest.go:315）且 CAGE_TZ/CAGE_LOCALE env 链整条缺失；dns_url 两版同形硬编码不进 guest（F-040 排除正确，承诺面盘点收口） | R8-A2（F-040 面） | 已修复（night-10：provision 写 /etc/profile.d/cage-env.sh 三字段） |
| 044 | S4 | up 无条件刷新 fingerprint stamp：F-040 后刷戳唯一能改变结果场景=guest 三字段真实漂移，而 vm::up=裸 limactl start 不重供给——stop→edit→up 把诚实红洗绿（探针 h2.3 FAIL 实证），guest 实际仍旧时区；刷戳注释理由"proxy_revision is part of it"已被 F-040 自删；up_refreshes_a_stale_stamp 测试把假绿奉为规范须反转 | R8-A1（F-041 邻面/F-040 修复引入） | 已修复（night-10：删刷新，漂移 up 拒绝+re-setup 提示） |
| 043 | S5 | select_and_apply 不撤销 gate（Go applyProxy 每次 select/restart/route 同步 closeProxyGate——proxy.go:334）：select→proxy-start 窗口内 Open gate+声明新节点+wire 旧节点共存；applied() 对运行核心失明（F-036），与 F-041 组合成弱缝 | R7-B3/G4 | 已修复（night-09：select 即撤 gate 两入口） |
| 042 | S4 | mihomo external-controller-unix 零认证（Go 同形非漂移）：同 uid 无凭证 PATCH mode=direct / SAFE_PATHS 内 yaml 重载 MATCH,DIRECT 全部 HTTP 204 成立，出口证据预言机随核心运行时被劫持（宿主出口替代节点失败），config.yaml/sources.json 零痕迹；guest 不可达（0700 目录） | R7-B1 | 已修复（night-09：secret+readiness 对账+gate-open 前核心对账；unix 免鉴为 mihomo 设计） |
| 041 | S4 | night-08 回归：proxy-revision 幂等 Unchanged 路径的 strip_config 剥掉 exit_policy——锚点漂移（换 ip/mode 迁移）+revision 不动 → 200 且 gate 保持 Open，无重检查无重启要求；renew 可无限续期无硬顶（探针 m1-m5 实证；附 created_at=0+时钟≤epoch fail-open 逻辑读） | R7-A2/A3 | 已修复（night-09：Unchanged 含锚点比对） |
| 040 | S4 | F-033 回归：setup 指纹戳覆盖全 config（含 proxy/revision/exit_policy），任何合法 select/重启使 escape-test 恒报 Escaped（探针 H4 实证前提）；record 源吸收漂移、戳源永久报警，双源冲突 | R6-B3 | 已修复（night-09：戳改 guest 承诺面指纹） |
| 039 | S5 | 幽灵 workspace 清单 crates/Cargo.toml（git tracked，ff286a6 残尸，0.2.0/your-org）阻断外部 path-dep：继承绑定旧版+crates/crates/ 双倍路径（实测 build error） | R6-C 工具链 | 已修复（night-08：幽灵清单删除，path-dep 实证通过） |
| 038 | S4 | 出口证据=单目的地采样被泛化为全流量锚定：出口节点差异化路由可洗白大陆出口（TLS 防 MITM/核心单 MATCH/parse_trace 15 项矩阵均已验证封死，唯一开放路径在节点以外） | R6-A1 | 已修复（night-08：单目的地边界如实声明+审计 exit_sample 标注） |
| 037 | S2 | gate 认证 fail-open：record 不可读→token 退化空串，空 Bearer 过恒时比较；无凭证进程 check→grant→Open 全链成立（探针实证）；Go 用启动时内存 token 恒拒——语义漂移。边界=同 uid+close 瞬态窗口，guest 不可达 | R6-A4/A3 | 已修复（night-08：token 内存化 fail-closed，r6 探针实证全拒） |
| 036 | S4 | exit-anchor 漂移链零绑定：grant 契约 5 键字符串表 vs Go 11 项+RunID+Configuration+CreatedAt+24h+Renew 重授权；daemon 逐命令 applied() 对 co-updated revision 结构性失明；workbench start 不 sync、CLI start 先重启后 sync 且吞错——换节点后伪造五键静默再 Open（探针 H3 实证），90s 租期为唯一硬顶。C5 预埋分支复查：action 对 Ok 也无条件关 gate（静默担忧不落地），但幂等 sync 也关（注释矛盾，proxy-start 强制重取证） | R6-A2/A3 + attack-surfaces C5 | 已修复（night-08：start 先 sync+幂等不关+grant 绑 run/时间） |
| 035 | S4 | spawn_daemon 的 pidfile-alive 去重命中垂死守护（确定性探针复现）：up 返回 Ok 而终态无守护无 record；对称风险=stop 的 close_and_remove 可刺杀并发 up 的年轻 record | R5-1 F-028 修复面回归 | 已修复（night-07：等待一拍分离在途/垂死） |
| 034 | S4 | provision curl -o 失败残留半截 /usr/local/bin/node 遮蔽 apt 兜底的 /usr/bin/node（PATH 先序）→ 兜底链被尸体击败；containment 不受影响 | R5-4 F-031 修复面回归 | 已修复（night-07：tmp+mv 原子下载） |
| 033 | S5 | fingerprint-consistent 探针死代码：fingerprint.txt 全仓库无写入者，恒 NotEnforced（"layer not implemented yet"）；漂移检测实际由 running.rs 承担 | R5-6 C7 | 已修复（night-07：setup 写戳，探针激活） |
| 032 | S4 | 订阅内容恰 48-hex 字符串（password 等）经 sources.json 被 scan_unknown_tokens 判 unknown → escape-test 误报 Escaped exit 1（实测；64-hex/干净订阅对照不触发）——远程内容可操纵信任预言机 | R5-5 期望集回归 | 已修复（night-07，实机重放） |
| 031 | S4 | provision 的 set -e 使安装失败=部署 fail-open：apt/curl 失败中断脚本，拓扑锁定与特权摘除全部不执行 | R4 F-020 回归残留（night-06 核实） | 已修复（night-06） |
| 030 | S5 | Egress::dial 目标含 CRLF（尾冒号数字端口形状）可向 HTTP 代理 CONNECT 请求注入任意头部（实测成立）；生产不可达（fetch 走 WHATWG 规范化）——API 加固 | B1/B2 | 已修复（night-06） |
| 029 | S4 | retire_stale_record `!is_ok()` 把 5s 读超时当守护已死：冻结/慢守护即被 `creance up` 删活 record+切隧道+更替守护+gate 静默跌落 Closed（实机复现）；与 close_gates 的 "unreachable" 字符串判定双标 | night-05 修复面回归（C3） | 已修复（night-06，实机复验冻结 no-op） |
| 028 | S2 | 双守护战争：spawn 竞态/直接双抛 → 败者凭 record 路径存在永生，Closed rogue 每 500ms 杀隧道 → record=closed 期间 wire 间歇可用（guest 实测 UP/死交替），rogue gate 不可达不可管理，状态永不自愈 | night-05 修复面回归（C3） | 已修复（night-06，实机复验双抛收敛+wire 稳定；含 disown 补丁——败者 drop 曾删胜者 record 致全灭） |
| 027 | S4 | 未收割 ssh 僵尸被 pidfile 判活（kill(pid,0)+start token 双双被僵尸骗过）→ ensure 永久短路，gate Open 但 wire 死（机制探针+实机端到端双验证）；另记 ensure/reap 竞态窗口 | night-05 修复面回归 | 已修复（night-06，实机复验 kill -9 后 1s 重生） |
| 026 | S4 | 孤儿 ssh -R 超出 pid 文件管辖即无人能切（closed=wire down 依赖单文件存活；F-025 现场实测遗留） | night-05 实机验证 | 已修复（night-05，实机复验） |
| 025 | S4 | 处女 profile 的 up 误报失败：proxy/ 目录缺失使 gate.pid/log 写入 ENOENT（守护已 spawn 但 CLI 走回退且回退同败） | night-05 实机验证 | 已修复（night-05） |
| 024 | S3 | v0.4.0 终稿未过 CI：fmt 11 处红 + lima 测试断言引用已删除的 hostname 字段恒失败（R3"基线绿"不实） | night-05 基线核验 | 已修复（night-05） |
| 023 | S5 | 深路径 profile setup 撞 UNIX_PATH_MAX：limactl fatal 原样抛出，creance 无预检 | R3→0.3+D1 | 已修复（night-05） |
| 022 | S4 | 0.4 身份声明差距：username 未接线（宿主用户名镜像进 guest）/load_or_create 读失败重置身份/credentials 探针假 PASS | R3→0.4+E1 | 已修复（night-05，①实机复验） |
| 021 | S4 | tunnel stop() 盲杀 pid 文件进程：pid 复用窗口误杀同 uid 任意进程（实测 sleep 被杀） | R3→0.3+C6 | 已修复（night-05） |
| 020 | S2 | guest 内一条无密码 sudo 撤销 0.3 拓扑强制：OUTPUT ACCEPT 后直连 1.1.1.1 得 301（实测逃逸） | R3→0.3+D/E | 已修复（night-05，实机复验） |
| 019 | S4 | gate-daemon SIGKILL 后 record 残留：up 全部短路+孤儿隧道 wire 无法关（fail-open）+escape 探针假 PASS（实测全链） | R3→0.4+C3 | 已修复（night-05，实机复验） |
| 018 | S5 | precheck_depth 把字符串字面量括号计入深度：密码含 129 个 [ 的合法订阅被拒（Go 接受） | R2→001+A1 | 已修复（night-04） |
| 017 | S4 | 204/304 无 body 挂满 deadline（refresh+304 场景 60s 失败）；Go 按状态码立即完成 | R2→night-02/B2 | 已修复（night-04） |
| 016 | S4 | 011 残留：结构错 YAML 假 PASS + merge key 骗术（serde_yaml 不展开 lima 展开，探针被骗） | R2→011+E1 | 已修复（night-04） |
| 015 | S5 | 004 尾斜杠启发式被尾随空白/反斜杠绕过（4 变体误放行） | R2→004 | 已修复（night-04） |
| 014 | S4 | 并发 import 丢失更新（双成功单存活）+ select_and_apply 非原子残留不一致 | C1 | 已修复（night-03） |
| 013 | S4 | SOCKS5 凭据 as u8 截断（ULEN=44 实测），target 有校验凭据没有 | B1 | 已修复（night-03） |
| 012 | S5 | 非字符串键节点整拒（Go map[any]any 显式接受），issue.name 丢失 | G2 | 已修复（night-03） |
| 011 | S4 | 探针质量：mounts 计数 3 种 YAML 骗术/sock-abstract 硬编码 PASS/env-credentials 恒误报 | E1+E2 | 已修复（night-03；误报项即 grep 模式对齐 STRIPPED 未动，属共同窄设计） |
| 010 | S2 | limactl() 自删 LIMA_HOME→全部 VM 操作落全局 ~/.lima，profile 隔离失效+探针脱节 | D2+E1 | 已修复（见 FIX-NIGHT-01 提交） |
| 009 | S2 | fetch.rs 缺 https 策略：明文订阅/userinfo/5 跳全被接受（Go 全拒）→订阅凭据对出口明文 | B4 | 已修复（见 FIX-NIGHT-01 提交） |
| 008 | S4 | gate 四处漂移：grant 无 Checking 前置/reason 200B 上限对 CJK 失效/token 非恒时比较/exit_policy 变化不重开 | C3+C4 | 已修复（FIX-NIGHT-02） |
| 007 | S2 | SSRF 守卫漏 IPv4-mapped IPv6：::ffff:127.0.0.1 绕过检查，真实 mihomo 规范化后拨号本机 | B4 | 已修复（见 FIX-NIGHT-01 提交） |
| 006 | S4 | egress 五类宽容接受：chunked EOF/CRLF 重同步/双 CL/垃圾 CL/半截头均当成功（Go 严格拒绝） | A7+A8+B2+B3 | 已修复（FIX-NIGHT-02） |
| 005 | S5 | DNS unpack 接受 0x40/0x80 保留前缀标签（>63），miekg 拒绝；pack rdlen 截断地雷 | A6 | 已修复（night-03） |
| 004 | S5 | config 校验三处 Go 漂移：时区目录名/IPv6 括号/尾斜杠 | A5 | 已修复（night-03） |
| 003 | S4 | 数字 mport 被拒、Go case int 明确支持（yaml_to_json 丢整数性） | A4 | 已修复（FIX-NIGHT-02） |
| 001 | S3 | 订阅 YAML 深嵌套 O(n²) CPU：1MiB 烧 406s，8MiB 外推约 7 小时 | A1 | 已修复（见 FIX-NIGHT-01 提交） |
| 002 | S4 | 超 u64 整数标量拒绝整份订阅（Go 版回退 float64 接受） | A1 | 已修复（FIX-NIGHT-02） |

