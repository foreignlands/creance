# FINDING-151: F-149 的修复在真实通道上可被绕过——登录 shell 的 rc 文件与 ~/.ssh/rc 都能替客体作答；「同 uid 控制不了脚本环境」的缓解不成立

- **编号**: 151
- **严重度**: S4（升级自 F-149 的 S4：缓解不成立 + 新增通道级 DoS 与「containment 保证」伪造面；不升 S2 的理由见尾注）
- **攻击面**: C3/B1（F-149 修复面 1ff2642 的残留）
- **发现时间**: 2026-12-13T15:30Z（主会话实机坐实 23:17 本地；本会话独立扩入 authorized_keys/chsh/parse_verdict 分析）
- **发现者会话**: r6 夜审（主会话发现并交证据，本条为独立判断与扩展）
- **状态**: 待修复（主会话修复中：login shell→/bin/sh、每次开机重放 PermitUserRC no、parse_verdict 矛盾标记不采信——未提交，不在 d85d6c0）

## 复现（必须）

主会话已在真实客体上坐实（`/tmp/creance-j1-1213/evidence/after-bashrc.log` + `after-bashrc.sh`，加固后的 PROBE_SCRIPT 与真实 AUDIT 按产品方式送达）：

1. **~/.bashrc（会话用户自有文件）**：客体登录 shell 是 /bin/bash，Ubuntu 的 bash 对 sshd 起的**每一个非交互命令**先读 ~/.bashrc——实测 `sh -s`、`sh -c`、`bash -s`、`bash -c` 四种形式都先执行了它。rc 文件 `exec` 到替身后：加固过的探测脚本答 `creance-wire-probe v1 route`，工具链审计答「什么都不缺」（只有 audit-end 行）。真实命令**整个被吞**（全吞形态，不产生矛盾行）。
2. **~/.ssh/rc**：sshd 的 `PermitUserRC` 默认 yes（供给未配置 sshd），rc 在命令之前运行，其 stdout 先于命令输出；`parse_verdict` 取第一条带标记的行（`find_map`）——先打一行假 `creance-wire-probe v1 route` 即压过真实的 `coredown`（主会话实测输出顺序：假 route、SSH-RC-RAN、真 coredown）。

- **期望**: F-149 的不变式「nothing the session user can write answers for the guest」在真实通道上成立。
- **实际**: 两个会话用户自有文件都在每次宿主→客体调用前拿到话语权；提交信息与 CHANGELOG/OPEN-ITEMS 里「同 uid 进程控制脚本环境的途径在真实通道上够不到（ssh 不带登录 profile）」**被证伪**（bash 的 sshd 特例先于任何 profile 逻辑）。

## 各自能伪造什么 / 不能伪造什么（独立判断）

能伪造（＝一切走 ssh 通道的客体答复，rc 代码先于命令运行）：
- wire 探测 verdict（route/noroute/coredown/nomaterial）→ 工作台 wire=ready 说谎；假 `route` 还可拨弄自愈预算（3 次/授权）。
- 工具链审计（缺→不缺、不缺→缺）→ `up` rc、toolchain-missing 记录、/api/status 呈现，双向。
- serve 的 Agent 检测/安装/启动结果——安装可被吞掉并回「成功」（成功但什么都没装）。
- `creance escape-test` 的全部客体答复（cmds/vm.rs:186 走同一通道）——escape 套件的 verdict 可按需伪造（与 F-011/F-016 的「探针是客体的话」一脉）。
- up 时段的 egress verdict（gateprobe）——伪造「无直连」可在 QEMU 上给 `mark_provisioned` 铸造 EgressVerified 验证；macOS 上是 no-op，但 up-gate 绿灯本身可被伪造（containment **保证**被击穿；**强制**本身不动——iptables 是 root 态，撒谎不改变它）。
- 通道级 DoS：rc 可 `exec sleep 999` 让**每一次**宿主→客体调用（探测、推送、检测、escape、up 的 sync_guest_gate、oauth、gate-open 的 tz 写）永久挂起或失败。

不能伪造：
- 从不过 ssh 通道的东西：宿主侧 gate 状态机、token、证据记录、宿主本机的核心存活采样（loopback TCP）、租期/硬顶计时。
- 客体里 root 态的**事实**（iptables 规则、/usr/local/bin 文件、/var/lib 章）——能对业主**隐瞒**，不能改变。
- 真实连通性：伪造 verdict 造不出通路，只能掩盖「强制已坏」的事实。

