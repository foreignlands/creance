# 路线 spike：不用 webview 的原生 Rust 界面

完成日期：2026-11-30。工作分支：`spike/native-ui`；代码：`spike/native-ui/`。
scratch profile：实验期间为 `/tmp/crsui`，结束后已按隔离红线删除；未修改 `crates/`、`app/`、`ui/`、`scripts/`，未推送、未合并。

## 结论

**C 路线有条件可行。**

iced + vendored `iced_term` + `vnc-rs` 在时间盒内跑通了三件核心事：原生壳、
能通过 macOS 拼音输入法把「你好」送进 SSH shell 的终端、能显示并用鼠标/键盘操作的
VNC 桌面。它不应现在直接替换 Tauri 界面；进入正式选型评估的条件是接受下列保留：

1. **iced/iced_term 仍是 0.x 维护风险**：iced 0.14 API 新且变动快；终端组件需要
   vendored 补丁才能满足 CJK/IME。正式采用等于承接一部分上游维护责任。
2. **终端极端洪水输出未达产品标准**：`seq 1 1000000` 能快速完成，内存没有失控；
   但 `timeout 3 yes abcdefghijklmnopqrstuvwxyz` 这类持续洪水会让 iced 终端长时间
   追平/暂时不响应。正式路线必须先修背压、批量渲染和滚动缓冲策略。
3. **内存口径不清且原生 footprint 偏高**：native RSS 低于 Tauri 进程组，但
   `footprint` 明显高于 Tauri。基线 iced 空窗口已有很高 GPU/驱动 footprint，需专项
   弄清计量口径和真实内存成本。
4. **VNC 是最小可用实现**：点击、键盘、拖动事件链路已打通，尺寸/坐标/像素长度有边界
   检查；但每个 dirty frame 仍会 clone 全量 RGBA 帧，且未做 hostile server fuzz、未覆盖全部 keysym/IME 到 guest 的语义。
5. **Linux 未判定**。本结论只覆盖 macOS spike。

如果继续做，估计把现有 macOS 壳替换到「可给业主日常使用」需要 **5–8 个工程师周**：
壳与现有状态/动作集成 1.5–2 周，终端产品化 1.5–2 周，VNC 产品化 1–1.5 周，
迁移、测试与修平 1–2 周。Linux/Windows 另计。

## 选型结果

45 分钟冒烟后选 iced：

- **iced**：冒烟窗口、中文文本、拼音输入法均可跑通；有 `iced_term` 可借
  `alacritty_terminal` 起终端。最终主线使用它。
- **GPUI**：按示例写冒烟输入框的 API 面很大；依赖链在 workspace 检查中撞上
  `naga 27.0.3`/`termcolor` 编译错误，45 分钟内没有可运行窗口。结论不是 GPUI 不可行，
  而是它不适合这个 6 小时时间盒。

Slint、Dioxus/Blitz、拷贝 Zed 终端按任务书排除，未投入时间。

## 并排测量

测量机为本次 macOS 实机。构建时间不是严格消毒后的实验室数据：没有清
`~/.cargo`；「首次 release」指对应 target 中首次优化构建，「增量 release」指只改
本地 crate 后的再构建。内存同时列 RSS 与 `footprint`，因为两者口径冲突很大。

