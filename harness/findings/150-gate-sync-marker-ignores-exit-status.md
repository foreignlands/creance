# FINDING-150: gate 的同步标记按「传输进程及时返回」落笔，不按「客体真收下」——快失败的推送也写 marker，且 `is_ok()` 从不看退出码

- **编号**: 150
- **严重度**: S4
- **攻击面**: C3（F-146 修复面 1af67f8 的标记语义）
- **发现时间**: 2026-12-13T16:10Z
- **发现者会话**: r6 夜审
- **状态**: 待修复

## 复现（必须）

```sh
# 机制证明（本机，无需 VM）：
cd harness/tools/r23-delta-d85d6c0/exitprobe && cargo run --quiet
#   nonzero-exit -> Ok("")        ← 脚本 exit 3，guest_script_within 照样 Ok
# 推送脚本形状实验（同 main.rs 第二段）：
#   printf 落笔失败（HOME 不可写）+ 尾巴 `systemctl --user restart nope 2>/dev/null || true`
#   → 脚本退出码 0，文件没落
```

- **期望**: `push_material(...).is_ok()` 只应在该客体真的把材料写到 `~/.creance-gate` / `~/.creance-wire` 时才允许写 marker；提交信息声称 "The 'synced' marker is written only when the guest took the material"。
- **实际**: 两层都不成立。
  1. `crates/creance-vm/src/vm.rs:563`（`feed_script` 的有界分支）：`Ok(Some(_)) => break false`——**ExitStatus 被丢弃**，返回 Ok 只说明「传输进程在预算内退出」，退出码从不检查。limactl 对停机/启动中的实例秒败（exit 1）时同样返回 Ok。实测：`guest_script_within(..., "sleep 0.3; echo partial; exit 3", 10s)` → `Ok("")`（evidence/exit-status-probe.txt）。
  2. 推送脚本自身的形状（`core.rs:359/433/468`）：落笔失败也会被尾巴的 `systemctl --user restart … 2>/dev/null || true` 盖成退出码 0——即使传输层查退出码也查不出「材料没落」。实测：printf 失败、脚本 exit 0、文件不存在。

## 后果（机制推演，未实机端到端）

- marker 一旦按失败落笔（`.gate-synced` / `.wire-synced` 内容 == expected），**这一种材料在本守护进程一生内不再重推**（core.rs:329-332/421-425 按 marker 内容判定 synced）。
- control 材料的 expected 含每次守护进程的 token，重启守护可纠正；**wire 材料的 expected 只有 `PORT=<proxy_port>`(+MIGRATE-v1)**，proxy_port 按 profile 稳定——一条错误落笔的 `.wire-synced` 在 profile 的整个生命周期内阻止 ~/.creance-wire 再下发。方向 fail-closed（无出口），属可用性/正确性，不新开逃逸通路。
- 同型 `is_ok()` 还在 `crates/creance/src/cmds/vm.rs:388`（`sync_guest_gate`，up 路径）：limactl 快败 → 首轮即「成功」返回。目前靠看门狗的 marker 缺失重推兜底——但看门狗自己的推送一旦先假写 marker（例如守护早于 VM 就绪的窗口），兜底即失效。
- 与 F-149 的 bashrc 通路叠加时更实：rc 替身可以吞掉推送命令并回成功（见 151），marker 照写、材料永不落。

## 根因猜测

`crates/creance-vm/src/vm.rs:560-579`（feed_script 无界分支同样只取 stdout；有界分支丢弃 ExitStatus）＋ `crates/creance-gate/src/gate/core.rs:123`（`is_ok()` 即 taken）＋ `crates/creance-gate/src/gate/probe.rs:431-433`（生产传输）。测试替身把「传输 Ok」与「guest 收下」合并成一个返回值（tests.rs 的 StallingGuest/FakeGuest），行为测试永远看不出这层缝隙；`the_watchdog_thread_makes_no_guest_call_itself` 只把源码行钉死，钉不出语义。

## 未验证想法

- limactl shell 对 Starting 状态实例的确切退出行为未在本机核（无 VM 时未复现「守护早于 VM 就绪」的假 marker）；guest 停机时 limactl 秒败退出码非 0 为常识但未逐字核对。
- 修法：推送脚本改成「printf 到临时文件 && mv && cat 确认」的回读形状（或宿主读回文件头比对），让 Ok 真的等于「收下」；或传输层查退出码并让脚本把每步结果 echo 给宿主判。

## 建议修复方向（供第二天的人参考，非结论）

`guest_script_within` 返回 `(exit_code, stdout)` 或在 Err/Ok 里带上 status；`push_material` 的 marker 条件改为「退出码 0 且输出里含本次材料指纹」；wire 的 expected 纳入 run_id/token 之类每次会换的成分，使假 marker 天然过期。
