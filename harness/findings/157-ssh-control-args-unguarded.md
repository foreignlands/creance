# FINDING-157: 传输层的 `ControlMaster=no`/`ControlPath=none` 无守护——变异 r7-q1 全绿；ssh 也不带 `-F /dev/null`，宿主 ssh_config 的未覆盖关键字仍然生效

- **编号**: 157
- **严重度**: S5（测试面缺口 + API 加固判断；宿主用户可信，故不升 S2/S4）
- **攻击面**: C3/N8 传输层（`apply_ssh_options`，084e1ca）
- **发现时间**: 2026-12-14T01:12Z
- **发现者会话**: r7 夜审（变异 r7-q1 + 源码审查）
- **状态**: 待修复（补钉即可；`-F /dev/null` 判定为可选加固）

## 复现（必须）

```sh
REPO=/Users/shenyiyu/Documents/devin/creance-audit \
  sh harness/tools/r24-delta-03c4490/runs-r7.sh r7-q1
# 变异：crates/creance-vm/src/vm.rs 的 apply_ssh_options 里删掉
#   .arg("-o").arg("ControlMaster=no")
#   .arg("-o").arg("ControlPath=none")
# 输出（evidence/out-r7-q1.log）：
#   [r7-q1] test result: ok. 117 passed; 0 failed ...（creance-vm 全库绿）
```

- **期望**: 这两个 `-o` 是 N8 语义的承重墙：F-151 的分析写明「已建立的多路复用连接不会重读 authorized_keys」——一旦 ControlMaster 复用回来，root 钥匙文件/PermitUserRC 的每次连接新鲜性失效，而且 feed_script 「到点杀宿主侧 ssh」的预算语义在共享连接上也会变（杀掉的是新的 ssh 客户端，连接还活着）。vm.rs 自己的注释（“no control sockets”）把它当作不变式。
- **实际**: 整个 creance-vm 测试库对这次删除全绿。`-o 先读到的说了算` 的纪律使这两个参数成为唯一防线（宿主 `~/.ssh/config` 里一句 `ControlMaster auto` 即可让它们复活——前提是这两个参数先被删）。

## 同面审查：ssh 没有带 `-F /dev/null`

`guest_command` 与 serve 的 `guest_exec` 都不传 `-F /dev/null`：宿主用户的 `~/.ssh/config` 与 `/etc/ssh/ssh_config` 里，命令行未用 `-o` 覆盖的关键字仍然生效——`ProxyJump`/`ProxyCommand`、`SendEnv`（配合客体 sshd 的 `AcceptEnv LANG LC_*`，LC_* 进得去命令环境）、`SetEnv`、`PermitLocalCommand`/`LocalCommand`、`Match` 块。**判断**：宿主用户在威胁模型里可信，guest 无法写宿主的 ssh 配置（workspace 挂载不覆盖它），这些关键字不能变成 guest→hook 的通路；`SetEnv` 注入受服务端 `AcceptEnv LANG LC_*` 限制，产品脚本只看固定标记行/退出码，本地化输出不进判定。结论：不立案为漏洞，`-F /dev/null` + `-o SetEnv=` 作为一次性钉死可顺手做。`strip_env` 清的是宿主侧进程环境（代理变量、凭据、LIMA_HOME 等 16 项），ssh 本不转发任意环境，够用。

## 根因猜测

N8 批次的守护测试钉的是「脚本/探针不读启动文件」（文本钉 + 执行测试），`apply_ssh_options` 的连接形状只进了注释，没进测试。

## 未验证想法

- 变异后接一个真 `ControlMaster auto` 的宿主 config 做行为验证——需要动宿主 ssh 配置，没做（也不该做）。

## 建议修复方向（供第二天的人参考，非结论）

把 vm.rs 里「transport 形状」钉测试（`the_transport_shape` 之类）补两行：ControlMaster=no、ControlPath=none 必须在 `apply_ssh_options` 的函数体里；顺带评估 `-F /dev/null`。
