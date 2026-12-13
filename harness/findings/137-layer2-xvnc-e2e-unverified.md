# FINDING-137: layer-2 端到端未验证：provision 的 Xvnc 仍是 `apt ... || true` 且 toolchain-done 使其永久缺失；RFB greeting 从未被读过；desktop_open 的"诚实校验"会把无实例/无资产混报成"旧版 provision"

- **编号**: 137
- **严重度**: S4（正确性/供给可靠性：桌面功能可能在真实 guest 上永远起不来，且无失败信号）
- **攻击面**: A13/H1
- **发现时间**: 2026-11-30T00:55:00Z
- **发现者会话**: night-audit-2026-11-30-round2
- **状态**: UNVERIFIED / 待修（不建 8GB scratch VM 的前提下只能到代码级）

## 复现（必须）

```sh
cd /tmp/creance-r2
nl -ba crates/creance-vm/src/provision.rs | sed -n '95,130p;380,400p'
nl -ba crates/creance/src/desktop.rs | sed -n '20,60p'
cd creance-audit/harness/tools/r19-security-layers
# 桥本体在没有 VM 时可用假 ssh 验证（本轮已验证数据通路）：
BIN=.../creance sh run_all.sh evidence && cat evidence/evidence-bridge-fake-ssh.txt
```

- **期望**: 新 provision 确实装上 `tigervnc-standalone-server`（提供 Xvnc），`creance-oauth start` 能拉起 `Xvnc :99`，宿主 `ssh -W` 能读到 `RFB 003.008`。
- **实际**:
  - `provision.rs:389`：`apt-get install ... tigervnc-standalone-server openbox >> log 2>&1 || true`——失败仍静默；`provision.rs:390` 新增的 `vnc=$(command -v Xvnc || echo missing)` 只是日志，不阻断、不重试。
  - 该 toolchain leg 整体有 300s 预算（provision.rs:281-305）且末尾 `touch /var/lib/creance-toolchain-done`（provision.rs:397，`|| true` 包裹）——一旦首次供给时 apt 失败，后续 `up` 不会重试，Xvnc 永久缺失；`desktop_open` 只会报"重建环境"。
  - 主会话自述其 scratch guest 上没有 Xvnc，因此**没有读过一次真实 RFB greeting**。本审计没有新建 8GB VM（任务约束），只用假 ssh/RFB 验证了 Rust 桥的数据通路（`RFB 003.008` 双向、无宿主监听端口、关闭杀子进程），所以真实 guest/真实 Xvnc 的端到端仍是 UNVERIFIED。
  - `desktop_open` 注释称"诚实验证"，但 `guest_script`（`crates/creance-vm/src/vm.rs:395-430`）不检查 limactl/ssh 退出码，只返回 stdout；无实例/通道失败 → stdout 空 → 落到"guest 缺少桌面串流资产——旧版 provision"（本轮 scratch 空 profile 实测 409 该文案），误导排查方向。
  - 安全耦合：Xvnc 以 `-SecurityTypes None -localhost` 启动（provision.rs:104），即通过 `/api/desktop-ws`（F-132 的 rebind 可拿令牌）就是无密码 RFB，可截屏+键鼠。

## 根因猜测

"能不装就不失败"的旧供给哲学与"Xvnc 现在是桌面唯一前置"的新事实冲突；日志字段是观测不是门禁。`guest_script` 的 "stdout 即结果" 设计吞掉了传输层失败。

## 未验证想法

真实 guest 里 Xvnc 失败的具体原因（apt 网络/包名/`home` 参数）仍未取到完整日志；主会话上轮也曾疑似 Claude 安装脚本失败污染 toolchain。

## 建议修复方向 + 精确下一测（供第二天的人参考，非结论）

下一测（唯一能结案的方式）：新 scratch profile `CREANCE_CONFIG=/tmp/... creance setup`（或复用 owner 允许的 scratch 实例）→ `up` → 在 guest 读 `/var/log/creance-toolchain.log` 的 `vnc=` 字段并 `command -v Xvnc`；然后 `creance-oauth start` + status，再用 `ssh -W 127.0.0.1:5900` 断言首 12 字节 `RFB 003.008\n`，最后浏览器/裸 WS 走 `/api/desktop-ws`。若不想建 VM，可只把 Xvnc 安装失败案例在现有 guest 上人为复现（删包）以验证错误文案。修法：Xvnc/openbox 安装失败应使 toolchain-done 不落盘（可重试）或 setup 直接失败；`desktop_open` 区分"通道失败/实例不存在/资产缺失"三种错误（检查 limactl/ssh 退出码）。

---

## r4 复核判词（2026-12-13，主会话 j1 首启走查证据落盘后）

**结案形态：桥接通路成立；产品现状（main@7cd94f5）下用户到不了可用桌面。不是 PASS。**
原始预判（`apt || true` + toolchain-done 永久缺失）被实机证实，且缺口比预判更深：

- **K1 预算截断却报完成（实机证实原预判）**：工具链腿 `timeout 300` 整被杀
  （08:11:14Z→08:16:14Z，正杀在 Chrome 运行库解包半途），`touch
  /var/lib/creance-toolchain-done`（provision.rs:421）无条件落盘 → Xvnc/openbox 没装
  （`desktop-manual-install.log`：`Xvnc MISSING`）、Chrome 缺 9 个运行库、npm 没装、
  `claude.ai/install.sh` 返回 HTML 被喂给 bash（toolchain log 语法错误行）、dpkg 留
  21 个未配置包；此后每次开机跳过该腿。锁定后客体用户无 sudo（`sudo: a password is
  required`），无法自行补装。
- **K2（新）**：补齐组件后 Chrome 仍 `No usable sandbox!`——Ubuntu 24.04
  `apparmor_restrict_unprivileged_userns=1`；产品只做了 setuid 助手（4755 在位）不够，
  provision 全文无任何 AppArmor 处理（grep 证实）。
- **K3（新）**：`ui/dist/desktop.html` + `ui/src/desktop.ts` 自 7f1569f 起没有任何布局
  CSS（本轮 grep 证实 0 条样式引用），`#desktop-screen` 高度 0 → noVNC scaleViewport
  算出 0×0 画布——帧到了用户看到的是空黑（`j1-desktop-01-connected-but-blank.png`，
  画布缓冲 2560×1440、CSS 尺寸 0×0）。
- **通路本身成立（人工补齐 K1–K3 后）**：线级记录 `rfb-probe.jsonl`——首字节
  `RFB 003.008\n`、安全类型 [1]、ServerInit 2560×1440（真实客体主机名）、全屏请求后
  1ms 收 FramebufferUpdate 93 矩形、27ms 2.1MB；画布点击传导到客体按钮状态
  （`j1-desktop-03/04`）。
- **折价声明**：K1 补装是经隔离实例 provision 重放以 root `dpkg -i`（97 包逐个 SHA-256
  校验），K2 的 AppArmor profile 与 K3 的 CSS 均不来自产品（README「人工介入」节）。
- 修复方向不变并追加：toolchain-done 应在关键资产（Xvnc/openbox/chrome 运行库）缺失时
  不落盘；desktop 页补布局 CSS + resize；guest Chrome 需 AppArmor userns 放行策略或
  换不依赖 setuid/userns 的沙箱形态；`desktop_open` 的三态错误文案仍欠。
- 完整证据入口：`/tmp/creance-j1-1213/evidence/`（README-F137.md 为索引；目录只读）。
