# FINDING-135: 令牌生命周期/比较卫生：非常量时间比较、同一令牌贯穿 POST+term+desktop 且终身不换、0600 声称有测试实际没有、WS 令牌门无回归测试

- **编号**: 135
- **严重度**: S5（加固/声明诚实性；无独立可利用路径——能比较时序的调用方必须已能同源读令牌）
- **攻击面**: A12/测试管线
- **发现时间**: 2026-11-30T00:55:00Z
- **发现者会话**: night-audit-2026-11-30-round2
- **状态**: 待修复

## 复现（必须）

```sh
cd /tmp/creance-r2   # ecea357 的 git archive 副本
rg -n "header_token != ctx.token|ws_token != ctx.token" crates/creance/src/serve.rs
rg -n "fn constant_time_eq" crates/creance-gate/src/gate/mod.rs
rg -n "0600|PermissionsExt" crates/creance/tests/workbench.rs crates/creance/src/serve.rs
rg -n "desktop-ws|api/term" crates/creance/tests/ crates/creance/src/serve.rs | grep -v "//"
cd creance-audit/harness/tools/r19-security-layers && BIN=... sh run_all.sh evidence
cat evidence/evidence-token-hygiene.txt
```

- **期望**: 令牌比较常量时间；每个通道/页面有短命或一次性令牌；commit 声称的"钉住 0600"在测试里真实存在；WS 令牌门有测试。
- **实际**:
  - 比较是 `String != String`（`serve.rs:147` POST；`serve.rs:174` 与 `:210` WS query），非 `constant_time_eq`；该 helper 在本仓库 gate 里已有（`crates/creance-gate/src/gate/mod.rs:189-199`）却没复用。可被同源页面做时序探测？——rebind 页面已经能直接读令牌（F-132），所以不构成独立升级路径，属加固项。
  - 同一 `ctx.token` 同时用于 13 个 POST、`/api/term`、`/api/desktop-ws`，serve 生命周期内不变；桌面桥没有"一次性 bridge token"（commit message 只写 token-gated，没写 one-time，但设计上值得一次性化）。
  - `crates/creance/tests/workbench.rs:61-74` 只读文件等令牌，**并未断言文件 mode**（commit message 说"顺带钉住 0600 持久化路径"不实）；本审计实测 0600/0700 正确（`evidence-token-hygiene.txt`），但守门测试缺失。
  - serve.rs 单测无 `/api/term`、`/api/desktop-ws` 的令牌门用例；`mutation_token_gate` 只覆盖 POST。

## 根因猜测

令牌门是 9f6d8ba/7f1569f 新加的核心防线，但测试只覆盖 POST 成功/失败矩阵；WS 两条通道是"复制粘贴第二份门"（serve.rs:164-196 与 197-253 重复），没有共享函数/单元测试，后续很容易改一处漏一处。

## 未验证想法

把 WS 两条通道合并成 `ws_gate(ctx, path, fields) -> Option<(key, qs)>` 并单测；一次性令牌的收益取决于 F-132 修复后 host 门是否可信。

## 建议修复方向（供第二天的人参考，非结论）

复用 gate 的 `constant_time_eq`；把 WS 门抽成一个函数并加无 token/错 token/错 Origin/rebind Host 四类测试；桌面桥 token 改为短 TTL/一次性；补 0600 断言（`PermissionsExt::mode() & 0o777 == 0o600`）。
