# 任务书：浏览器指纹注入纠偏 + 遥测拦截落地

2026-12-02。来源：`docs/REVIEW-2026-12-02-architecture.md` §3、§4（P1）。
业主一句话入口：「让 Devin 阅读 docs/BRIEF-2026-12-02-fingerprint-fixes.md」。

## 原则

**一致性优先于伪装。** guest 是一台 Linux 机器，它对外的每一个回答都要和
「一台说得通的 Linux 机器」相符。宁可诚实地普通，也不要自相矛盾——矛盾本身
就是最强的检测信号。不承诺过顶级风控（B-CLASS 决策点 3）。

## 范围

改动集中在 `crates/creance-vm/src/deviceprofile.rs`、
`crates/creance-vm/src/provision.rs`、mihomo 规则生成处，以及对应 escape 探针。
属于 provision 与出口规则，**完成后必须过夜审**（AGENTS.md §3）。

### F1 GPU 回答只用 Linux 串

- 现状：`GPUS` 里 4/5 是 `Direct3D11`（Windows ANGLE），与 Linux UA 矛盾；
  Apple Silicon 上 guest 是 aarch64，却报 Intel/NVIDIA。
- 做法二选一，先做实验再定：
  a. 只保留 Linux/Mesa 形态的串，并按 guest arch 筛选（arm64 guest 不报 x86
     专属 GPU）；
  b. 不伪造 GPU（llvmpipe 在 Linux VM/RDP 用户中真实存在，至少自洽）。
- 验收：在 guest 浏览器里打开一个本地静态页（自写，不连外网），打印
  `navigator.userAgent`、`navigator.platform`、`UNMASKED_RENDERER_WEBGL`，
  三者口径一致。截图入交接。

### F2 屏幕与窗口自洽

- 现状：注入 1920×1080 等，但 Xvnc 固定 `-geometry 1280x800` 且
  `--start-maximized`（`provision.rs:104,112`）；`availHeight = h - 40` 是
  Windows 任务栏假设。
- 做法：Xvnc `-geometry` 取 `DeviceProfile` 的屏幕值；去掉 `-40`（openbox 无
  任务栏时 avail = screen）；或者干脆不覆写 `screen`，让真实值说话。
- 验收：`screen.width/height`、`outerWidth/outerHeight`、
  `matchMedia('(device-width: Npx)')` 三者一致。

### F3 子框架与 Worker 旁路

- 现状：manifest（`provision.rs:268`）`all_frames: true` 但没有
  `match_origin_as_fallback`；`about:blank`/`srcdoc` iframe 和 Worker/
  OffscreenCanvas 读到真实值。
- 做法：manifest 加 `"match_origin_as_fallback": true`；Worker 无法用内容
  脚本覆盖——如果 F1 选了 b（不伪造），这个旁路自然消失，这是选 b 的强理由。
- 验收：测试页里新建 `about:blank` iframe 与一个 Worker，读到的值与主框架一致。

### F4 `toString` 伪装

- 现状：只覆写函数自身的 `toString`，`Function.prototype.toString.call(fn)`
  露出源码。
- 做法：如果保留任何覆写，用 `Proxy` 包原函数（`apply` trap），`toString`
  自然返回原生串；否则随 F1-b 一起删除。

### F5 `--no-sandbox`

- 现状：`provision.rs:112` 浏览器以 `--no-sandbox` 启动。
- 做法：provision 时确认 guest 内核 user namespace 可用（Ubuntu 默认可用，
  但 24.04 的 AppArmor `unprivileged_userns` 限制要给 CfT 路径放行），去掉
  该参数。做不到就如实记档原因。

### F6 修失效的测试钉

- `provision.rs:1370-1372`：`|| s.contains("world")` 让断言恒真。改成精确
  匹配 manifest JSON 里的 `"world": "MAIN"` 与 `run_at`/`all_frames`/
  `match_origin_as_fallback`，并做一次变异验证（删掉字段，测试必须红）。

### F7 Datadog 遥测拦截（BAN-DEFENSE §四.B，设计早已定案）

- mihomo 规则加 `DOMAIN-SUFFIX,datadoghq.com,REJECT`（以实际规则生成代码
  的写法为准），只拦 Datadog，不碰 `api.anthropic.com`（会连推理一起断）。
- 新增 escape 探针 `telemetry-datadog-contained`：guest 内对
  `http-intake.logs.us5.datadoghq.com` 的连接必须失败；同步更新 ROADMAP 的
  probe-inventory 块（`scripts/check-probe-inventory.sh` 会对账）。

## 不做

- 不做引擎补丁级浏览器、canvas/audio 噪声（farbling）。如需，单独立项评估。
- 不改 Claude Code 客户端、不改请求 body（BAN-DEFENSE「永不」原则）。

## 交接

- PRODUCT-PROMPT §8.0 自审 + §8.2 五段。
- 实机证据：F1–F3 的测试页截图（两种 persona 各一张），F7 探针输出与退出码。
- CHANGELOG 条目；`docs/THREAT-MODEL.md` 增补「用户群同构」一条边界说明。
- 平台：macOS 实测为主；Linux 未跑标「未验证平台」。

## 实施结论（2026-12-06）

最终选择比 F1-b 更彻底的一致性路线：不再用 JS 内容脚本伪造 GPU、
hardwareConcurrency、deviceMemory 或 screen。Xvnc 真实几何跟随稳定设备画像，
硬件/GPU 交给真实 Linux 环境回答。这样 MAIN world、iframe、Worker、
`toString`、能力矩阵四类旁路整体消失；代价是浅层采集会看到普通 Linux VM
特征。这是有意取舍：自相矛盾的强伪装比普通事实更容易定罪。后续若要加强，
只能重新评估补丁级/浏览器层方案，不得恢复纯 JS 注入。
