# FINDING-163: 面板安装器失败呈现——误导性提示无条件追加、只回显最后一行 140 字符、goose 在 arm64 上结构性装不成仍照常提供

- **编号**: 163
- **严重度**: S5（呈现/可用性；无安全语义）
- **攻击面**: D 面（F-153 修复面）
- **发现时间**: 2026-12-15（夜审 r8；现象为主会话 12-14 夜实机量到）
- **发现者会话**: r8 夜审（范围 D 立案）
- **状态**: 待修复

## 复现（必须）

代码（行号按 0750c79）：`crates/creance/src/serve.rs:1046-1072`——

1. `Ok(out)` 且失败时，取 stderr（空则 stdout）**最后一个非空行的前 140 字符**
   作为 `{tail}`，无条件拼上
   `→ 检查 guest 出口连通性（节点是否已应用并启动核心）`。
2. 提示语对**任何**失败原因都一样：出口真断了、arm64 上没有 bzip2、
   安装地址返回网页、tar 解包失败——全部被告知「检查出口连通性」。

实机日志（真出口、闸开着、wire=ready、guest https=200 的前提下的三次失败，
证据副本 `harness/tools/r25-delta-0750c79/evidence/`）：

- `after-install-kiro-opencode-goose.log`（第一次）：kiro 失败，tail 只有
  `❌ Installation failed. Cleaning up...`（此时网络是通的，出口连通性
  没有问题）；opencode 失败，tail 是 curl 进度条碎片 `##O#-#`——**连失败
  原因都没采到**；goose 失败 tail 是 `curl: (35) SSL_ERROR_SYSCALL`。
- `after-install-kiro-opencode-goose-2.log`（第二次）：goose 失败 tail 是
  `tar: Error is not recoverable: exiting now`——真正的 cause
  （`.tar.bz2` 要 `bzip2`，客体里没有）不是最后一行，用户看不到。
- goose 的注册表项（`crates/creance/src/agents.rs:157-170`）在 arm64 Linux
  上结构性装不成（download_cli.sh 下 `.tar.bz2`、客体无 bzip2、会话用户
  也装不了包），面板仍提供该安装按钮，`note` 只写仓库迁移史，没有 arm64
  警告。两次连续失败（23:33、23:40）都是这个原因。

- **期望**: 一个看着失败提示的人能分辨「网络断了」和「这个安装器在 arm64
  上装不成」；goose 的呈现至少诚实到「当前客体装不成（缺 bzip2）」。
- **实际**: 三个失败原因共用一句「检查 guest 出口连通性」；opencode 那次
  连原因行都没有；goose 两次失败都指向一个不成立的诊断方向。

## 根因猜测

呈现层把「安装失败」归一成一个诊断假设（出口连通性），并把诊断信息截到
最后一行。这与 F-153 修复前「面板的话不能当事实」是同一类病：面板的
失败话术也是不能当事实的。goose 的 arm64 问题属于注册表事实没有随
主会话 12-14 的发现更新。

## 未验证想法

- bzip2 行是否真的出现在 stderr（「tar: bzip2: command not found」通常先于
  「Error is not recoverable」打印，rfind 取最后一行把它截掉了）——未拿到
  客体完整 stderr，只有日志里的 tail。
- kiro 第一次失败（`Cleaning up`）的真实原因（下载中断？解包失败？）未查。

## 建议修复方向（供第二天的人参考，非结论）

- 提示语按失败类别给：`curl: (6)/(35)/(28)` → 出口连通性；`tar:`/`bzip2`/
  `dpkg` → 解包/依赖；首行校验拒绝 → 安装地址返回的不是脚本。保留 tail
  但多带几行（比如最后 5 行非空）。
- goose 注册表项在 arm64 下要么去掉 install（codex/gemini 的先例：
  `install: ""` + note 说原因），要么换 tar.gz 发布源。
- 失败时顺手采一次 `wire` 状态附进错误——「出口连通性」这个诊断方向只有
  在 wire != ready 时才值得说。
