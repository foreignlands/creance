# Linux-first 开发与验收

**日常在 Linux 开发，按平台分别验收。** 云端 Linux 是主开发环境；Mac 保留为
Lima/vz、WKWebView 和桌面体验的真机验证环境。CLI、Rust 业务逻辑和 React 工作台
共用一套实现，不把 macOS 分支删掉，也不为 Linux 另建一套 UI。

## 本地模型与 GPU 编程验收

Linux 来宾和主机复用[固定版本运行时下载及校验](../crates/creance/src/local-model-runtime.sh)。[来宾服务](../crates/creance/src/local-models.py)独立运行。在空 HOME 验证安装、选择、停止专用服务、重开与真实回复，区分公网、续传、预置层或离线回放。来宾下载必须核验出口。

[主机管理与推理](../crates/creance/src/gpu-host.py)使用 Python 3.11+ 标准库和系统 curl。主机检测只在点击后运行，不写目录，不读取个人服务。定位已有 `~/.local/lib/ollama/lib/ollama`、`/usr/local/lib/ollama`、`/usr/lib/ollama` 下的 CUDA 12/13 运行时以及 `~/.ollama/models/blobs` 中的固定权重。主机必须信任这些可执行文件和库。按需安装只写 `~/.local/share/creance/gpu`，目录锁串行化发布。安装和推理核对权重，按单卡空闲显存选择进程设备。建议值不是实际加载保证。

「复核私有权重」向 `/api/local-models/host/verify` 提交带令牌的空对象。仅检查私有目录的固定权重，返回 `missing`（无文件）、`partial`（仅有缓存）、`verified`（SHA-256 一致）或 `mismatch`（大小或摘要不符）。权限异常、锁冲突、文件替换和超时返回 409。该操作不查个人模型，不调用网络，不会发布缓存或删除文件。复核结果只描述本次读取。开始任务时仍需再次校验。

主机检查向 `/api/local-models/host/status` 提交 `{}`。首次安装和续传向 `/api/local-models/host/install` 明确提交 `{"route":"direct"}` 或 `{"route":"loopback","port":端口号}`（端口为非零的 16 位无符号整数）。安装请求拒绝空对象、任意地址和额外字段。用回环拒绝代理加 `NO_PROXY=*` 检查失败时无直连、无发布。另在空 HOME 分别验证断点续传和连续完整安装，记录来源、校验和最终状态。

[Rust 入口](../crates/creance/src/serve/local_code.rs)验证当前实例并建立固定 SSH 通道。[来宾端](../crates/creance/src/gpu-guest.py)只把明确选中的文件放入临时工作区，限制工具授权，使用独立 HOME 和随机令牌。模型调用经 SSH 标准流连接临时主机进程的私有 Unix 套接字。单次最多 3 + 2 × 文件数次请求。每份改动须有对应工具事件、内容变化和合法 Python。全部检查结束后发布候选目录。采纳按预览时的 SHA256 再检查，排他生成副本。请测试多文件、只采纳一份、重复采纳、篡改后拒绝、原件摘要与显存释放。显存驻留不能说明加速比。

## 开发顺序

1. **先建立可重复的首启基线。** 从当前 main 小批合入通用维护修复。在任何普通
   Linux 开发机上，从编译出来的 CLI 启动工作台，验证新 profile → 状态/内嵌页面
   → 初始化，但不跟真实订阅、账号、QEMU 或桌面工具链绑定。
2. **P1 完成一条单环境旅程。** 以 Rust 的状态和接口为准，从现有 P1 分支分批接入
   工作台、终端和错误反馈，不直接合整个原型。先做合成 profile 的可重复验证，再做
   QEMU/KVM 和 macOS 真机验证。未闭环前保留 legacy 入口。
3. **P2 做可恢复的向导，再做多环境。** 用户刷新、取消或重启后，按能确认的事实恢复，
   不把选中过节点当作联网验证通过。先做单 profile 的完整旅程，之后再加多 profile。
