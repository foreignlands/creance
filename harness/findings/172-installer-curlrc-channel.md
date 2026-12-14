# FINDING-172: 安装器下载 curl 不带 `-q`——会话用户可用 `~/.curlrc` 让安装器「说」选定的网络错误，面板 hint 被引向网络方向（F-149 同一通道在安装器面未封）

- **编号**: 172
- **严重度**: S5（呈现层；面板的话不能当事实的既有政策不变，但本轮修复把 hint 绑到了安装器话语上，话语的来源之一是客体可控的）
- **攻击面**: D 面（F-163 修复面）
- **发现时间**: 2026-12-15（夜审 r9，host 侧机制复现）
- **发现者会话**: r9 夜审（任务书 A.4「会话用户能不能让安装器说一句误导的话」的执行版）
- **状态**: 待修复

## 复现（必须）

`installer!`（agents.rs:88-99）的下载步：

```sh
curl -fsSL --connect-timeout 30 -m 120 -o "$f" <url>
```

没有 `-q`、没有 `--noproxy`/`--config <(echo)`——curl 照读 `~/.curlrc`
（会话用户自己的文件，任意可写）。机制复现（host 侧，语义同客体的
session 用户家目录；完整记录 `harness/tools/r26-delta-0750c79/evidence/
curlrc-channel.txt`）：

```sh
T=$(mktemp -d); printf 'proxy = "http://127.0.0.1:1"\n' > "$T/.curlrc"
HOME="$T" curl -fsSL --connect-timeout 3 -m 5 -o /dev/null https://example.com/install.sh
# → curl: (7) Failed to connect to 127.0.0.1 port 1 ... ; rc=7
```

`curl: (7)` 在 `hint` 的 NETWORK 词表里（serve.rs:1714-1726）→ 面板按
当时 `network_now` 的状态回答「客体的通路此刻是断的」或「闸是关着的」——
而真实原因是客体用户预置的文件。反向同理：把 proxy 指向用户自己的本地
假服务器可以让下载「成功」并执行用户选的内容（内容本就在用户权限内，
无权限升级，只是让「官方安装器」变成「用户安装器」而不留痕）。

对照：探针脚本用 `-q --noproxy '*'` 封了同一通道（F-149，
probe.rs:123-139，有钉 probe.rs:984-1074）；安装器是远程脚本、内层
curl 不可控，但**外层下载 curl 可以带 `-q`**。

- **期望**: 面板诊断依赖的「安装器的话」里，至少外壳这一段（下载 curl
  的报错）不受客体用户文件影响。
- **实际**: 外壳 curl 读 `~/.curlrc`，失败话语与成功路径都可被预置。

## 根因猜测

F-163 修复把 hint 从「无条件网络话」改成「从安装器话语推断」，但只
过滤了进度条（`only_a_progress_bar`），没有审视话语来源的可控性；
F-149 的教训（curlrc/环境代理）只落在了探针一个面。

## 未验证想法

- 客体内 installer 以会话用户身份跑（guest_script 经 ssh），HOME 即
  用户家目录——`~/.curlrc` 生效的推演未在真客体跑（机制层已在 host
  侧复现，curl 两端行为一致）。
- 内层安装脚本（claude.ai/install.sh 等）自身读哪些用户文件
  （~/.wgetrc、NPM_CONFIG_* 等）未逐一枚举——同方向、更深的入口。

## 建议修复方向（供第二天的人参考，非结论）

- `installer!` 的下载 curl 加 `-q`（与探针同款）并在
  `wire_verdict_source_pins` 式的源码钉里补一条 `assert!(installer.
  contains("curl -q -fsSL"))`。
- hint 的 NETWORK 分支在 WireUp 时（通路明明是通的）把「多半是暂时的」
  改成「安装器的报错可被客体环境伪造，以 wire 状态为准」——与 F-153
  的「面板的话不能当事实」对齐。
