# FINDING-148: 工具链日志的「install rc=$?」恒为 0——失败安装留下的日志行自称成功

- **编号**: 148
- **严重度**: S5（诊断面失真；磁盘真相由 audit 兜底，不受影响）
- **攻击面**: B1（S1 修复面的日志诚实性）
- **发现时间**: 2026-12-13T17:00Z
- **发现者会话**: r5-night（audit/2026-12-13-r5 @ `2f0da71`）
- **状态**: 新发现（既有形态，非本轮引入；主会话实机日志里原样出现）

## 复现（实机证据 + 代码对照）

实机证据（`/tmp/creance-j1-1213/evidence/s1-toolchain.log`，12:51Z 首启）：

```
mihomo download rc=6                       ← curl 失败
sha256sum: /tmp/creance-mihomo.gz: No such file or directory
mihomo install rc=0 bin=missing            ← 安装实际没发生，日志却说 rc=0
```

代码（`crates/creance-vm/src/provision.rs:404-411`，行号以 `2f0da71` 为准；node 同型 :377-394）：

```sh
curl ... -o /tmp/creance-mihomo.gz ... || true                        # rc=6 入日志 ✓
echo "... | sha256sum -c - ... || rm -f /tmp/creance-mihomo.gz"       # 校验失败 → rm 成功
[ -f /tmp/creance-mihomo.gz ] && gunzip ... || rm -f ...              # 文件不在 → rm 成功（rc=0）
echo "mihomo install rc=$? bin=$(command -v creance-egress || echo missing)" >> $TLLOG
```

`$?` 在 echo 时刻取到的是**最后一臂 `rm -f` 的返回值**（恒 0），不是安装链的返回值。
`bin=missing` 是同一行里唯一诚实的信息。人工排查 `/var/log/creance-toolchain.log` 时，
「install rc=0」会诱导往错误方向查。

- **期望**: 失败的安装腿在日志里呈现失败（rc 非 0，或干脆不写 rc 只写 bin 状态）。
- **实际**: `node install rc=0 path=...` / `mihomo install rc=0 bin=missing` 在两条失败腿上
  都是自称成功的 rc（`s1-toolchain.log` 逐字）。

## 根因猜测

`A && B || C` 短路链的 rc 语义陷阱：C 臂（清理）成功把失败掩盖。修复动意是把 rc 捕获移进
`{ }` 分支或只用 `bin=$(command -v …)` 作为判定词。

## 未验证想法

- 同型的 `chrome install rc=$?`（provision.rs:452）是否同样恒 0——结构相同，预测是，未单独验证。
- 该行对宿主侧 stamp/audit 无影响（audit 读磁盘），确认无误报风险；只误导读日志的人
  （含未来夜审与业主排障）。

## 证据

- `/tmp/creance-j1-1213/evidence/s1-toolchain.log`（逐字引用如上）；
- `crates/creance-vm/src/provision.rs:377-394,404-411,440-452`。
- 附注（同族小项，不单独立号）：章文本嵌入构建期预算——中间实验版二进制（600s）写的
  `incomplete …: the first-boot budget of 600s ran out` 会留在盘上与最终 300s 并存
  （s1-outcome.log 可见）；仅历史标记，无功能影响。