4. **P3 做可安装、可交接的试用包。** 优先验证首启必需组件的随包交付，确保来源和哈希
   可核对；整盘模板、签名及外部分发单独排期。合入代码不等于发版。

## 证据分层

| 场景 | 在哪里跑 | 通过意味着什么 |
|---|---|---|
| 快速开发门禁 | 云端 Linux；Rust、Node 22 与锁定依赖 | 工作区构建及 lint、API 类型、CLI 本地首启 HTTP/资产和 UI 测试通过。没有运行虚拟机。 |
| 合并门禁 | GitHub PR 的 Linux 和 macOS 作业 | 目标提交在各平台通过托管门禁，包括 Tauri 编译检查；不代表 app/VM 实际启动。 |
| Ubuntu 运行验收 | 有 QEMU 和可访问 `/dev/kvm` 的 Ubuntu x86_64 | 验证 J1 首启、J2 日常工作台、J3 故障与恢复。缺 KVM 时明确标未验，不以软件模拟或 CI 顶替。 |
| Mac 回归 | Apple Silicon 真机，Lima/vz、WKWebView | 验证 J1–J3、托盘、关窗再开、终端续用和视觉基线。macOS CI 不能替代。 |
| 发版 | 独立的打包/验收流程 | 新安装、更新和校验和通过；未签名包仅内部试用，正式分发另行确认。 |

J1–J3 的细则见 [产品规格](PRODUCT-PROMPT-0.10.md)。交接记录 commit、平台和
后端，分别写清通过、失败和未跑，附上最小复现或测试命令。未跑的测试不写成通过。

## 云端从零开始

准备 Rust toolchain、Node 22、npm、Git 和 ripgrep。Linux 门禁还需要 Python 3.11+、dpkg-dev、APT、GnuPG、openssl 和 ldd，用于离线验证桌面安装器与签名仓库。签名样本随仓库提供，不需要下载桌面应用。然后从干净分支运行

```sh
(cd ui && npm ci)
sh scripts/dev-check.sh
```

改了前端先运行 `(cd ui && npm run build)` 并提交生成物；新鲜度门禁比较提交
中的产物。快速门禁不替代 `sh scripts/ci.sh`。它不碰已有 profile，也不需要
代理订阅或账号。局部调试必须显式使用独立 `CREANCE_CONFIG`，不要复用宿主的
日常配置。云机缺 `/dev/kvm` 时继续做开发与接口验证，不绕开硬件验收。

## 来宾桌面

工作台只加载宿主提供的同源 `desktop.html`。启动工作台桌面前，SSH 在来宾用固定路径检查 `/usr/local/bin/creance-display --check`。该检查只打开编码器。查看器拿到第一帧并绘制成功后才会报告连接成功。原生 OAuth 客户端仍有独立的本地转发入口，共用 Xvnc 的 X11 桌面。工作台不会切换到这个入口。

### 依赖与安装