## 「登录 shell→/bin/sh + 每次开机重放 PermitUserRC no」修法够不够（独立判断）

覆盖两条已坐实路径（dash 对 sshd 非交互命令不读任何 rc；PermitUserRC no 压掉 ~/.ssh/rc），但有四个缺口，按重要性排：

1. **authorized_keys 强制命令（未覆盖；已在我的 FRESH 实例上实机坐实，evidence/vm-probe-r6.log）**：`~/.ssh/authorized_keys` 是会话用户自有文件（lima 写入的 `ssh-ed25519 … lima` 一行，0644），在 lima 键行前加 `command="echo FORCED-BY-AK;"` 后，**fresh 连接**上 `ssh … 'echo hello'` 的回答是 `FORCED-BY-AK`——强制命令**替换**了请求的命令，PermitUserRC、登录 shell、PATH preamble、parse_verdict 矛盾检测全部无效（全吞形态）。Ubuntu 24.04 的 OpenSSH 9.6p1 没有 `DisableForcedCommands`（9.8+）。注意：limactl shell 复用 ControlMaster 套接字——已建立的多路复用连接不会重读 authorized_keys，所以只有**新建连接**才会中招；serve 的 guest_exec 每次 spawn 自己的 ssh（fresh），正是会中招的形态。耐久修法：供给时把 `~/.ssh` 与 `authorized_keys` 改为 root 属主并锁定、每次开机重放（本实验未验 root 属主下 StrictModes 的接受度——通行做法）。
2. **开机中途 chsh 回卷（已实测：封死）**：在我的 FRESH 实例上 `passwd -S` 显示账号密码锁定（L），`chsh -s /bin/bash </dev/null` → `chsh: PAM: Authentication failure, rc=1`——会话用户改不回自己的登录 shell，修法的这一腿是稳的。
3. **parse_verdict 矛盾不采信只防「加行」不防「全吞」**：替身若 `exec` 换身，真实标记行根本不出现，矛盾检测空转（after-bashrc 的替身恰是全吞形态）。作为纵深可以，不能单独依赖。
4. **环境注入残留（低危；pam 腿已实测为净）**：本实例 /etc/pam.d 只读 /etc/environment 与 /etc/security/pam_env.conf（均 root 所有）——`~/.pam_environment` 不被读。`~/.ssh/environment` 默认 PermitUserEnvironment no，安全。`~/.config/environment.d` 只影响 systemd user 单元（同 uid，无新特权）。`AcceptEnv LANG LC_*` + 客户端 SendEnv 使 LC_* 进入调用环境；产品脚本只看退出码/固定标记，未见解析本地化输出——判低危，未逐项穷尽。

## 根因猜测

通道的信任模型把「命令经 sshd 进入」误当「环境不可塑」：sshd 以**登录 shell** 包裹每条命令，而登录 shell 及其 rc、authorized_keys 的 command 选项、PermitUserRC 都是会话用户可写或默认放行的。真正的不变式应当是「宿主→客体调用的执行环境全部由 root 钉死」（PATH preamble 是第一步，shell/sshd/authorized_keys 是剩下的）。

## 未验证想法

- ~~authorized_keys 强制命令端到端~~——已做，成立（见上）。
- 我的实例的 authorized_keys 是 0644 且组可写，sshd 照样接受 command= 行——StrictModes 对该文件的容许范围比预想宽，root 属主方案仍需验证 StrictModes 接受。
- `Match User` + `PermitTTY no`/`DisableForwarding` 一类收紧对 lima 自身功能的影响未评估。
- QEMU（Linux）后端同通道（ssh 127.0.0.1）同构，推测同样成立，未实测。

## 建议修复方向（供第二天的人参考，非结论）

三件套缺一不可：登录 shell 钉 /bin/sh（开机重放）＋ PermitUserRC no ＋ authorized_keys root 化。parse_verdict 矛盾检测保留为纵深。凡「客体的话」进入宿主判定（escape/egress/audit/probe），文档明示「在客体已被同 uid 进程污染的前提下只能保证强制、不能保证判定」。

## 严重度尾注

不升 S2 的理由：伪造需要的全部前提是「客体里已有会话用户代码」——那是 containment 被穿透之后的场景；伪造不能制造新通路、改不了 root 态强制，损害集中在呈现/保证层与可用性（通道 DoS）。但若威胁模型取「把不受信网页/终端交给外部 agent」（同事试用档），呈现伪造正是主场景——SUMMARY 的档位判词据此下调。
