# creance 内部 J1 验收记录（2026-11-30，本机 macOS）

范围：内部狗粮，不是外部同事试用。外部试用仍挂起，解阻条件：签名/公证 + 可用 AI 账号 + 登录路径实测。

## 已验证通过

1. **安全门禁**：F-132 Host/Origin、F-133 noVNC WS、F-134 每端口 token、F-139 tsc/CI/dist 门禁，复验通过。
2. **租期重做**（F-124/125/127）：
   - 60s 租期、15s 采样、连续两样本续期；
   - 每次续期跑完整出口策略 + 四元组指纹；
   - 30 分钟单次授权硬上限；
   - epoch 绑定样本，关闸清空证据；删除零证据 `renew`；
   - 单测 25 passed（含 101s 浸泡）；5 分钟浸泡 306s 通过。
3. **D5 CLI 单路径**：
   - 工作区 profile：`init` → `setup`（vz，4 CPU/8 GiB/24 GiB）→ VM Running；
   - guest：aarch64，用户 `deva6ddd709`，主机名 `yoga-a6dd`；
   - 宿主 oMLX `Qwen3.8-27B-4bit` 经 `ssh -R` 进 guest；
   - guest 内 aider 0.86.2 修复 `add.py`，`assert add(2,3)==5` 通过。
4. **D5 首启后端**：`/api/doctor`（limactl/mihomo/config/disk/memory ok）、`/api/init`、`/api/setup`、`/api/up`（202 异步）、`/api/status.vm_running`、`/api/events`（serve + setup 事件可见）。
5. **本地 `.app`**：`scripts/build-local-app.sh` 可复现 ad-hoc 签名 bundle；Finder 启动 PATH 与 bundled `mihomo` 已修，doctor 全绿。
6. **D3**：28 张设计证据 + 真实 Tauri 窗口截图（`docs/design/2026-11-30-d3-r2/`）；焦点环、组件级对比度 22 项、浅色/1024 已补。

## 未通过 / 阻塞

1. **WKWebView 渲染故障（环境级）**：最小 Tauri 2.12 示例（静态 HTML、无 serve/CSP/external URL）在本机当前 macOS 会话里纯黑；ad-hoc 与 `--options runtime` 签名都白；结束 WebKit 进程后仍白。25 分钟前同一 commit 的 app 还能显示，之后所有新构建都白。需要注销/重启 macOS 后再验。
2. **D5 GUI 首启**因此未验证；不判通过。
3. **新 macOS 用户验收**：`sudo`/`sysadminctl` 在会话沙箱内被拒，无法建临时用户。
4. **首启点击**：`osascript` 需辅助功能权限，未授权。
5. **D4**：等业主对 28 张图 + 真实 Tauri 窗口的书面判定。
6. **外部同事试用**：无签名 `.app` 仅本机狗粮；签名/公证、可用 AI 账号、登录路径实测都未具备。

## 恢复后的最短验证路径

1. 重启/重新登录 macOS，先跑 `/tmp/tauri-min` 最小示例，确认 WKWebView 恢复。
2. 再用 `CREANCE_CONFIG=.creance-fresh…` 打开 bundled `.app`，点完首启（init → doctor → setup → up）。
3. 建临时用户，用默认 `~/.creance` 重跑 1–2。
4. 最后进入 D4 判定与外部试用解阻评估。

## 2026-12-01 更新（重启 macOS 后）

- **WKWebView 恢复**：重启后 bundled `.app` 与最小 Tauri 均正常渲染；此前的空白是会话级环境故障。
- **D5 GUI 首启已端到端验证**：S1a → 开始设置 → 前置检查（limactl/mihomo/config/disk/memory ok）→ 创建环境（VM `creanc-ddb46609`）→ 启动 → 进入工作台。截图见 `docs/design/2026-12-01-firstrun/`。
- **D4 判定**：第一版方向通过；审美偏一般但实用，作为后续迭代项。
- **新 macOS 用户验收**：待用临时用户 + 默认 `~/.creance` 复验。
- 临时 autocklick 钩子仅由 `CREANCE_AUTOCLICK` 环境变量启用，默认关闭。

## 2026-12-02 新用户验收（临时用户 creance-j1，验收后已删除）

- 建临时用户 creance-j1（UID 503），默认 `~/.creance`，CLI 用 release 版 `creance` + `mihomo` 拷贝到 `/tmp` 可执行目录。
- `creance init`：通过，`/Users/creance-j1/.creance/config.json` 创建。
- `creance setup --memory 8 --cpus 4`：通过，VM `creance-downloads-ce2c4e1e` 创建（镜像下载 + qcow2 转 raw）。
- `creance up`：通过，VM Running，输出 "Environment is up"；guest 内 `guest-ok`、aarch64、用户 `dev4aad7b04`、主机名 `inspiron-4aad`。
- 代理订阅：主机以 `clash.meta` UA 下载（默认 UA 返回 "PLEASE CHANGE CLIENT" 拒绝），`proxy-import --file` 导入 58 个节点，`proxy-select` 选中香港节点。
- oMLX：宿主 `127.0.0.1:7999` 经 `ssh -R 18080` 进新用户 guest；guest 内 `curl /v1/models` 返回 `Qwen3.8-27B-4bit`。
- **aider 跳过**：新用户未登录 GUI 会话，`creance proxy-start` 的 launchd 启动失败（"无法启动 creance 自带代理核心"），guest 无外网，无法安装 aider。按业主指示「卡住就换思路/跳过」，记录为已知缺口；aider 链路此前已在本机当前用户验证通过。
- 清理：删除临时用户、home 与 `/tmp` 可执行目录；VM 随 home 一并移除。

## 2026-12-02 生产 UI 与基础

- 生产首启现代化（`FirstRun`）：浮起右栏、药丸步骤、底部操作条；tokens 单一来源
  （`tokens-modern` 并入 `tokens.css`）；设计稿视觉回归 0 px。
- `/api/status` 暴露 `gate {state, reason, epoch, open_for_s, max_open_s, counts}`
  —— HANDOFF 记录的 stage-1 阻塞项解除。
- CSP 去掉 `script-src 'unsafe-inline'`（Vite 产物无内联脚本）。
- Datadog 遥测 `DOMAIN-SUFFIX,...,REJECT` 规则落地（BAN-DEFENSE 缺口 4），
  威胁模型记录「用户群同构」残余风险。
- 托管 CI：`.github/workflows/ci.yml`，macOS + Linux 跑 `scripts/ci.sh`。