- 新来宾在有时限的工具链步骤中使用发行版软件包和随程序嵌入的 C 源码。安装脚本在私有目录编译，降权检查 libx264rgb，成功后原子替换目标。失败留在审计结果中。旧盘不自动补装。无版本旧记录只读，重新检查后以 `creance-toolchain-audit v2` 尾行证明新审计完整。单缺显示组件时终端仍可用。
- 在「应用」点「重新检查」会经一次 SSH 读取显示组件和四款原生应用。显示版本取自嵌入的源文件与构建命令，更新请求携带本次检查的摘要。仅在相同启动周期、文件摘要和能力状态下才会继续。来宾需有 GCC、X11 和 FFmpeg 开发包。编译、编码器自检和版本确认都在普通用户的私有临时目录完成。摘要回执先落在 `~/.creance-display`，原子改名后新连接选择对应程序。回执只能防止误选，无法抵抗控制同一用户的进程。首启审计和特权进程不执行用户目录程序。
- 验收时保留已有共享桌面，提交一次并重试旧摘要，确认第二次被拒绝。重启控制服务后重新检查，暂停再恢复查看，核对运行程序路径和原系统文件摘要。无编译条件、未识别的用户覆盖、签名失败或旧安装服务，应当分别验证结果不会被误报为更新成功。
- 新版来宾的应用安装服务在验证后的程序目录写入 `.creance-version`。工作台仅为可更新的受管安装显示入口。先保存工作并结束共享桌面，再分别验证同版、升级、拒绝降级、失败保留原目录与切换后复查。更新使用 [renameat2 的 RENAME_EXCHANGE](https://man7.org/linux/man-pages/man2/rename.2.html)，文件系统不支持时不会退回逐文件覆盖。
- 运行中只按连接启动来宾进程。XDamage 提供变化区域，MIT-SHM 读出 BGR0，XFixes 取指针图像与热点，XQueryPointer 检查来宾位置，XTest 负责输入。编译器和开发包会增加新盘的下载量与磁盘用量。
- 宿主使用 WebCodecs 解码 [H.264 Annex B](https://www.w3.org/TR/webcodecs-avc-codec-registration/)，需支持 High 4:4:4 Predictive。Ubuntu WebKitGTK 可用 [avdec_h264](https://gstreamer.freedesktop.org/documentation/libav/avdec_h264.html)。仅支持 H.264 4:2:0 的系统仍可能无法打开桌面。
- 在 Ubuntu 24.04 上运行 Linux CI 需 `xvfb xauth xterm xfonts-base gcc libc6-dev libx11-dev libxext-dev libxdamage-dev libxfixes-dev libxtst-dev libavcodec-dev libavutil-dev`。单独执行 `sh scripts/check-display-linux.sh` 会检查编码器并启动隔离 Xvfb 验证输入。不要把输入测试直接指向日常使用的 DISPLAY。

### 帧边界与回归

工作台打开和结束桌面、启动桌面应用的 POST 请求都必须携带当前 `instance`。状态不明时不要重试关闭。桌面页从地址片段读取首次连接的实例，切换实例时工作台卸下旧画面，不发送关闭请求。

`/api/desktop-ws` 使用工作台的来源和令牌校验。每次连接和后台恢复都要携带原 `instance`，服务端核对正在运行的实例后才升级连接。Rust 通过已有 SSH 身份和固定命令运行来宾程序，不接受客户端传入命令、地址或路径。来宾只传二进制数据，宿主不解释来宾 HTML。没有剪贴板、拖放或文件通道。

- CD/1 下行每条记录为 16 字节大端头和至多 16 MiB 数据。头依次为 CD、版本、种类、四个 16 位字段 x/y/宽/高和 32 位长度。种类 0 给出屏幕尺寸，1 为最多 16384 像素的 RGBA 区块，2 和 3 为无损 RGB 关键帧和差分帧，4 为指针热点与 RGBA 图像，5 为指针位置，6 为垂直滚动。起始关键帧覆盖全屏。只允许一条未确认的绘制记录，等待期间合并变化，光标独立同步。
- 只有宿主在固定 SSH 命令里提供 `CREANCE_DISPLAY_SCROLL=1` 且来宾支持时才发送种类 6。只复用上一次已确认、坐标和尺寸均相同的画面。逐行验证整个复制区，遇到小块更新或区域变化即失效。每连接最多保留 16 MiB 参考图。边缘过于复杂时仍发送完整的无损更新。
- 种类 6 载荷最多 65536 字节。前 6 字节依次是有符号源行偏移、顶部补行数、总补行数，各占 16 位大端。后接按顶部、底部排列的游程，每段为 16 位非零数量和 RGB 三字节。查看器核对偏移、总数和 131072 像素上限，在同一画布内复制并补齐两边后才确认。验收要记录实际命中次数，取确认时的帧序号，另在采样后比对整张图卡。
- 桌面、原生应用和工作台终端在启动时检查 `locale charmap`。非 UTF-8 或不可用时仅在启动进程中设置 `LC_ALL=C.UTF-8`。不要只检查语言名称后缀。独立 Xvfb 测试从 C 环境启动真实 xterm，让其子进程核对 PTY 收到的完整字节。KVM 验收还需经过宿主 WebKit 输入法提交、SSH 和来宾 X11，并且要在错误字符集下先观察到原反例。
- 上行每条命令用一帧带掩码的 16 字节消息。首字节 1 为物理键位和按下状态，2 为绝对坐标、按键掩码和滚轮，3 释放本次输入，4 提交一个 Unicode 标量，5 确认一次绘制。预编辑不发送。失焦、隐藏和断开需释放按键并归还临时键位。极慢应用、系统保留键、强制终止和多人同时操作同一席位仍有局限。
- 发布前用独立测试来宾验证实际大小、适应窗口、缩放拖动、光标主动跳转、组合键、输入法、刷新、后台和恢复。持续滚动时也要触发来宾主动跳转，防止等待空闲导致光标停滞。记录画面像素、实际读回次数、按键到绘制时间、进程 CPU 和内存，用同样的图卡比较。仅运行 Xvfb 或编译通过不能证明工作台可用。

## 旧来宾安装服务维护

这是供管理员在独立 Linux 维护虚拟机使用的离线工具。普通来宾没有管理员权限。不要给日常用户补 sudo，不要重跑首次创建脚本，也不要把来宾文件系统直接挂到宿主内核。[libguestfs 安全建议](https://libguestfs.org/guestfs-security.1.html)说明了隔离文件系统解析的原因。

支持由 83d11fb 或 cbe761e 生成的完整安装服务。工具核对原安装器和请求客户端的成对摘要、信任清单、目录权限、账户（会话登录 Shell 为 `/bin/sh`）、systemd 主单元及 AppArmor 文件。缺少安装服务、不同版本、服务目录内的未知文件或主单元被修改时拒绝操作。离线检查不解析 systemd 的额外覆盖配置，开机后用 `systemctl cat creance-desktop.socket creance-desktop@.service` 核实，出现非预期覆盖时停止采纳副本。显示组件、用户目录和已有应用都不在更新范围内。

1. 在 Linux 宿主用经验证的新版 CLI 导出工具。导出本身不打开虚拟机或用户配置。

   ```sh
   tmp=$(mktemp -d)
   CREANCE_CONFIG="$tmp/config.json" creance desktop-service-kit > "$tmp/kit.py"
   sha256sum "$tmp/kit.py"
   ```

2. 保存工作、关闭原环境，先确认可恢复的完整副本。保留原盘及其所有 backing 文件、身份和工作区映射。使用不联网、不共享宿主目录的可信 Ubuntu 维护来宾。将工具通过只读介质送入并复核摘要。维护机启动后只附加**停机副本**作为第二块盘，避免相同磁盘标识干扰启动。禁止并发挂载或把原盘接入维护机。
3. 在维护来宾控制台确认设备号、分区、挂载和容量。下面假定副本的单一 ext4 根分区已手动核实为 `/dev/vdb1`，工具位于 `/root/kit.py`。仅在维护来宾以管理员身份运行。遇到错误立即停止，保留原盘，不采用未确认的副本。

   ```sh
   lsblk -o NAME,SIZE,TYPE,FSTYPE,MOUNTPOINTS
   mkdir -p /mnt/creance-guest
   mount -t ext4 -o nodev,nosuid,noexec /dev/vdb1 /mnt/creance-guest
   python3 -IB /root/kit.py check
   # 确认输出 legacy 后执行
   python3 -IB /root/kit.py upgrade
   python3 -IB /root/kit.py check
   sync
   umount /mnt/creance-guest
   ```

4. 离线 `check` 返回 `current` 只确认文件。维护机完全停止后，隔离启动副本，在工作台「版本与更新 → 核验服务」检查。也可在启动后的副本内，以**原普通会话用户**从已核对摘要的只读介质运行 `python3 -IB /media/kit.py verify`（按实际路径调整），应输出 `current`。核验逐个检查出口锁、套接字单元及服务模板配置，确认套接字属主和 0600 权限，并唤醒服务确认实际响应，不下载应用。不要用一条 [systemctl is-active](https://manpages.ubuntu.com/manpages/noble/man1/systemctl.1.html) 合查多个单元，任一活跃就会返回成功。
5. 工作台核对请求前后的实例名，不能排除同名重启。若期间切换或重启，先确认正在使用目标副本，再重新核验。在「应用」重新检查并打开原应用，对照原文件摘要、项目、身份、用户设置。缺少版本回执的旧应用应能打开且不能受管更新。确认这些结果后才决定是否采纳副本，工具不自动切换磁盘。
6. 若服务或应用未恢复，先关停副本。可直接保留原盘继续使用，或在维护机按相同方式重新挂载副本。确认 `check` 返回刚升级的 `current` 后，执行 `python3 -IB /root/kit.py rollback` 并再次 `check`，确认 `legacy`，同步和卸载，开机复核 `verify` 也应返回 `legacy`。回滚只涉及安装服务，无法撤销测试后用户自行修改的数据。

安装器目录与同盘的 `.creance-desktop.rollback` 通过 [RENAME_EXCHANGE](https://man7.org/linux/man-pages/man2/rename.2.html) 交换。任一侧被修改，工具会拒绝替换。目录同步或校验失败会尝试逆向交换。断电或同步结果不明时，先重新检查，勿删除恢复目录或跳过验证。

## Ubuntu 宿主更新

[Ubuntu 24.04 amd64 稳定源](https://foreignlands.github.io/creance-apt/)使用独立公开仓库 [foreignlands/creance-apt](https://github.com/foreignlands/creance-apt) 的 [GitHub Pages 分支根目录](https://docs.github.com/en/pages/getting-started-with-github-pages/configuring-a-publishing-source-for-your-github-pages-site)（main）。请先确认[本次发行记录](https://github.com/foreignlands/creance/releases/tag/v0.10.1)已公开。

首次向导和工作台的「版本与更新」可查看运行版本。系统版按需只读本地 APT 索引，索引可能过期。检查不会添加软件源、刷新公网索引或静默安装。用户目录版与系统 deb 版应保持分离，先确认实际运行的 CLI、桌面文件的 Exec 与 dpkg 的归属。用户级菜单会遮住系统入口，系统更新无法替换其指向的个人二进制。

### 发布方离线准备

需要 Linux、Python 3.11+、dpkg-dev、APT 和 GnuPG。先通过版本及安装验收。按 [Debian 版本唯一性](https://www.debian.org/doc/debian-policy/ch-binary.html#uniqueness-of-version-numbers)保存每次发布的原始包。使用独立审核通过的包摘要和实际签名密钥的完整 40 位指纹（若由子密钥签名则用子密钥指纹）。专用密钥只使用允许公开的身份，`PRIVATE_SIGNING_HOME` 是发布者独占的绝对目录，权限 0700，位于仓库和输出树之外。两次输出均选取不存在的新目录，父目录须已存在且不经符号链接。

以下为首次发行。签名后先单独复核并留存 `dists/stable/InRelease` 的 SHA-256，再用审核通过的值填写第二步的 `APPROVED_INRELEASE_SHA256`。

```sh
python3 -IB scripts/test-apt-repository.py
sh scripts/check-release-version.sh "$RELEASE_TAG"
GNUPGHOME="$PRIVATE_SIGNING_HOME" python3 -IB scripts/build-apt-repository.py \
  "$APPROVED_DEB" "$APPROVED_SHA256" "$SIGNING_FINGERPRINT" "$NEW_SNAPSHOT" --initial
sha256sum "$NEW_SNAPSHOT/dists/stable/InRelease"
```

```sh
GNUPGHOME="$PRIVATE_SIGNING_HOME" python3 -IB scripts/prepare-apt-pages.py \
  "$NEW_SNAPSHOT" "$APPROVED_INRELEASE_SHA256" "$SIGNING_FINGERPRINT" "$NEW_PUBLIC_ROOT" --initial
```

后续每次只允许一人按顺序发布。从独立发布记录核对历史快照及摘要，不能把 Pages 输出目录当作输入快照。两个脚本的历史参数不同。

| 步骤 | 替换末尾的 `--initial` | 如何选择快照 |
| --- | --- | --- |
| 签名 | `--previous "$LAST_SNAPSHOT" "$LAST_INRELEASE_SHA256"` | 最近一次实际发布的快照，包含同版续签。后续禁止重置为首次发行。 |
| 暂存 Pages | `--previous "$OLDER_SNAPSHOT" "$OLDER_INRELEASE_SHA256"` | 上一个不同版本的快照。续签仍要保留那个旧包。没有更早版本时仅此步继续用 `--initial`。 |

`InRelease` 有效七天。建议最迟第五天续签并监测到期，即使包没有变更。同版本只能用完全相同的包续签，工具复用其索引。若密钥需轮换，先另行演练客户端信任迁移，不能跳过历史校验。

审核 `NEW_PUBLIC_ROOT` 内的 `dists/`、`pool/`、`.nojekyll`、专用公钥 `creance-archive-keyring.gpg`、Deb822 文件 `creance.sources` 和 `creance.pref`。不得上传私钥、密钥目录、内部记录或复用测试源和测试密钥。暂存器按 [GitHub 单文件限制](https://docs.github.com/en/repositories/working-with-files/managing-large-files/about-large-files-on-github)拒绝超过 100 MiB 的包。它只保留本版和上一个不同版本的包。若更早版本的索引仍在有效期，需延后切换或另行核验并保留对应包，不可直接覆盖线上目录。获准发布后先确保不可变的包可取，再一致切换索引，并从独立干净来宾核对签名、安装及升级。

### 签名续期（只供发布者）

- 本地用户级计时器每 12 小时检查，错过后在用户管理器下次启动时补跑。七天有效期剩余四天以内才重签。需要本机运行、已解锁的用户钥匙串、可用网络和有仓库写权限的 GitHub CLI。不要给客户端部署计时器。不要把私钥放在 Pages 或主仓库。
- 仅使用独立审核过的 `scripts/renew-apt.py` 和相邻 `build-apt-repository.py` 的固定副本。运行目录应为仅发布者可访问的私有目录，内含首次批准的 `approved/` 快照。指定仅有签名子密钥的 `GNUPGHOME`，从用户钥匙串经匿名文件描述符解锁。认证主密钥独立保管。命令为 `python3 -IB renew-apt.py "$SIGNING_FINGERPRINT" "$APPROVED_INRELEASE_SHA256"`。初始参数始终指向这一版最初核准的快照。
- 每次先重验本地签名、索引、版本和包摘要。只提交新的 InRelease。保存待提交内容和 `renewal.json`，若推送回执丢失，先比对 GitHub 实际内容。发现未批准改动即停。核对 Pages 生效可能需要等缓存刷新。用 `systemctl --user status creance-apt-renew.timer` 和 `journalctl --user -u creance-apt-renew.service` 查看运行记录。
- 发布下一版本前暂停计时器，核准当前在用的远端索引与最近确认的摘要。为下一次签发复制旧快照，在副本中换入该索引并核验后按上表使用。新版本启用独立运行目录和审批记录，先核验再重新开启计时器。源根目录中另行维护的首页和许可证也要更新。勿用重置历史或关闭有效期检查的方法修复失败。

### 接入稳定源

适用于尚未安装或已经使用系统包的用户。个人目录版请先保留原渠道。请从独立可信渠道核对以下指纹和文件摘要，再在空目录下载。已有同名文件、旧源或同域 APT 配置时先停下核对，避免覆盖。

- 认证指纹 `497CC8BFD096879AB76ED7DBDB79CC1A66BE0995`
- 签名子密钥 `655AA908A1A528CC4F1F4EEC4E84A561058CDBE3`

```sh
set -e
base=https://foreignlands.github.io/creance-apt
for file in creance-archive-keyring.gpg creance.sources creance.pref; do
  curl -fsS --proto '=https' "$base/$file" -o "$file"
done
sha256sum -c - <<'SUMS'
8d5e442aaffda93f216f1b21a82bab94ecb37fc7f034c19cde73f2cfbffbf505  creance-archive-keyring.gpg
e58c92376dd2fad3afb18eb13f52f6a6573afc5244e81fe995409c1fca5e56f7  creance.sources
1aebc15b9f3f2d68bbd426842a94a29f9d5afcd9b10a6c052a0ac2eb398fb06d  creance.pref
SUMS
gpg --show-keys --with-subkey-fingerprint creance-archive-keyring.gpg
```

确认指纹、文件内容和系统授权后再运行下段。首次安装可用 `sudo apt install creance`。已安装系统包时先看模拟结果，核对来源和变更范围后再用软件更新器升级。

```sh
(
  set -e
  for dest in /etc/apt/keyrings/creance-archive-keyring.gpg /etc/apt/preferences.d/creance.pref /etc/apt/sources.list.d/creance.sources; do
    if [ -e "$dest" ] || [ -L "$dest" ]; then echo "Already present: $dest"; exit 1; fi
  done
  sudo install -m 0644 creance-archive-keyring.gpg /etc/apt/keyrings/
  sudo install -m 0644 creance.pref /etc/apt/preferences.d/
  sudo install -m 0644 creance.sources /etc/apt/sources.list.d/
  sudo apt-get update --error-on=any
  apt-cache policy creance
)
```


1. 用户明确选择加入后，由管理员经独立可信渠道核准公钥和签名指纹。核对 Deb822 文件仅指向 `https://foreignlands.github.io/creance-apt/` 的 stable/main、amd64，[Signed-By](https://manpages.ubuntu.com/manpages/noble/man5/sources.list.5.html) 指定 `/etc/apt/keyrings/creance-archive-keyring.gpg` 和带 `!` 的精确签名指纹。先排查源和文件冲突，再安装专用公钥与 `/etc/apt/sources.list.d/creance.sources`，确保 `_apt` 可读。用 APT preferences 限制此来源仅提供 creance。[Pin: origin 只能区分主机](https://wiki.debian.org/DebianRepository/UseThirdParty#Standard_pinning)，若同域另有 APT 路径则停止接入，先解决域名冲突。禁止覆盖已有配置、使用 trusted=yes、全局密钥或关闭过期检查。
2. 由系统更新器刷新列表，显示当前版本、候选版本和变更摘要。管理员可运行新版 deb 中的 `/usr/lib/creance/plan-apt-upgrade`，源码树可运行 `sh scripts/plan-apt-upgrade.sh`。它只读本地索引，打印 APT 来源和候选版本，仅当已装与候选均为稳定版且候选严格更高，才模拟指定版本的升级。无系统安装记录时停止。索引过期、刷新出错、来源不符或计划有意外变更时都应停止。预览不负责验证源的归属，也无法阻止其他软件更新器独立安排重装。APT 在依赖元数据变化时可能重装同版本，参见 [Debian 记录](https://bugs.debian.org/1149125)。即使只修复打包问题，更换发行包也要递增版本。
3. 先保存工作，等待安装与备份完成，从托盘真正退出。经用户系统授权才由包管理器升级。重启后验证 CLI 与桌面版本、入口、原环境与应用。故障时保留数据，发布经验证的更高版本修复包。APT 校验发布者和包完整性，无法自动恢复已更改的用户数据。参见 [apt-secure](https://manpages.ubuntu.com/manpages/noble/man8/apt-secure.8.html)。
4. 旧用户目录安装保持原样，另行提供可确认的单次迁移。宿主更新不触发来宾维护、不下载 Agent、不重写项目。macOS 另走经过签名和公证的发布流程。
