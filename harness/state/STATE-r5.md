# STATE — 2026-12-13T17:30Z（r5 夜审终稿 · 钉 2f0da71 · 终稿）

> 本文件按第 5 轮任务书覆盖了 2026-11-19 的旧 R5 记录（历史在 git）。第 5 轮的判词正文在
> `harness/state/SUMMARY-2026-12-13-r5.md`。

## 已覆盖（任务书范围 A–D 全部条目 + 一句话结论）

- **基线**：本 worktree（audit/2026-12-13-r5 @ 1943345，代码 = 2f0da71）完整 `sh scripts/ci.sh`
  **CI_EXIT=0**（rust 339 项 0 失败 + ui + app + release）。
- **A1 F-142**：修复结构核实（SampledExit 携发射代际 / close_with 不碰证据槽 / stale 只计数 /
  落地护栏 / streak_epoch）；变异 5/5 红（失败续租、定罪续租、删基线门、硬顶推迟、代际比对删除），
  全部红在预期行为测试。残留记录不立案：check→grant 不推进 epoch、硬上限窗口按授权重置
  （owner-only + applied 复检，判设计内）；落地护栏仅文本钉（可接受）。
- **A2 F-144**：客体确认按代际、45s 时效、stuck 写-off、自愈 pkill 无特权提升、预算 3 次/20s
  有行为钉——全部核实；实机证据（f144-verify-2）链完整。**新立案 F-146**（三处旧材料推送
  无界，可冻结看门狗全部强制——OPEN-ITEMS 自评「一个 tick」低估为无界）与 **F-149**（PATH
  伪造 verdict）。探测走 limactl、无界推送是否拖 tick——任务书原问，答案：不是 tick，是无限。
- **A3 F-145/N1/N2**：sshwire 条件 + 迁移块 + 钉确认；N1（QEMU 不触发）静态判断（Lima 注入
  制、cloud image 无该二进制），未实机；N2（5s 窗口）有界（client 5s 读超时，最坏 ~10s）。
- **B1 S1**：章信任边界成立（/var/lib root + sudo 退役）；audit 可被客体 PATH 欺骗 → F-149；
  toolchain-missing 写原子 0600 但**无读者** → F-147；up rc=0 告警只到 CLI → F-147 呈现半边；
  预算 300 + 余量钉（v1 变异红 + 600s 实机实验）可接受；apt 90s/校验和 rm/日志追加/安装器
  新写法（pipefail 无 SIGPIPE 路径、rm -f 同 uid 自伤面）逐项核实；日志 rc 失真 → F-148。
- **B2 S3**：profile 路径绑定 + root-only 路径 → 无借道；硬链接出去无 userns 收益；setuid
  helper 独立机制。残留记档：parser 失败静默 + audit 不查装载（可用性盲区）。Chrome 带沙箱
  启动仍未实机验证（网络）。
- **B3 F-135/F-136**：constant_time_eq 唯一比较点（m6 变异红）；ws_gate 单门 + 五类拒绝测试 +
  实机七项探针；0600 磁盘断言在。F-136 POST 门先于 body（gate 侧同型）、每连接一请求核实、
  槽位回收核实、1MiB 宣告 0s 403 实机。声明小注：重复 Origin 是「非回环者胜出」而非「一律拒绝」
  （安全无害）。0600 断言 unix-only——测试面取舍。
- **C**：N3 = 安全面（首启裸网络暴露真实 IP + 指纹）+ 可用性根因；N4/N5/N6 = 可用性；
  预装 Claude 装给谁 = 可用性为主 + root 无校验和脚本的安全注记。证据判读见 SUMMARY §4。

## 进行中

无（终稿）。

## 下一步（按序 3 条）

1. **F-146 修复**：三处材料推送改 `guest_script_within`（10-20s）或挪独立线程；serve
   `guest_exec` 加预算——小改动，建议排在 P1 之前。
2. **F-147 接线**：`/api/status` 增 `toolchain_missing`（读 `recorded()`），P1 就绪判定
   （盾牌变黄）顺路吃掉。
3. **网络恢复后的实机清单**（一次 FRESH setup 覆盖）：Chrome 带沙箱启动（S3 最后一格）、
   F-149 的 PATH 伪造成立性（登录 shell PATH 继承核对 + 假 curl 实测）、F-145 迁移块在
   真实 vz 旧盘、F-146 STOP 复现。

## 关键记忆（本轮学到的非显然事实，≤10 条）

1. 看门狗线程是唯一承担「自动收闸 + 关闸切线」的线程；它冻结 = 强制全停（owner 的
   `close_and_remove` 客户端切线不受影响）。
2. `wait_with_output`（budget=None）等 stdout **EOF** 而非进程退出——脚本里继承 stdout 的
   `systemctl --user` 卡多久它就等多久。
3. `command -v /abs/path` 要求存在且可执行（bash 实测）——s1 证据里 `path=/usr/local/bin/node`
   说明那张盘上有可执行的 node（遗留），证据产自中间态 600s 二进制。
4. F-142 修复后证据机的所有状态（result/streak/in_flight/heals/confirmed）全部按 epoch 归属，
   close 只推进代际——「close 不清槽」是 F-143 mu4b 的正解形态。
5. 硬上限（open_max）已 per-gate 可注入（`inner.open_max`），CI 里 2s 行为测试成立（mu5 补上）。
6. gate 控制口 `handle` 与 serve 同型：auth 先于 body、guest 桥只放行 GET /status 与
   POST /control{plugin}——guest 无法驱动 check/grant。
7. provision 首启腿失败时日志 rc 恒 0（`A && B || rm -f` 短路链语义），`bin=missing` 才是
   可信词。
8. serve 对重复 Origin 的实现是「非回环者胜出」（commit message 说「一律拒绝」略宽于行为；
   双回环 Origin 放行、安全无害）。
9. main 在钉住之后进了 `a515daf`（stop 对已停机环境）——不在本轮范围，未审。
10. 本 worktree 的 CI 在与主会话并发构建下全绿（基线日志 /tmp，已摘录）。

## 会话统计

- 本会话发现：**4**（146 S3、147 S4、148 S5、149 S4）；累计 149。
- 变异：**7 枚注入、7 枚红**（gate 5 + serve 2），clean 基线绿；另复核主会话 36 变体两轮记录。
- 未实机（网络）清单见 SUMMARY §6。
