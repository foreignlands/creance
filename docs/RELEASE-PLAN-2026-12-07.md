# GitHub 二进制发版预备方案（2026-12-07）

前提：业主明确签名/公证暂缓。因此本轮目标是建立**可重复、可校验、诚实标注限制**的 release 工程，而不是假装能做正式分发。

## 当前缺口

- 只有 CI workflow，无 release workflow。
- `scripts/build-local-app.sh` 是 ad-hoc local dogfood，不适用于分发。
- macOS `.app` 未签名/公证，会被 Gatekeeper 拦。
- mihomo、Ubuntu cloud image 等外部工件尚无统一 pin/SBOM/release manifest。
- Linux 桌面打包依赖系统库，CI 目前刻意不安装 GTK/WebKit；要发 Linux 包需单独 release job。

## 推荐 release 矩阵

| 目标 | 产物 | 状态 |
|---|---|---|
| macOS Apple Silicon | `creance` CLI tarball + `creance.app` zip/dmg（未公证） | 第一优先级 |
| Ubuntu 24.04 x86_64 | `creance` CLI tarball + `.deb`（实验） | 第二优先级 |
| checksums | `SHA256SUMS` + 签名（后续） | 必须 |
| SBOM | CycloneDX/SPDX 任一 | release 预备必须 |
| provenance | GitHub Actions artifact attestations | 推荐 |

## workflow 设计

触发：`v*` tag + manual dispatch。

阶段：

1. **verify**：跑 `sh scripts/ci.sh`（macOS+Linux）。
2. **build-cli**：矩阵构建 `cargo build --release --locked`，产出 strip 后二进制。
3. **build-app-mac**：macOS runner 构建 `.app`；先 ad-hoc sign，页面明确“未公证”。
4. **package**：tarball/zip、`SHA256SUMS`、SBOM、release notes。
5. **publish**：draft release，不自动公开；业主确认后发布。

## 必须遵守的产品纪律

- 未签名/未公证必须在 release note 第一屏说明；不能让用户误以为安装体验已完成。
- 每个外部工件记录 URL、sha256、版本、许可证；下载期校验，release manifest 再记录一次。
- release 不携带任何订阅、节点、用户 profile 或钥匙串材料。
- 版本来源唯一：`Cargo.toml` workspace version；Info.plist/Tauri/package metadata 不得手抄漂移。
- 先 draft release，再人工发布；避免 CI 事故直接公开坏包。

## 立即可做的低风险项

1. ~~修 `build-local-app.sh` 版本硬编码漂移~~ ✅ 已从 `app/Cargo.toml` 派生版本。
2. 增加 release manifest 生成脚本：收集 binary sha256、mihomo sha256、UI dist hash、rustc/node/platform。
3. ~~设计 `release.yml`~~ ✅ 已预备 workflow 骨架；尚未经真实 tag 验证。
4. 引入 SBOM 工具选型：优先 `cargo cyclonedx` 或 Syft；需在 CI 固定版本。

## 暂缓项

- Apple Developer 签名/公证；
- Tauri updater 自动更新；
- Linux deb/rpm 全量依赖验证；
- 多架构 Intel macOS（目标平台已限定 Apple Silicon）。


## 本轮已预备的骨架

`.github/workflows/release.yml` 已加入：手动输入版本或推 `v*` tag 后，分别构建 Ubuntu x86_64 CLI tarball 与 macOS arm64 CLI tarball + 未签名 `.app.zip`，生成 sha256 并创建 draft release。2026-12-07 静态收紧后，workflow 会在构建前拒绝与 workspace/app Cargo 版本不一致或形状非法的 tag，并在双平台重新验证 committed UI artifacts 新鲜度；`actionlint` 本地校验通过。它尚未经过真实 tag/GitHub Actions 验证；Linux tarball 的本地打包与解包后 `creance version/doctor` 冒烟已通过（核心路径解析正确）。首次使用前仍应在 draft release 上核对包内容。签名/公证仍明确缺席。
