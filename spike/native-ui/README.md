# native-ui spike

这是 `docs/SPIKE-BRIEF-2026-11-29-native-ui.md` 的隔离实验代码，不是产品实现，
不并入主 workspace。当前选择是 iced 0.14 + vendored `iced_term` + `vnc-rs`。

## 目录

- `smoke-iced/`：iced 冒烟窗口。
- `smoke-gpui/`：GPUI 冒烟尝试；只用于选型记录，不是最终路线。
- `native-shell/`：spike 壳、SSH 终端和 VNC 桌面。
- `iced_term/`：vendored `iced_term`，含本 spike 的 IME/CJK 补丁。
- `tools/`：macOS 实机验证用小工具（窗口启动计时、合成点击/按键、输入法切换）。
- `screenshots/`：结论文档引用的实机截图。

## 构建

在 worktree 根目录执行：

```sh
cargo build --release --manifest-path spike/native-ui/Cargo.toml -p native-shell
```

注意：`cargo check --manifest-path spike/native-ui/Cargo.toml` 不带 `-p` 会连
`smoke-gpui` 一起检查；当前 GPUI 依赖链会在 `naga` 处失败。spike 验收对象是
`native-shell`，应使用：

```sh
cargo check --manifest-path spike/native-ui/Cargo.toml -p native-shell
```

## 运行

必须通过 `CREANCE_CONFIG` 指向隔离 scratch profile，不能使用默认 `~/.creance`：

```sh
CREANCE_CONFIG=/tmp/crsui/config.json \
  spike/native-ui/target/release/native-shell
```

`native-shell` 通过 `creance-vm` 的现有函数读取 SSH 目标与连接选项，然后：

- 终端页签 spawn `ssh ... -tt 127.0.0.1 'export TERM=xterm-256color; exec bash -l'`；
- VNC 启动/复用 guest 内桌面，并用 `ssh -L 127.0.0.1:25900:127.0.0.1:5900 -N`
  建立回环转发；
- guest 没有正式 `/usr/local/bin/creance-oauth` 时，使用 spike 放进用户 home 的
  用户态 `Xvnc-spike` fallback。这只是 scratch 环境便利措施，不是产品路径。

## 实机验证辅助

`tools/` 中 Swift 小工具需要先编译；本目录里保留了本次 spike 编译出的 arm64
二进制，便于复核截图：

```sh
swiftc spike/native-ui/tools/measure_start.swift -o spike/native-ui/tools/measure-start
swiftc spike/native-ui/tools/click.swift -o spike/native-ui/tools/click
swiftc spike/native-ui/tools/post_keys.swift -o spike/native-ui/tools/post-keys
swiftc spike/native-ui/tools/input_source.swift -o spike/native-ui/tools/input-source
swiftc spike/native-ui/tools/activate_pid.swift -o spike/native-ui/tools/activate-pid
```

启动到窗口出现：

```sh
spike/native-ui/tools/measure-start \
  spike/native-ui/target/release/native-shell
```

合成键鼠事件依赖 macOS 辅助功能权限；输入法测试还会受当前输入源状态影响。
这些是验证工具，不是产品代码。

## 环境变量

- `NATIVE_SHELL_ACTIVE_DESKTOP=1`：启动后默认选中桌面页签。
- `NATIVE_SHELL_INJECT_CJK=1`：启动约 6 秒后向终端注入一条中文 `printf` 自测；
  用于绕过 macOS 输入法自动化不确定性，不能替代真实 IME 验证。
- `NATIVE_SHELL_INJECT=<文本>`：覆盖注入文本。

## 已知边界

- VNC 输入按不可信数据边界处理：桌面尺寸、矩形坐标和像素长度在
  `native-shell/src/main.rs` 中检查后再写入帧缓冲。
- 大输出压测发现：普通 `seq 1 1000000` 可快速完成；`timeout 3 yes ...` 的极端
  洪水输出不造成内存失控，但 iced 终端可能在一段时间内不响应/需要长时间追平。
  这是 spike 结论中的保留项。