| 指标 | native-shell / iced | 现有 Tauri | 判读 |
|---|---:|---:|---|
| release 二进制 | **10,876,352 B（10 MiB 级）** | **18,897,296 B（18 MiB 级）** | native 更小；Tauri 另有系统 WebKit，不计入二进制 |
| 首次 release 构建 | 120.34 s | 59.50 s | native 依赖图/磁盘开销更重 |
| 增量 release 构建 | 55.6–56.9 s | 7.31–8.05 s | native 开 LTO 后每次本地改动都重链接，开发体验明显差 |
| no-op release 构建 | **0.217 s** | **6.35–6.46 s**（`creance-app` 每次仍重编译） | 只表示缓存/构建脚本现状，不代表增量编译体验 |
| 启动到窗口出现 | 2.48–3.27 s，最终多次约 **3.07 s** | 0.63–1.23 s | native 启动慢；它在窗口前同步建立 SSH/VNC 通道，可优化 |
| 空闲 RSS | native 123.5 MB + ssh 4.6 MB ≈ **128 MB** | main 165.8 + GPU 45.5 + Networking 21.9 + WebContent 45.6 ≈ **279 MB** | RSS 口径 native 占优，但含共享页误差 |
| 空闲 `footprint` | **约 575–577 MB**；空 iced debug 冒烟窗口也约 419 MB | 66 + 15 + 6.4 + 34 ≈ **121 MB** | footprint 口径 Tauri 占优；native 高值疑似 wgpu/Metal/纹理/驱动分配，需专项 |
| 空闲 CPU（10 秒采样） | 最终 release **1.7%** | main **0.8%** + WebContent **0.2%** + GPU **0.2%** ≈ **1.2%** | native 低但不是零，主要来自 UI tick、终端光标/PTY 与 VNC 通道；产品化应事件化 |
| `seq 1 1000000` | guest `time`：约 0.227 s，正确滚动到 1000000 | 同口径约 0.207 s | 常规大输出两者都很快 |
| `timeout 3 yes ...` 压力 | native-shell **28.2%** + ssh **6.3%**；RSS 基本稳定 | main **15.4%** + WebContent **103.0%** + GPU **4.6%**；WebContent RSS +48 MB | native CPU/内存明显更稳，但极端洪水后有追平/不响应保留 |
| 代码行数 | shell+VNC glue：`main.rs` 819 + `vnc.rs` 171 = **990 行**；vendored `iced_term` **3021 行**（大部分上游代码） | UI TypeScript/CSS **3208 行** + `app/src/main.rs` **160 行** | native 终端主要靠 vendored 组件；壳本身不大 |
| 安全边界 | VNC 桌面尺寸上限、矩形越界、像素长度均检查后丢弃 | WebKit 进程边界 | native 攻击面更小但不是零；还需 fuzz |

## 实机验证摘要

| 验收点 | 结果 | 证据 |
|---|---|---|
| S1 壳：活动栏、侧栏、页签、状态栏、底部折叠行 | 通过；视觉token只做到近似，不是设计稿级还原 | `spike/native-ui/screenshots/shell-native.jpg` |
| S2 普通输入、回车、全屏程序 | 通过；`htop` alternate screen 实时渲染并恢复 | `spike/native-ui/screenshots/terminal-htop.jpg` |
| S2 窗口缩放行列变化 | 通过；`stty size` 从 `38 124` 变为 `34 101` | `spike/native-ui/screenshots/terminal-wide.jpg` |
| S2 中英文混排宽字符 | 通过；`abc中文xyz`、`汉字file` 等正确显示/对齐 | `spike/native-ui/screenshots/terminal-wide.jpg` |
| S2 拼音 IME 输入「你好」 | **通过**；候选窗出现，首候选上屏并送进 SSH shell，shell 返回 `你好: command not found` | `spike/native-ui/screenshots/terminal-ime-preedit.jpg`、`shell-native.png` |
| S3 VNC 显示 | 通过；连接 `spike · 1024×768`，xterm 画面可见 | `spike/native-ui/screenshots/vnc-final.jpg` |
| S3 鼠标点击/键盘 | 通过；修正 canvas 坐标后，点击 xterm 聚焦，按键注入并执行，画面显示 command not found/新提示符 | `spike/native-ui/screenshots/vnc-final.jpg` |
| S3 拖动 | 通过；补 pressed mask 后拖动 xterm 文本出现可见反向选择 | `spike/native-ui/screenshots/vnc-drag.jpg` |
| 终端压力 | 部分通过；CPU/内存优于 Tauri，但极端 yes 洪水暴露追平/不响应 | `spike/native-ui/screenshots/terminal-stress-native.jpg`、`spike/native-ui/screenshots/terminal-stress-tauri.jpg` |

## 截图

### 壳并排

| 设计稿 | native spike | 现有 Tauri |
|---|---|---|
| ![设计稿](design/2026-11-29-shell/s2-dark-1440x900.png) | ![native shell](../spike/native-ui/screenshots/shell-native.jpg) | ![Tauri shell](../spike/native-ui/screenshots/shell-tauri.jpg) |

### 终端中文/宽字符

| 拼音候选 | 上屏、宽字符、resize |
|---|---|
| ![IME](../spike/native-ui/screenshots/terminal-ime-preedit.jpg) | ![wide](../spike/native-ui/screenshots/terminal-wide.jpg) |

### VNC

![VNC](../spike/native-ui/screenshots/vnc-final.jpg)

## AI 摩擦清单

1. iced 0.14 文档/示例/API 不一致：`Padding` 四字段、`time`/`subscription` 路径、
   canvas `Action`、image handle 等都靠编译器反复试错。
2. `keyboard::listen()` 只报告未被 widget 捕获的按键；终端保持焦点时 VNC 收不到。
   需要改用 `event::listen_with` 自行处理 captured 事件，这一点很隐蔽。
3. iced canvas 的 `cursor.position()` 是绝对坐标，不是 canvas 内坐标；VNC 鼠标一开始
   全部偏移，必须改为 `position_in(bounds)`。
4. canvas 鼠标 drag 没有现成按钮状态；必须自己维护 pressed mask，否则移动事件会把
   按钮状态错误地发成 0。
5. `iced_term` 需要 vendored 补丁：CJK 宽字符字体回退（本次用 `Hiragino Sans GB`）
   以及 IME preedit/commit 到 PTY 的链路都要实机确认。
6. alternate screen 初看像「完全不工作」；实际要区分后端 grid 有内容、字体/渲染无
   输出、以及 shell 没进全屏模式三种情况。靠临时 debug 日志才定位。
7. GPUI 输入框冒烟 API 面很大，示例长；依赖链又在 `naga`/`termcolor` 处卡住，
   时间盒内无法形成有效对照。
8. macOS 输入法自动化本身不可靠：输入源按应用记忆，CGEvent Unicode 注入不等于真实
   IME；`IMKCFRunLoopWakeUpReliable`、候选窗时机、合成 Cmd+V 修饰键残留都制造过
   假阴性/假阳性。
9. `vnc-rs` 的事件/refresh 语义缺少清晰文档；Tight/ZRLE/Raw、BGRA 到 RGBA、
   CopyRect 都要靠实验确认。
10. scratch arm64 Ubuntu 没有 sudo 密码，不能用系统包安装 VNC；改用 userland deb
    解包。`archive.ubuntu.com` arm64 路径 404，必须走 `ports.ubuntu.com`；截断 deb
    还会导致 dpkg `unexpected end of file`。
11. 内存测量口径冲突：ps RSS、`top`、vmmap/`footprint` 对 native GPU 分配和 WebKit
    多进程呈现完全不同，单看任一数字都会误判。
12. 启动时间没有现成钩子，最后写 Swift/CGWindowList 工具测量「进程启动到窗口出现」。

## 路线建议

进入正式选型评估，但不要直接承诺替换 Tauri。下一步应先做两周以内的定点验证：

1. 修 iced_term 背压/批量渲染/滚动缓冲，重跑 `yes` 洪水；
2. 用 release 空窗口、无终端、无 VNC、有终端、有 VNC 四组实验拆清 native footprint；
3. 把 UI tick 和 VNC refresh 改为事件驱动/自适应，重测 10 秒空闲 CPU；
4. 对 VNC 输入做 keysym 覆盖、hostile rectangle fuzz，并消除全量 RGBA clone/纹理重建；
5. 再决定 iced 是否值得承接，或是否以更高成本转向 GPUI。
