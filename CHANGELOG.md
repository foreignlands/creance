# Changelog

## 2026-12-15（P1：状态接口说清环境是什么，节点说出自己的地区）

- **`/api/status` 多了 `environment`（名称、主机名、规格）和 `exit_drift`。** 每一项都是后端真有的事实，
  没有就是 `null`，不拿别的顶上。
  - `environment.name`：业主给环境起的名字，来自配置里新加的可选字段 `name`；没起名就是 `null`。
    目前除了直接改配置文件还没有起名字的入口（向导的「命名环境」在 P2）。名字不进两个指纹：改名
    不会锁住运行中的环境，也不会被当成首启的承诺变了。
  - `environment.hostname`：环境被供给时用的主机名，读的是 profile 里的记录。以前唯一读它的函数在
    文件不存在时会顺手生成一份身份并落盘——状态接口要是调它，身份就由「谁先来读」决定了。现在多了
    一个只读的读法，没有记录就是 `null`。
  - `environment.specs`：后端自己报的核数、内存、磁盘（字节）和架构，来自 `limactl list --json`——是
    「它以什么在跑」，不是「创建时要了什么」。问一次同时得到「在不在跑」和「以什么在跑」，状态接口
    没有多花一次 `limactl`。三项缺任何一项就是 `null`，不拿一半的规格冒充。QEMU 后端（Linux）目前
    只回答在不在跑，规格是 `null`。
  - `exit_drift`：守护进程启动以来有没有采样从别的出口出去过。范围就是守护进程这一条命——`false`
    只说明没有过，不说明此刻核过；没有守护进程时这个字段不出现。盾牌没有用它。
- **`/api/nodes` 的每个节点多了 `region`**（ISO 3166-1 的两位代码）。订阅不带地区，只有名字：从名字里
  读旗帜表情、国家或城市的中英文名、大写的两位代码。名字说了两处不同的地区（中转、洲名），或者
  什么都没说，就是 `null`，不猜。**这是名字的说法，不是核实过的位置。** 两位代码正好是常用英文单词的
  国家（IN、IT、NO、AT、BE）只认全名，所以「AI」永远不会被读成安圭拉。
- **实机**（scratch profile，虚拟机停着）：`environment.name` 是 `null`，主机名和记录里的一致，规格是
  4 核 / 8 GiB / 24 GiB / aarch64。46 个真实节点里 45 个读出了地区（14 个不同的地区）；剩下那一个名字
  里同时说了两个地区，按规则是 `null`。过程中没有打印任何节点名。
- 界面的类型文件（`ui/src/api/types.gen.ts`）跟着重新生成；没有改任何界面。门禁绿（Rust 424、界面
  77）；变异 15 个，全部红在点名的测试上。

## 2026-12-15（夜审第 8 轮之后：通路的修复要两次探针佐证，隧道断了会重新拉起，修不好就收闸）

第 8 轮夜审立的另外三条：F-159、F-160、F-161。三条都和安全核心有关，**要过第 9 轮夜审才算完成**。

- **探针连着两次说同一处坏了，才动手修（F-160）。** 以前探针判一次 `noroute`（客体自己的出口路由不通）
  就重起客体里的出口核心。探针的每一步只有五秒，下载把它挤超时也会判成 `noroute`，于是一个正在干活的
  核心被结束，在途的下载跟着断。现在路由缺失、隧道不通这两种都要连着两次探针都这么说才修；材料缺失
  仍然一次就重推（文件在不在，看一眼就知道）。第一次判到第二次之间，状态里写的是「正在确认」，不再是
  「正在重起」。
- **隧道不通有了修复动作，修不好会收闸（F-159）。** 以前探针判 `coredown` 只计数、没有任何动作：闸
  开着、租期照续，客体里的网络却已经不通，一直挂到 30 分钟的硬上限。12-14 晚安装器下载中途断网的
  那两次就是这个样子。现在：
  - 探针的最后一步按 curl 自己的状态码分三种。经隧道走得通，是客体自己的路由坏了（`noroute`）；连
    不上客体里的隧道端口（状态码 7），是新加的 `notunnel`；其余——等到超时的、接了连接却不成事的——
    还是 `coredown`。后两种说的都是隧道这一段，修法一样，只是状态里的话不同。
  - 修法是在宿主上把反向隧道**当场结束**（只结束 pid 文件证明是自己起的那个进程），看门狗下一个
    tick 重新拉起它。审计给的建议是重起客体里的出口核心，这里没有照做：探针的这一步本来就绕开了
    客体的出口核心（正是靠它区分「路由坏了」和「隧道坏了」），核心不在出问题的那一段上。这一条留给
    第 9 轮复核。
  - 每次授权的修复次数不变（三次），几种修法共用一份。次数用完了，客体还说不通，闸就自己收掉，原因
    写的是「客体的网络通路不通，自动修复没有成功；请重新联网，仍未恢复时重启环境」。盾牌变成红色的
    「已断开」，推荐动作是「重新联网」。以前闸会一直开着，把一个没有网的客体留在那里。
  - 状态里多了三个计数：`wire_heal_restart`（重起客体核心）、`wire_heal_retunnel`（重新拉起隧道）、
    `wire_give_up`（收闸）。
- **租期旁边的注释如实了（F-161）。** 原来写「容忍漏掉两个样本」，只对「样本没发出去」成立：续租要
  连续两个采样通过，连着两次失败之后，第二个通过的采样最早也在租期到期的那一刻才落地，也就是必然
  收闸；只失败一次，余量最差也只有几秒。参数没有动（60 秒）。放到 90 秒就能容下连着两次失败，这
  是业主的决定，记在待办里（D10）。
- **实机（macOS，Lima vz，客体 aarch64，真出口，闸开着；`wire-break.sh`）。** 每一种故障都是主会话
  故意制造的，新旧两个二进制对照：
  - **停住宿主上承载 wire 的 ssh**（SIGSTOP，一个不再应答的隧道）：探针的两步都超时，判 `coredown`。
    旧版 86 秒里 5 次 `coredown`，wire 一直是「退化」，闸开着、租期照续，直到把 ssh 放开才恢复。新版
    第 12 秒第一次 `coredown`（正在确认），第 37 秒第二次，停住的那个 ssh 当场被结束，第 40 秒新的隧道
    （新的 pid）起来，wire 就绪——不用等故障自己消失。
  - **停住客体里的出口核心**（SIGSTOP；在客体的 Linux 上，被停住的进程收到 SIGTERM 也不退，是一个
    「重起不了的核心」）：数据面超时、经隧道正常，判 `noroute`。旧版 230 秒里 16 次 `noroute`，闸开着、
    租期照续，三次重起都打在停住的进程上。新版第 8 秒第一次 `noroute`，没有重起；第 24 秒第二次才重
    起。这一轮授权之前已经用掉一次（拉隧道），加上两次重起，三次修复的次数在第 56 秒用完，闸自己收
    了，原因就是上面那一句。把核心放开，它按排队的信号退出、systemd 重起；像用户那样再 `gate-open`，
    4 秒返回，wire 就绪。
  - **只停住核心 30 秒**（新版）：第一次 `noroute` 没有重起，第二次才重起；核心一放开就换成了新进程，
    第 51 秒 wire 就绪，闸全程开着，只用了一次修复。
  - **直接杀掉宿主上承载 wire 的 ssh**（SIGKILL）：新旧一样，3 秒内重新拉起，wire 始终就绪。这一条
    原本就会自己好，也说明当场结束隧道之后客体会立刻放掉端口。
  - 变异 19 个，全部红在点名的测试上；干净基线绿。
- **没有做成、没有变的**：
  - 12-14 晚安装器下载中途断网的那两次，**原因仍然没有查清，也没有复现**；这一节修的是「断了之后没人
    管」。那两次采样到的判定是 `coredown`，今晚把隧道停住时得到的也是 `coredown`，但这只是形状相同。
  - `notunnel` 在实机上没有出现过：客体的 sshd 在宿主端死掉时立刻放掉端口，造不出「宿主的 ssh 还活着、
    客体的端口却没人接」。它只有测试里的替身。
  - 闸开着但隧道重新拉不起来（比如客体的端口被一个不退的旧会话占着），或者材料一直推不进客体：探针
    跑不了，闸仍然会开着。没有修，记在待办里。
  - 客体 sshd 的 `ClientAliveInterval` 没有配置，宿主端死掉之后客体一侧的会话进程可能留着（今晚看到
    一个，不带端口转发，无害）。没有动。

## 2026-12-15（夜审第 8 轮之后：落盘脚本先清路再写，面板安装器失败时说实话）

第 8 轮夜审复核了上一节的三条（F-156、F-157、F-158）：都是「已修复且变异确认」。这一节是它新立的
六条里先修的四条（F-162、F-163、F-164，以及 F-158 留下的一处）；F-159、F-160、F-161 还没有修。

- **落盘脚本先清掉挡在路上的东西，再把文件的权限定成 0600。** 送进客体的闸门材料
  （`.creance-gate`、`.creance-wire`）落盘之前，先删掉同一路径上原有的文件、软链或命名管道，再写入、
  读回核对，最后 `chmod 600`。
  - 以前只靠 `umask 077`，它只管新建的文件：已经以宽松权限留在那里的文件，之后每次推送都只换
    内容，权限不变（F-164）。
  - 指向别处的软链以前会被写穿；现在软链被换成真正的文件（F-164）。材料「写进去了」仍然以读回
    一致为准，没有变。
  - 会话用户在那个位置留一个没有读者的命名管道，写入会一直挂到这次推送超时——上一节里
    `creance up` 被拖到 223 秒就是这个（当时给 `up` 加了时间封顶）。现在管道先被删掉，写入不再
    挂住。
  - `up` 用的那段落盘脚本多了一条钉：它只写文件，不带看门狗在 vsock 形态下才有的「重启转发器」
    那一步。在 macOS 上那一步会让转发器和隧道抢端口（F-162）。
- **`up` 的重试循环：测试不再用真的 `sleep`（F-164）。** 时钟由测试掌握，所以窗口的边界（到期
  那一刻不再发起新的一次）和「最长等到窗口加一次预算」都有了断言；以前把边界 `<` 改成 `<=`
  测试不会红。行为不变。另外，`up` 等完客体还是没接下材料时，现在会出一行警告——以前一声不响，
  只靠守护进程继续推。
- **面板安装器失败时说的话（F-163）。**
  - 以前任何失败都附一句「检查 guest 出口连通性」，而且只回显输出的最后一行的前 140 个字符。
    12-14 晚实机上的三次失败里，一次是缺 `bzip2`（被告知去查网络），一次只显示了一行下载进度条。
  - 现在带回安装器最后几行原话（去掉进度条），提示只给原话支持的那一种：解包或缺东西、下载
    地址打不开、网络错误。网络错误还会说上此刻的实际状态——闸关着、通路断了、还是通路其实
    是通的（那就是暂时的，可以再试一次）。看不出原因就直说看不出；闸关着的时候先说闸关着。
  - **goose 在 arm64 上先说明装不了。** 它的 Linux arm64 安装包是 `.tar.bz2`，环境里没有
    `bzip2` 时，安装还没开始就说明缺什么，不再死在解包里。面板上这一项的说明也写了。
    x86_64 的客体上这道检查不生效，装不装得成没有试过。
- **实机（macOS，Lima vz，客体是 aarch64）**：旧文件、软链、命名管道这三种挡路的东西都被换成了 0600
  的真文件，命名管道 1 秒后就不再是管道；位置上放一个目录时 `up` 21 秒返回并出了那行警告；开闸之后
  `.creance-wire` 也是 0600。闸开着时装 goose，面板原样带回上面那句说明；闸关着时装 Claude，面板说
  「闸是关着的，客体没有网络」——第一版在这里说的是「看工作台的网络状态」，因为关闸之后守护进程就
  没了，被当成了状态未知，是实机跑出来才改对的。变异 12 个，全部红在点名的测试上。

## 2026-12-14（宿主连客体：ssh 只读自己的配置；闸门材料的两处补强）

- **宿主连客体的 ssh 不再读任何配置文件。** 第 7 轮夜审把这条判为「可选」（F-157）；主会话自己
  量过之后做了。命令行上的 `-o` 能压住 `ControlMaster`、`ForwardAgent` 这些，但压不住端口转发
  （OpenSSH 10.5，用 `ssh -G` 量的）。宿主用户的 `~/.ssh/config` 里一条 `Host *` 下的
  `RemoteForward`，每一次产品发起的 ssh 会话都会把它带进客体——等于把宿主的一个端口递给沙箱。
  这台 Mac 现在的配置里没有这种规则，所以是潜在问题，不是现役问题。
  - 连接现在以 `-F /dev/null` 开头，只认命令行上自己的选项。另加四项，各自单独成立：不转发
    宿主的 ssh agent（`ForwardAgent=no`）、不转发 X11（`ForwardX11=no`、`ForwardX11Trusted=no`）、
    连上之后不在宿主上跑命令（`PermitLocalCommand=no`）。
  - 两层各有测试，都拿 ssh 自己的解析器执行（`ssh -G`，只打印、不连接）。一层证明读到的全部
    来自命令行：没有控制套接字、没有转发、没有本地命令、没有代理跳板。另一层把宿主的配置放
    回去、写满最坏的内容，证明命令行的选项对除端口转发之外的各项都赢——所以要两层。变异：
    去掉 `-F /dev/null`，两个测试都红；各去掉一个 `-o`，第二个测试红（共 7 个）。
  - **实机（macOS，Lima vz）**：新旧两个二进制在同一个客体上对照，面板检测、工作台终端、
    裸终端、桌面页的连接都与旧版一致；`creance up` 7 到 9 秒；`gate-open` 7 到 9 秒返回，wire
    报「就绪 — ssh 反向隧道在运行」，也就是反向隧道在不读配置的连接上照常建立。
  - **没有实机的**：Linux。QEMU 和 vsock 形态走的是同一个函数，只做了静态判断；两个测试用的是
    IP 形态的目标。托管 CI 要等推送之后才跑。
  - 没有变的：`creance shell`、`creance claude` 仍走 Lima 自己的通道（第 7 轮已记）。
- **闸门材料落盘的 `umask 077` 有测试守着了（F-156）。** 行为没变：落盘脚本一直带着 `umask 077`，
  只是它被删掉时没有测试会叫。现在落盘的执行测试让替身客体用 `umask 002`（真实客体上 ssh 会话的
  umask 就是 0002），断言落盘的文件是 0600；另有一条测试钉住脚本原文。实机（开闸之后，在客体
  里看到的）：`.creance-gate` 和 `.creance-wire` 都是 `-rw-------`，属主是会话用户。
- **`creance up` 等客体现行接下闸门材料（F-158）。** 原来 `up` 末尾那次材料同步把「ssh 跑完了」
  当成功：客体还没就绪时 ssh 很快失败，也算数，40 次重试实际只剩一次。现在按脚本的退出码判
  （写进去、回读一致才算接下），没接下就隔半秒再问，前后一共最多 20 秒。接不下时 `up` 照样
  返回 0：gate 守护进程之后会继续推送，这一步是开机时抢在前面的那一次。
  - **封顶是实机量出来的。** 会话用户在客体里放一个没有读者的命名管道
    （`mkfifo ~/.creance-gate`），落盘的写入就会挂住，每次重试都要等满 5 秒的预算。按次数算的
    循环（40 次）让 `creance up` 等了 223 秒才返回，返回的还是 0——新旧二进制一样，是原有的
    问题，不是这次改出来的。现在按时间封顶：同一个场景 23 秒。变异 8 个都红在点名的测试上
    （窗口缩成一次预算、放大到几分钟、循环改回按次数算、不等了就返回、去掉间隔等）。
  - 实机上分不出修复前后：`up` 之后控制材料都在客体里（新二进制上核对过是这一次 `up` 写
    进去的：客体文件第一行的端口和宿主 gate 记录里的一致，权限 0600），但 gate 守护进程自己
    也会推，旧二进制最后也是这个结果。这条修复要管的是 vsock 形态下控制面来得慢的那一段，
    **没有实机**（Linux 搁置）；只有单测和变异。
- **面板的真实安装补上了**（12-14 晚，真出口，闸开着，客体是 aarch64）。上一节写「没做到」的
  那件事：Claude Code、Kiro、opencode 三个都从面板装成了（37、22、36 秒），面板显示「已安装」，
  工作台终端能启动它们，`creance up` 不再提醒「未安装的 Agent」。
  - **goose 装不了。** 它的安装脚本在 arm64 Linux 上下载的是 `.tar.bz2`，解包要 `bzip2`，环境里
    没有，会话用户也装不了——和 npm 一样是结构性的。面板现在还提供这一项，没有改。
  - **同一个安装器时成时不成。** 四次连着装的运行里有两次，客体在某个安装器下载进行中失去了
    联网，随后域名解析不了；另两次和一次单流的 100 MB 下载都正常。原因没有查清：读代码看到的
    三种可能记在 `docs/OPEN-ITEMS-2026-12-13.md` 第二节，交给第 8 轮夜审。
  - Kiro 和 opencode 装失败的那两次，面板只带回了输出的最后几行（opencode 那次是一行进度条），
    看不出是什么原因。

## 2026-12-14（Agent 面板对齐客体实况：装了就要认得，装不了的要明说）

- **面板认得装好的 Agent 了（F-153）**。安装脚本把命令放在会话用户的主目录下
  （`~/.local/bin`；opencode 在 `~/.opencode/bin`），而客体里没有哪种 shell 的 PATH 带这些
  目录。原来面板只在那条 PATH 上找：安装成功之后照样显示「未安装」，点图标开终端是
  `claude: not found`，`creance up` 也一直提醒「未安装的 Agent：claude」。
  - 注册表里每一项记下自己的命令会落在哪些目录。面板的检测和工作台终端的启动都先把这些
    目录放到 PATH 最前面（跟 Ubuntu 的 `~/.profile` 一个次序）。裸终端也带上所有安装器会用
    的目录，装完就能在里面直接敲。
  - 工具链审计（`creance up` 的警告和盾牌判定读的那份）到主目录下找它点名的那一个 Agent，
    只按那一个路径找。审计用的「可信 PATH」仍然只有管理员的目录，F-149 不变。
  - **实机对照**（同一个客体，前后两个二进制）：在 `~/.local/bin` 和 `~/.opencode/bin` 放了
    7 个命令。之前：面板 7 个全是「未安装」，终端报 `exec: claude: not found`，裸终端里找不到。
    之后：7 个全是「已安装」，终端运行的就是放在那里的命令，`up` 不再把它列为未安装；拿掉
    之后又回到「未安装」。14 个变异体都在点名的测试上转红。
- **装不了的三项不再提供安装**：codex、Gemini CLI、aider。它们的安装命令要 npm、pip 或 pipx，
  客体里一样都没有（2026-12-14 在真实客体上核实：有 node，没有 npm、npx、pip、pipx、uv），
  而且首次开机之后环境里没有管理员权限可以补装。面板现在写「装不了」和原因。
  - codex 官方另有免 npm 的安装脚本（`install.sh`，落在 `~/.local/bin`；2026-12-14 核实它在
    发行件里）。接入它是新功能，这一步没有做，记在待办里。
- **goose 的安装地址换了**。仓库迁到了 `aaif-goose/goose`，发行件里原来的 `install.sh` 没有
  了（面板指的地址是 404），现在是 `download_cli.sh`，仍落在 `~/.local/bin`。新地址取回来看
  过，**没有在真实网络上装成过**（见下一条）。
- **这一步没做到的**：面板自己的安装脚本在真实网络上装成一次。隔离环境首次开机时没装上出口
  核心，客体里域名全部解析不了，四个安装器都如实报了「Could not resolve host」。要一个工具链
  完整的环境才能补上。
- **顺带核实到的网络事实**：在这台 Mac 的网络上，`https://claude.ai/install.sh` 返回的是
  「App unavailable in region」网页。面板会如实拒绝执行（「安装地址返回的不是脚本」）。
  也就是说，在这个网络上 Claude 不经代理装不上。

## 2026-12-14（就绪判定：盾牌说什么，由后端判定）

- **状态接口给出盾牌的判定（F-147 的后端一半）**：`/api/status` 多了 `readiness`——盾牌的
  颜色（就绪 / 提醒 / 故障 / 未知）、一句话文案、原因、唯一推荐的动作，以及「安全与连接」
  面板的三行（环境、网络、安全检查）。身份一行等后端有了真实字段再加。
  - 判色按设计规格第 5 节。agent 的核心工作（联网干活）被阻断就是**故障**：环境停止、
    没有创建完、配置在创建之后改过、**工具链不完整**、网络未连接或已断开、出口异常、
    上一次安全检查没有通过。核心工作没被阻断、但有该知道的事才是**提醒**：没装 Agent
    命令行、还没核对过环境里装了什么、网络授权 5 分钟内到期、安全检查超过 7 天没跑或
    从没跑过。拿不准时用红色。
  - **后端没有的事实一律是「未知」，不会因为缺一个字段就变绿。** 正在创建、正在连接
    也是未知，不是绿也不是红。
  - 刚创建完、还没连接网络时，判定是故障「网络未连接」，推荐动作是「连接网络」。
  - `environment_ready` 保留不变，只表示「首次启动的流程走完了」。它和 `readiness` 并排
    放着，界面以后读后者。**界面还没有读它**：旧工作台和向导最后一屏仍显示原来的话，
    要等 P1 的新壳（按规矩先出稿给业主看）。在那之前，如实的只有命令行里 `creance up`
    的警告和这个接口。
  - 判定是纯函数。13 个单测加 1 个接口测试覆盖每条判色规则，包括实机上发生过的那一种
    （标记说就绪、客体缺出口核心 → 故障「环境不完整」）。**没有实机截图**：这一步没有
    碰界面。

## 2026-12-14（夜审第 6 轮之后的修复：宿主问客体的话，不再经过会话用户能改写的通道）

- **更正上一节**（F-149 的残留）。上一节写「与会话用户同一身份、并能控制脚本运行环境的进程
  仍可代答，真实通道上够不到」。后半句是错的。第 6 轮夜审指了出来，实机也复现了：会话用户
  在自己的家目录里放几个文件，就能在真实通道上改写宿主听到的回答。
  - `~/.bashrc`。Ubuntu 的 bash 有一条为 sshd 加的规则：以 `-c` 启动的非交互子进程也读它。
    `limactl shell` 更进一步，把每条命令包在一层登录 bash 里。**macOS 上产品原先恰恰走的是
    `limactl shell`。**
  - `~/.ssh/rc`。sshd 在每条命令之前都执行它。
  - `~/.ssh/authorized_keys` 里钥匙行首的 `command=`。之后每一次新认证的连接都改跑它。
    这一条活不过一次重启：每次开机它会被重写成干净的钥匙。
- **通道归 root 所有（N8；F-149、F-151）。**
  - 供给脚本每次开机由 root 放一个 sshd 配置片段：不执行用户的 rc 文件、不读用户的环境
    文件、钥匙只认 root 持有的副本（只收「类型 + 公钥」两段，行上的选项不带走）。会话用户的
    登录 shell 改成 `/bin/sh`。已有的环境在下一次开机时自动补上。
  - macOS 上产品自己的客体调用全部改成直连 ssh，和 Linux 后端一致，不再经过 `limactl shell`。
  - 工作台起客体命令时，去掉 sshd 留下的两个环境变量，并用不读 rc 的 bash。
  - `creance up` 的防线探针里，TCP 测试用的 `bash -c` 改成 `--norc`，并清掉 `BASH_ENV`。
    **这一处是实机对照才抓到的**：通道修干净之后，种着的 `~/.bashrc` 仍然接管了探针脚本
    自己起的那个 bash，替它答「直连可达」，`up` 按失败关闭把环境停了。反过来的伪造——直连
    其实通、答成「已拦住」——同样做得到，而这一行在探针里没有第二份证据兜底。
  - **实机对照**（隔离 profile，macOS，同一个客体；新旧两个二进制先后跑。每一轮记下是
    哪一个的 gate 守护进程在干活——`gate-open` 会复用还活着的旧守护进程，不先关闸的话，
    后一轮量到的是前一轮的）：

    | 钩子种着 | 第一版（`fd37b6f`） | 第二版（`084e1ca`、`03c4490`） |
    |---|---|---|
    | `creance up` | 返回 1，**环境被停掉**；探针的原始输出只有替身那一行 | 返回 0，输出与没种钩子时一字不差 |
    | 带着钩子停机再开机 | — | `up` 返回 0 |
    | 工作台检测 Agent | 如实 | 如实 |
    | 开闸之后对 wire 的判定 | **`gate-open` 返回 0，报「就绪 — 客体已确认请求经托管核心出网」，判定计数里是 `wire_probe_route`。是假的：这个客体里没有出口核心** | 返回 1，报「退化」，与没种钩子时一致 |
    | Lima 自己的通道（`limactl shell`） | 被接管 | 仍被接管（见残留） |

  - 残留：Lima 自己的那条通道照样读会话用户的启动文件。受影响的是两处。一是 `creance shell`、
    `creance claude` 这两个交互式入口：那是用户自己和 agent 的会话，agent 本来就能替换自己
    目录下的命令，不算新的边界。二是 Lima 的开机自检：实测带着钩子照常开机，但让它失败是做
    得到的——自毁，不是伪造。客体给的回答按设计只用于显示、不参与授权；`up` 的防线探针是
    唯一决定「盖不盖章」的，所以它里面不能再有读会话用户文件的子进程（有用真的 `sh` 执行
    的测试守着）。
- **每一次客体调用都有时限，时限覆盖全程（F-146 余下的九处；F-152）**：原先没有时限的九处
  调用——`creance up` 里同步闸门材料的调用 5 秒，逃生测试 120 秒，工具链审计 20 秒，桌面
  通道开和关、OAuth 通道开和关、开闸时送隧道材料这六处共用 30 秒。取 ssh 端口要跑的
  `limactl list --json` 原先也是无限期等，现在最多 10 秒，并且算在调用方的预算里。
- **脚本的退出码随输出一起回来（F-150）**：传输层原先只交出输出，一个失败了但什么都没打印
  的脚本和一个成功的脚本分不出来。现在退出码跟着输出走；必须成功的调用（往客体里送地址和
  口令）只认零退出。送材料的脚本也改了：写进去、读回来一致，才触发客体里的转发器重启；
  转发器那一步不再决定脚本的退出码。「已同步」的标记只在这样的推送之后才写。测试用真的
  `sh` 执行推送脚本，包括「写进去但没留下」（文件是指向 `/dev/null` 的软链）。
  - 实机（隔离 profile；同一个客体，新旧两个二进制各用自己的 gate 守护进程）：让客体里的
    材料文件变成指向 `/dev/null` 的软链——写得进去、留不下。**第一版照样写了「已同步」的
    标记**，客体里什么都没有；标记在，之后也不再重推。第二版不写标记；把文件恢复成能装
    东西之后，下一个节流窗口（7 秒内）材料落盘，标记才写，端口和客体里的文件对得上。
- **工作台等到点放弃时报错，而不是把半截输出当成结果（F-155）**：读等待结果的那一步只有
  一个函数，超时在那里变成「客体在 N 秒内没有答复」。这一步原先没有自己的测试——第 6 轮
  的变异显示，把它改回「超时当成功」测试照样全绿。
- **从 Agent 面板安装时，每次下载用自己的一次性文件（F-154）**：工作台对一次安装最多等
  15 分钟，客体里的安装会继续跑。原来重试会把上一次的下载文件拿走，上一次的安装就从别人的
  文件里接着执行。
- **一处守护测试的漏洞，和一处空的测试**：`vm.rs` 里读源码的守护测试把「第一个测试模块
  之前的文本」当成全部生产代码，而那个文件的测试模块在中间，后半段从没被检查过；现在读
  的是去掉测试模块之后的全文。`up` 探针那个「种着启动文件跑一遍」的测试，第一版在这台
  Mac 上是空的——macOS 没有 `/bin/true`，探针那一行在走到 bash 子进程之前就答了「未知」；
  现在它拒绝「未知」这个答案。

## 2026-12-13（夜审第 5 轮之后的修复：看门狗不被客体拖住、探测不读会话用户的东西）

- **gate 的看门狗不再被客体里的进程冻住（F-146）**：守护进程里有一个线程每半秒检查一次
  租期、30 分钟上限和熔断，到期就收闸。它在三种情形下要往客体里送一份材料（控制口和
  wire 的地址与口令），以前是就地送、等客体里的命令返回，没有时限。客体里一个被挂起的
  `sh` 就能让它一直等下去——等着的时候租期到期不收闸、上限到了不关、熔断不触发，关闸
  之后该切掉的隧道也切不掉。
  - 材料推送挪到各自的线程里，带 20 秒预算；同一种材料同时只送一份；送到了、并且
    守护进程还是当代的那一个，才写「已同步」的标记文件。
  - 实机（隔离 profile）：让客体里的 `sh` 挂起，逼出一次推送。修复前，之后的 40 秒里
    看门狗一直没动（关闸后本该切掉的隧道替身一直活着）；修复后 2 秒内切掉，客体恢复
    后 1 秒内补送成功。
  - **没有在实机上验到的**：租期到期、硬上限、熔断这三条在推送被拖住时的路径，只有
    单测（其中一条用真实进程把推送挂住）。
  - 残留：每次到点放弃的推送，会在客体里留下一个被挂起的 `sh`（会话用户名下的进程）。
- **工作台等客体回答有了时限（F-146 的另一处）**：`serve` 调客体里的命令原来无限期等。
  启动桌面和检测 Agent 是 30 秒，安装 Agent 是 15 分钟；到点结束传输进程并返回
  「客体在 N 秒内没有答复」。客体命令输出得再多，也只留开头 64 KiB；有进程托着输出
  管道不放，调用方照样按时返回。实机上只验了正常路径（检测 1 秒内返回；一次必然失败
  的安装 20 秒内带着原因返回）；**到点放弃那一条只有单测**。
- **首启日志不再把失败写成成功（F-148）**：首启安装工具链的日志里，「node install rc=0」
  这类行取到的是后面清理动作的返回值，所以永远是 0——实机日志里有过「mihomo install
  rc=0」而二进制并不在。现在 node、mihomo、Chrome、apt 刷新、node 兜底这五条各自写
  ok / failed / skipped。只影响日志。
- **gate 到客体里的探测不再读会话用户可写的东西（F-149）**：判断「wire 通没通」的探测
  脚本，原来用通道带来的 PATH、把地址口令文件当脚本执行（文件里每一行都会跑）、curl
  读 `~/.curlrc` 和环境里的代理设置。客体里与会话用户同一身份的进程能借此让 gate 相信
  「通路已就绪」，或者报一个假的「没通」去消耗自愈的次数。`creance up` 的工具链审计
  同样在通道给的 PATH 上找命令。
  - 探测和修复脚本把 PATH 固定为系统目录；地址口令文件只读 `PORT=`、`AUTH=` 两个字段
    并校验字符；curl 不读配置文件、不用环境里的代理。
  - 实机（隔离 profile，把新旧两个脚本按产品的方式送进客体）：往口令文件里多写一行
    `say route`，旧脚本答 route，新脚本答 coredown；在 PATH 前面放假的 `ip` 和 `curl`，
    同样是旧脚本被骗、新脚本不受影响。**通道自带的 PATH 实测不含任何会话用户可写的
    目录**，所以「PATH 里的假 curl」这条在真实通道上并不成立（要有人先把用户目录加到
    PATH 上）；「口令文件里多写一行」那条在旧脚本上是成立的。
  - 残留：与会话用户同一身份、并且能控制脚本运行环境（`LD_PRELOAD`、换掉登录 shell）
    的进程仍然可以代答，真实通道上够不到。**（后半句是错的，见 2026-12-14 一节的更正。）**授权本身不受这些影响——被伪造的是「通没通」
    的汇报。
- **更正上一节的表述**（F-135）：请求里重复出现 Host 时一律拒绝；重复出现 Origin 时
  是「非回环的那个说了算」——两个都是回环名字的会放行，其中有一个不是回环的才拒绝。
  原文「多出一个就拒绝」说得过宽。

## 2026-12-13（首启如实上报、浏览器沙箱、令牌门）

- **工具链没装完时，环境不再报成完整的（走查 S1）**：首次开机安装工具链的那一段有
  300 秒的硬预算，为的是后面的锁定一定执行得到。以前被预算截断也照样盖「已完成」章；
  跑完了但某项下载失败，同样盖「已完成」。结果是半成品客体（没有桌面、浏览器缺运行库、
  甚至没有客体侧的出口核心）被当成就绪的环境，而锁定之后客体里已经没有管理员权限，
  什么都补不了。
  - **按磁盘上的实况盖章**：不论这一段是被截断还是跑到了结尾，都用同一份检查看缺什么。
    什么都不缺才是「已完成」；否则盖「未完成」章，并列出缺的部分。这份检查只有一份，
    供给脚本和宿主共用。
  - **`creance up` 到客体里实测并如实告知**：启动完成后，以客体会话用户的身份再问一遍
    缺什么。缺的是产品自己的部件时打出警告「环境已启动，但工具链不完整」并说明只能
    重建环境；缺的只是 Agent 命令行时提示可以到工作台的 Agent 面板联网安装。答案留在
    宿主侧（`state/toolchain-missing`），供就绪判定使用；从工作台装完 Agent 会重新问一遍；
    重建环境会清掉旧答案；问不出答案时不沿用上一次的。
  - **Claude 的安装脚本先下载、验明确实是脚本再执行**（走查里这个地址返回的是网页，
    却被原样喂给了 bash），并且挪到最后：被截断时先舍掉的它，而不是桌面。
  - **几个让慢网络少浪费时间的变化**：每个下载都带连接超时；只读的 `apt-get update`
    有 90 秒上限（实测里解析不应答时它占满了整段预算，后面的步骤一步都没轮到）。
    `apt-get install` 不设同样的上限——把 dpkg 从安装中间截断会留下配了一半的包。
  - **首启那次的日志在以后开机时保留**（以前每次开机都先清空再写一行「已跳过」，
    重启一次就丢了对半成品客体的诊断）。
  - **预算仍是 300 秒。** 试过改成 600 秒：`limactl start` 只等十分钟，慢网络下它在客体
    还在安装的时候就判了失败，`creance up` 返回 1，而客体继续装——比原来更糟。这个
    余量现在有测试钉着。
  - **工作台里四个「下载后执行」的 Agent 安装命令**（Claude Code、opencode、goose、Kiro）
    改成先下载、首行必须是 `#!` 才交给 bash；下载失败不留下上一次的文件。
  - 实机（晚高峰的慢网络）：`creance up` 返回 0 并说明缺少出口核心、浏览器、Xvnc、
    openbox，宿主侧记录与客体里的章一致，重启一次后仍然如实。
- **客体里的浏览器有了沙箱配置（走查 S3）**：Ubuntu 24.04 用 AppArmor 限制非特权用户
  命名空间，只靠 setuid 助手时 Chrome for Testing 起不来（`No usable sandbox!`）。供给
  脚本现在写一条只对这个可执行文件放行用户命名空间的配置，每次开机重放，已有磁盘下次
  开机生效。实机上内核日志里有这条配置的加载记录；**Chrome 带着沙箱启动这一项还没有在
  实机上验证**——验证那晚客体里没能下载到浏览器。
- **工作台的令牌门（夜审 F-135、F-136）**：
  - 令牌比较改为常量时间（复用 gate 里已有的比较），并且只在这一处比较。
  - 终端和桌面两条 WebSocket 通道原来各有一份门的副本、都没有测试；现在共用一个函数，
    无令牌、错令牌、非回环 Host、非回环 Origin 各有测试。
  - **变更请求先鉴权再读请求体**：以前没有令牌的连接可以先占着一个槽位和 1 MiB 内存，
    一直等到读超时，64 个这样的连接就把工作台占满。
  - 探测时发现：请求里重复出现 Host 时取第一个、重复出现 Origin 时取最后一个，回环名字
    排在前面就能替别的名字作保。现在重复的 Host 一律拒绝；重复的 Origin 以非回环的
    那个为准，两个都是回环名字的才放行。
  - 令牌文件的 0600 权限原来只写在注释里；工作台测试现在读磁盘上的权限位。
  - 未处理（F-135 的另一半）：同一个令牌在 serve 的整个生命期内同时用于变更请求、终端
    和桌面，不轮换。
  - 实机：在工作台上用原始请求逐项探测，合法页面得到 `101`，错令牌、无令牌、外来
    Host、外来 Origin、多出一个 Host 或 Origin 都被拒绝；无令牌的「声称 1 MiB」请求
    当即得到 403。

## 2026-12-13（开机可靠性）

- **`creance up` 不再因为客体代理被挤掉而失败（F-145）**：`creance-sshwire.service`
  （QEMU 无网卡形态用的 ssh 转发器）监听客体的 vsock 2222 端口，和 Lima 自己的客体代理
  是同一个端口；它原先只以 `/dev/vsock` 存在为条件，而 Lima/vz 也有这个设备。谁先启动
  谁占住端口：转发器先起来时，客体代理 `bind: address already in use`、五次后被 systemd
  放弃，`limactl start` 等满 60 秒判降级，`creance up` 返回 1（虚拟机其实在运行，界面
  显示启动失败）；客体代理先起来时，转发器每 3 秒重启一次。
  - 单元多一条条件：Lima 客体里（存在客体代理的二进制）不启动。
  - 开机重放里对已有磁盘做迁移：只在 Lima 客体里停掉并禁用转发器，把端口还给客体
    代理并把它拉起来。已有环境下一次开机即生效。
- **没有存活的 gate 守护进程时，第一次 `gate-open` 不再读空**：`gate-open` 自己拉起
  守护进程之后，原来紧接着就去读它还没写出的记录文件，报一句没有上下文的
  `No such file or directory (os error 2)`。`up` 成功时会在收尾阶段先把守护进程拉好，
  所以平时见不到；`up` 失败、或 `gate-close` 让守护进程退役之后的第一步就会撞上。现在
  等记录文件可读（最多 5 秒）再继续，等不到时报「闸门守护进程没有及时就绪」。
- **环境已经停机时，`creance stop` 照样成功并停掉代理核心**：`limactl stop` 拒绝去停
  一个本来就停着的虚拟机，而 `creance stop` 原先照搬它的退出码——启动失败之后用户点
  「停止」，得到的是一句 limactl 的内部报错和退出码 1，而且排在后面的「停掉代理核心」
  根本执行不到，核心就一直留在后台。现在停机之前先问 Lima 一句：只有它明确回答
  「已停止」才算停机成功；回答不了、状态是运行中或损坏，都照旧去执行停机。Linux 那条
  路径本来就是幂等的，没有改。实机：环境已停机时 `stop` 不到 1 秒返回 0、核心进程消失；
  连停两次都成功；正常的「启动 → 停止」不变。

## 2026-12-13（F-144 修复）

- **wire 的「就绪」改由客体自己确认；环境重启后「出口检查」不再假成功
  （F-144）**：环境重启后，宿主的三件事实（通路材料已同步、反向隧道在、核心在
  监听）可以全部为真，而客体里的出口路由已经不在——开机重放的供给脚本重启
  networkd，清掉了已经起身的 TUN 核心建好的规则，之后无人再建。此前「出口检查」
  照样报成功、状态卡显示「通道就绪」，客体却完全不通，用户拿不到任何可行动的信号。
  - **如实报告**：闸开着时，gate 守护进程每 15 秒在客体里实测一次——先看默认路由
    是否走 TUN，再发一个不带任何代理设置的请求。只有客体确认请求经托管核心出网，
    wire 才报 `ready`。宿主事实齐了但客体还没确认是 `syncing`；客体报告「出口路由
    缺失」或「经反向隧道连不到托管核心」是 `degraded`，并写明断在哪一层；客体不
    回应是 `unknown`。确认超过 45 秒未更新，也不再算就绪。
  - **自动修复**：客体报告路由缺失时，由客体会话用户结束自己名下的出口核心进程，
    systemd 按既有的 `Restart=always` 重起它并重建规则。不使用也不需要客体里的特权
    （客体用户的 sudo 在供给时已收回）。每次授权最多修 3 次、间隔至少 20 秒；修不好
    就如实显示「自动修复未能恢复」。**已有环境同样生效。**
  - **新建的环境开机即正常**：供给重放的末尾重起一次出口核心（`try-restart`，首次
    启动时是空操作），规则建在重放之后。已有磁盘里的重放脚本不会更新，靠上面的
    自动修复。
  - **三条对外路径不再假成功**：`creance gate-open` 多打一行 `wire: …`，客体没确认
    时退出码为 1；工作台的「出口检查」多一个阶段「客体已确认」，没确认时检查报失败
    （闸保持开着，状态卡如实显示通路）；向导的联网验证在环境已运行时同样要求客体
    确认。
  - 结论按授权代际记录：上一次授权的确认和迟到的探测都不算数（沿用 F-142 的做法）。
    wire 仍然只用于呈现和自愈，不参与授权——通路退化时闸门照常开着，租期照常计算。
- **客体内执行脚本新增带超时的版本**：`guest_script_within`。探测和修复都走它，一个
  不再应答的客体拖不死守护进程。原有不带超时的 `guest_script` 行为不变。

## 2026-12-13（F-142 修复）

- **gate 出口证据按授权代际归属（F-142）**：修复「关闸再开后，上一次授权遗留的
  出口采样被当成本次授权证据」。两处成因：关闸路径把证据槽的代际重新盖成新代际，
  一个关闸前发起、关闸后才落地的采样因此冒充新授权的采样；消费端只比对槽上的
  共享代际，不比对采样发起时的授权。后果是旧采样可以通过一次就给新授权续租
  （绕开「连续两次通过」），也可以用一次漂移误判关掉新开的闸门。
  - 采样结果带着发起时的授权代际落地；闸门每关一次代际加一，旧授权的采样和
    连续计数自然失效，关闸路径不再清证据槽。
  - 代际不符的采样只计入 `exit_sample_stale`：不续租、不判关、不动连续计数。
  - 上一代遗留的在途采样不阻塞新授权发起采样，也不能顶掉新一代已落地的结果。
  - 行为不变、只补了测试的两处：没有出口国家基线时不发起采样；30 分钟授权
    硬上限与续租次数无关（硬上限的时长改为闸门内持有，测试才能缩短它）。
- **第 4 轮夜审 F-143 的变异缺口**：上述行为各有一条行为测试；源码钉改为钉
  关键行本身。十个变异体（续租、判关、基线、硬上限、六种代际比对被删）全部
  转红，未变异的基线保持绿。

## 2026-12-13（接手基线）

- **视觉方向稿皮肤**：设计稿与组件总览支持 `?skin=mac|soft`（不带即现状）。两套
  方向（「原生 Mac」「现代圆润」）只覆盖 `tokens.css` 的 `data-skin` 作用域和
  `components/skins.css` 里的少量结构差异，不改生产界面；对比度测试对每套皮肤的
  深浅两主题各跑一遍。`scripts/screenshot-wkwebview.sh` 新增 `SKINS=1`，只截方向稿
  对比集，不进回归基线。
- **第 4 轮夜审任务书**：`docs/NIGHT-AUDIT-BRIEF-2026-12-13.md`，钉在 `7cd94f5`，
  发现从 142 号起记。
- **真实首启走查**：`docs/WALKTHROUGH-2026-12-13.md`。真实订阅的正路走通；同时记录
  五条 S 级卡点（供给超时仍报就绪、环境重启后「出口检查」假成功、客体 Chrome
  沙箱起不来、桌面页没有布局样式、F-142），走查当时均未修；修复逐条记在上面的
  小节里。

## 2026-12-07（首次联网可用性修复）

- **sshwire 防止被 needrestart 意外重启**：新 provision 写入 `/etc/needrestart/conf.d/creance-sshwire.conf`，延迟自动升级后的 libc 服务重启到下一次计划内 guest reboot；避免 unattended-upgrade/needrestart 杀死 socat cgroup 并中断 ssh-over-vsock 控制/wire。该判因与 Canonical Noble `sshd-vsock` 公开案例一致；新 QEMU 磁盘标记为 provisioning generation 3，`creance doctor` 会在 sealed/vsock 相关路径上对 generation 2 老磁盘前置重建建议。
- **no-NIC wire 两小时证据**：sealed QEMU 环境完成 2 小时 reauth-aware soak，118/118 次分钟级 HTTPS 探测成功，4 次授权续期全部成功，三轮 4 路并发 ×10MiB sustained/backpressure 全部成功；期间 sshwire 曾重启一次但 wire 在一个探针周期内自愈，证据按“服务级稳定+自愈”而非“单连接永不掉线”记录。
- **runtime-mode 前置老磁盘迁移警告**：查询或设置 sealed no-NIC 时，若现有已 provisioned 磁盘缺少 generation>=2/cid 条件，会在下一次启动失败前明确提示备份并重建；未 provisioned 的新磁盘不误报。
- **工作台显示 gate 单次授权倒计时**：状态卡在租约之外同时显示 30 分钟授权硬上限的剩余时间；长时运行接近重新检查授权点时，不再只能事后从关闸原因反推。
- **代理端口冲突自动改派**：固定回环端口被未知进程占用时，启动托管核心不再
  停在“请更换端口”的死路；store/config 在同一 store 锁内一起改派到空闲回环端口；跨文件写入若中途失败
  则保持 revision/endpoint 不一致并让闸门关闭，而不是混合路由。仍绝不 attach、inspect 或 kill 未知监听；若端口在启动瞬间
  又被抢占，错误提示明确要求重试/重新应用节点。
- **CLI 首次订阅导入解鸡生蛋**：`proxy-import --url` 新增 `--host-download`，
  与 UI 的主机网络下载语义对齐；首次导入不再需要已存在的托管出口。CLI 下载
  完成日志不再回显可能携带 token 的订阅 URL。
- **gate daemon 跟随端点改派重建**：`cage-gate.json` 记录托管代理端口；
  `spawn_daemon` 发现存活 daemon 仍绑定旧端口时关闭并替换它，legacy 记录按
  固定端口时代解释。关闭/清理路径同时按记录端口与当前端口回收 ssh -R 孤儿，
  避免端口自动改派后 wire 永远指向旧 endpoint。
- **VmRuntime 网络能力词汇扩展**：`NetworkOwnership` 增加 `no-runtime-network`，
  正式记录 R4 复审后的目标形态——runtime 正常运行态无上游 NIC，应用出口经
  guest TUN + host-controlled wire；当前后端行为不变。
- **QEMU no-NIC runtime 实验路径**：`CREANCE_QEMU_RUNTIME_NETWORK=none` 可在
  已完成首次 provisioning 的实例上显式启动无上游 NIC 的 runtime；该模式强制要求
  `CREANCE_CONTROL_TRANSPORT=vsock`，默认 NAT/hostfwd 不变。实现显式传 `-nic none`，
  避免 QEMU 在完全缺省网络参数时自动补一张默认 user-mode NIC；`creance-sshwire`
  改为开机即起、以 guest 非 root 用户运行的 system unit，避免 no-NIC 后 user manager
  永远等不到第一次 IP ssh 登录；provision 同时写入全局 systemd-resolved 路由域，
  无 networkd link 的 runtime boot 仍能经 TUN fake-ip 完成 DNS 自举。云端 scratch
  已完成 provision NAT → runtime no-NIC → 托管核心正路径 → fail-closed → 恢复 NAT
  全生命周期验证。
- **provision seal/reboot 编排（Linux QEMU 实验路径）**：请求
  `CREANCE_QEMU_RUNTIME_NETWORK=none` 时，首次 boot 明确使用临时 NAT+IP 完成 provisioning；
  egress 行为证据与 marker 落地后自动停止该临时 boot，再以无运行时网卡 + ssh-over-vsock 形态重启，
  并在最终拓扑上重新跑行为防线验证。gate daemon、wire tunnel 与 readiness marker 只在最终 boot
  上建立，不把 provisioning 窗口误报为可交付状态。若上次在 marker 后、reboot 前中断，或 sealed env 在
  已运行的临时 NAT boot 上再次执行 `up`，也会按 live boot contract 恢复并完成 seal。默认 NAT 路径不变。
- **ssh 控制面抗 provisioning 网络重启黑洞**：所有 cage ssh 消费端统一带
  `ServerAliveInterval=5` / `ServerAliveCountMax=3`。cloud-init 末尾重启 systemd-networkd 时，
  正在执行的控制连接不再静默挂住数分钟；失败会快速返回并让 cloud-init 轮询重试。
- **QEMU 同进程 stop 使用 zombie 感知存活判定**：seal/reboot 首次让启动 qemu 的同一进程负责停止它；
  qemu 退出但未 wait 时，`kill(pid,0)` 仍会成功。现在 stop 通过会回收 zombie 的 `entry_alive`
  判定，避免 powerdown 等待空耗。
- **运行中二进制被替换不再永久破坏 helper re-exec**：Linux 下 cargo/包管理器替换当前二进制后，
  `current_exe` 会带 ` (deleted)` 后缀；control-stdio、gate daemon 与 proxy helper 的 re-exec 路径统一
  归一化到 canonical path，避免升级/重建窗口后 vsock 控制面永久卡在不存在路径。
- **seal/reboot 判定收回 VmRuntime 边界**：命令编排层不再直接读取 QEMU 实验环境变量
  或解释临时 NAT boot contract；`creance-vm` 统一提供 provision-seal 判定。gate daemon 中
  已休眠的 vsock 数据面也不再无谓读取 QEMU 硬件记录，backend 耦合面继续收窄，行为不变。
- **serve token 不再误触逃逸探针**：精确、私有、单 token 的 `serve-token-<port>`
  工件被视为产品已发行状态；staleness 只是清理问题，不是 containment escape。形似文件若夹带额外
  48-hex 材料仍 fail-closed，权限错误也不会进入白名单。
- **runtime mode 成为持久配置而非隐藏 env**：profile config 新增
  `runtime_network`/`control_transport`（默认 `nat/ip`，默认值不写入 canonical config）；
  `creance runtime-mode` 可查看持久值、effective next boot、env override 与 live boot contract，
  `creance runtime-mode none` 原子选择 sealed no-NIC+vsock，`nat` 明确恢复兼容形态。env 仍可作为
  显式 debug override，但 QEMU spawn 不再自行重读进程环境；命令层解析一次 intent 后传入后端，
  保证 argv 与 boot contract 同源。macOS/Lima 对不支持的 none/vsock 请求 fail-fast，不静默降级。
  同一 provisioned QEMU 磁盘实测：无 env 的持久 `none+vsock` boot 22 秒成功。
  Tauri `creance_up` 也改为复用完整 CLI 编排路径，避免桌面壳绕过 seal/reboot、egress 验证或 gate 启动。
- **runtime 恢复/迁移进入真实 doctor 输出**：`creance doctor` 现在显示下一次 boot 的
  network/control request、当前实例 provision generation/vsock CID/live boot contract；
  只有 sealed/no-NIC 相关时才追加显式诊断回退命令，并明确产品不会静默自动回退。顺带移除
  从未被 CLI 调用的 backend `doctor` 死路径，诊断继续统一走结构化 `diagnose`。
- **VM boot contract 进入运行时状态与 ssh 控制面**：QEMU spawn 现在把
  backend/network/control/pid/start-token 原子记录为 `boot-contract.json`；`/api/status.runtime`
  增加 `boot_network_mode`、`boot_control_transport`、`boot_network_ownership`，legacy 工作台
  显示当前/默认运行时形态。无 NIC 实验启动后，后续 CLI/serve 不再要求每个进程重复设置
  `CREANCE_CONTROL_TRANSPORT=vsock`：ssh 目标会从 live boot contract 继承控制传输。环境变量只选择
  “新 boot”的形态；一旦 VM 已运行，live contract 是权威事实。contract 只在 pid/start-token 匹配且 qemu 存活时可信。
- **gate/wire 首次材料同步去 10 秒延迟**：daemon 的 control/wire 材料推送计数器
  现在从“下一个 tick 到期”启动；首次 `check/grant` 后约 1 tick 即尝试推送，失败仍保持
  20 tick（约 10 秒）重试节流。真实 QEMU scratch 实测 open→ready 从约 10 秒降为约 1.3 秒；
  授权、熔断与重试纪律不变。
- **wire-ready 健康证据进入状态面**：gate daemon 现在同步计算并暴露
  `wire: off/syncing/ready/degraded/unknown`；ready 必须同时满足 guest wire 材料匹配当前
  endpoint 与 transport ownership 存活证据（当前 ssh -R 校验 owned pid/start-token），
  不再把 `.wire-synced` marker 单独误当可用。`/api/status.gate.wire` 经生成类型暴露，
  legacy 工作台闸门状态会显示通道同步/就绪/退化；该状态只用于健康展示，不参与授权放宽。
- **release workflow 静态收紧**：`scripts/check-release-version.sh` 现在拒绝与
  workspace/app Cargo 版本不一致或形状非法的 tag；macOS/Linux release job 在构建前重新
  验证 committed UI artifacts 新鲜度，draft-release 创建前再次校验版本。`actionlint`
  对 release/ci workflow 校验通过；尚未真实 tag 发版。
- **Linux 托管 CI 补 Tauri 系统依赖**：app lockfile 检查进入 `scripts/ci.sh` 后，
  干净的 ubuntu-24.04 runner 还必须显式安装 WebKitGTK/GTK 开发头文件；否则 `cargo check`
  会在 glib/gio/gdk pkg-config 探测处失败。依赖清单按 Tauri v2 官方 Ubuntu 前置项固定。
- **桌面壳锁定构建纳入 CI**：刷新 `app/Cargo.lock` 以补上 workspace crate 新增的
  `fs4`/`ts-rs` 依赖，并让 `scripts/ci.sh` 显式执行 `(cd app && cargo check --locked)`；
  否则 app 锁文件失配只会在开发者本机构建桌面壳时暴露。
- **vz-native supervisor 生产化任务书**：新增
  `docs/BRIEF-2026-12-07-vznative-supervisor.md`，明确 per-environment supervisor
  持有 VZ VM/vsock/serial/network attachment，macOS 生产网络沿用 provision NAT +
  runtime no-NIC；透明 netstack 不再是第一主线。`RuntimeNetworkMode` 固化为共享
  boot-time contract（nat/none），供当前 QEMU 实验和未来 vz-native runtime 使用；
  不改变默认 backend 或现有启动行为。
- **ssh-over-vsock 控制面实验路径**：Linux QEMU 实例的 `SshTarget` 现在携带
  vsock CID 与 provisioning generation；provision generation 2 安装 guest
  `creance-sshwire.service`，host 可用显式 `CREANCE_CONTROL_TRANSPORT=vsock`
  让既有 ssh/exec/desktop/wire 推送路径经 `ProxyCommand` 走 AF_VSOCK。默认仍是
  IP hostfwd/ssh -R；老 generation 环境会明确要求重建而不是静默失败。`control-stdio`
  使用非阻塞 connect/poll 避免 ProxyCommand 脱离 ssh `ConnectTimeout` 后永久卡住，
  并按帧 flush stdout，保证 OpenSSH 二进制协议不被管道缓冲隐藏。

## 2026-12-06（架构与终端性能）

- **生命周期跨进程互斥**：`setup`/`up`/`stop` 在命令层持有 profile 的
  `state/lifecycle.lock` OS 文件锁（fs4/rustix `flock`）。CLI、多个 serve
  进程与 serve 后台线程面对的是同一边界；锁覆盖整个命令生命周期，进程死亡
  自动释放，不靠 stale pid 猜测。
- **终端 WebGL 渲染**：xterm 首次打开时懒加载 `@xterm/addon-webgl` 0.18；
  flood/TUI 输出不再走默认渲染路径；加载失败或 WebGL 不可用时如实提示并
  回退到 xterm 原渲染器。按需分包，不让未打开终端的 workbench 首屏承担解析成本。
- **安全检查结果持久化**：`escape-test` 每次完成都原子写入私有
  `state/security-check.json`（0600），`/api/status.security` 暴露
  passed/counts/ran_at/items；从未运行过时字段省略而不是谎称干净。setup
  重建环境时同步作废旧报告，避免新磁盘沿用上一次逃逸检查结论；实例已创建
  但停止时 escape-test 拒绝重写报告，避免 host-only 部分运行洗白上一次全量结论。
  guest 探针输出仍按 telemetry 处理：未知探针、畸形行、同一探针矛盾重复
  回答都归为 transport escape，不能让 guest 任意编造持久化证据。

## [0.10.0-stage0] - 2026-11-29（未发布，阶段 0 工作批）

### 2026-12-06 指纹与浏览器沙箱纠偏

- **前端 API 客户端统一**：`ui/src/api/client.ts` 集中 GET/POST、JSON 错误
  展开与 mutation token；首启、boot 与状态轮询不再各自拼 fetch。
- **浏览器指纹注入整体移除**：评审结论落地——JS 层伪造 GPU/hardware/screen
  的 Worker、iframe、`toString` 与能力矩阵旁路太多，矛盾比伪装更容易被
  检测。现在只保留 provision 能变成事实的稳定屏幕尺寸；GPU 与硬件回答
  交由真实 Linux 环境，后续若要加强只允许评估补丁级方案。
- **setup 异步化与状态机补齐**：`/api/setup` 不再把浏览器挂在分钟级请求上，
  与 `/api/up` 一样返回 `run_id` 并可跨重载恢复等待；setup/up 在同一 serve
  进程内原子互斥，stop 会拒绝已知进行中的创建/启动；跨进程互斥仍待做。`/api/status` 增加 `setup_in_flight`、`vm_state`
  （missing/stopped/running）与 `config_drift`（未知时省略，绝不谎称干净）。


- **Xvnc 几何跟随设备画像**：OAuth/桌面通道不再固定 1280x800，注入的
  screen/avail 值去掉 Windows 任务栏式 `-40` 假设，Xvnc、screen 与浏览器
  窗口口径保持一致。
- **浏览器沙箱恢复启用**：Chrome for Testing 的 `chrome_sandbox` 在
  provision 时设为 root-setuid，启动参数去掉 `--no-sandbox`；该 helper 位矫正只在新建/重建环境时执行，旧环境需重建后收敛；保留 Ubuntu
  24.04 AppArmor/userns 限制的真实原因记录，不用“永久无沙箱”当答案。
- **注入测试钉收紧**：manifest 精确钉住 `document_start`、MAIN world、
  `all_frames` 与 `match_origin_as_fallback`；几何/沙箱关键行进入变异
  钉，删掉即红。

### 2026-12-05 首启评审收口与联网验证加固

- **联网验证成为首启事务**：`/api/network-verify` 按「撤回闸门 → 选择节点 →
  同步并启动核心 → 出口观测 → 绑定/校验出口政策 → 若环境已运行则重新开闸」
  执行；任一步失败都返回阶段化错误，不再把「已选择」误写为「已联网」。
  绑定结果必须通过 `exit_policy.evaluate`：大陆出口、缺国家证据或未满足
  既有锚定时不会假成功。
- **出口证据持久化并暴露**：最近成功观测写入私有状态
  `state/exit-evidence.json`，`/api/status` 新增 `exit {ip,country,
  observed_at,corroborated}` 与 `exit_bind {mode,scope,ip,country_code}`；
  legacy 工作台状态卡显示闸门租约、最近出口证据，节点选择改走同一
  network-verify 事务。
- **核心就绪判定回归修复**：遥测 REJECT 规则进入生成配置后，F-046 的
  `honest_routing` 仍只接受单一 MATCH 规则，导致核心永远 readiness
  timeout。现在生成规则与运行中 reconciliation 共用同一 telemetry 常量，
  严格接受且仅接受「两条遥测 REJECT + 最终 MATCH,PROXY」序列；插入、
  重排、翻成 DIRECT、退回旧单 MATCH 形状都判离。
- **坏配置修复屏**：`/api/status` 暴露 `config_error`；首启不再把坏配置
  误当未配置循环跳转，而是进入明确修复屏。`/api/config-reset` 先把损坏
  文件备份为 `config.json.corrupt-*`，再写入默认私有配置，同时清除与该
  配置/代理 revision 绑定的旧出口证据，避免修复后显示 stale 观测；不覆盖
  可读取配置，也不把“不存在”伪装成修复。
- **up run_id 跨重启碰撞修复**：run_id 由进程启动 nonce 高位 + 进程内
  单调 counter 低位组成（仍小于 2^52，JS number 精确表示）；serve 重启后
  不再从 1 复用， stale 页面不会把新一轮启动错配到历史事件。

### 2026-12-02 生产首启现代化与基础加固

- **生产 `FirstRun` 采用现代化设计**：浮起右栏、药丸步骤 + 连线、底部操作条、
  `color-mix`/`@starting-style`/`text-wrap`；`tokens-modern` 并入 `tokens.css`
  成为单一 token 源；设计稿视觉回归 0 像素差异。
- **`/api/status` 暴露 gate 状态**：`gate {state, reason, epoch, opened_at,
  lease_remaining_s, open_for_s, max_open_s, counts}`，解除 stage-1 阻塞项
  （盾牌与安全步骤的数据来源；`opened_at/lease_remaining_s` 在 12-03 评审
  回填后补齐）。
- **CSP 收紧**：`next` 首启与 `desktop` 通道的 serve CSP 去掉
  `script-src 'unsafe-inline'`（Vite 产物无内联脚本）；legacy 工作台仍保留
  显式过渡例外，直到 React 替换完成。Tauri 配置同步收紧。
- **Datadog 遥测拦截落地**：`DOMAIN-KEYWORD,datadoghq|ddog-gov,REJECT`
  在 `MATCH` 之前，任何出口都 fail closed（BAN-DEFENSE 缺口 4）；
  `THREAT-MODEL` 记录「用户群同构」残余风险；12-03 评审确认必须用
  KEYWORD——Browser/RUM intake 形如 `browser-intake-us3-datadoghq.com`，
  不是 `datadoghq.com` 的 DNS 子域，初版 suffix 规则会漏拦。
- **托管 CI**：`.github/workflows/ci.yml` 在 macOS + Linux 上跑 `scripts/ci.sh`，
  「跑过 CI」不再依赖记忆。12-03 评审修正 macOS runner 为 `macos-15`
  （`macos-14` 已于 2026-11-02 退役，首个 macOS job 实际未运行）；Linux job
  去掉与工作区无关的 GTK/WebKit 安装步骤。
- **首启续跑回填与检查闭环**：Linux doctor 四项工具不再共用 `qemu`
  名称（避免 React duplicate key），缺失工具按真实 apt 包名指路；
  任一 fail 项存在时禁入创建步骤；
  serve 侧 `init` 幂等；`/api/up` 运行在途去重；首次启动
  轮询从 4 分钟扩到 20 分钟并给出显式超时；首次完整 `up` 写入
  `environment-ready`，向导在就绪前可重入，不再因 config 已创建而丢回
  legacy 工作台。该标记不使用 `cage-running.json` 兜底：后者在 egress
  证明前写入，可能把后半段失败的历史环境误判为就绪。

### 前端管线落地（ADR-2026-11-29，阶段 0）

- **`ui/` 工程建立**：TypeScript strict + React 18（仅核心两包）+ Vite 5，
  xterm 5.5 经 npm 钉板打包（单轨——`/static/xterm*` vendor 路由与文件删除）。
- **legacy workbench 原样迁移进管线**：`crates/creance/src/workbench.html`
  拆解为 `ui/src/legacy/`（css + app.js），ES module 全局桥接内联 onclick；
  管线实机验证：117 节点渲染、终端 xterm 经 WS 连 guest 成功。
- **编译期内嵌**：`ui/build-assets-rs.mjs` 生成字面量 `include_bytes!` 路径表
  `crates/creance/src/ui_assets.rs`（不用 build.rs/OUT_DIR——`concat!` 与
  `#[path]` 均被标记扫描 pin 禁止）；dist 与表双提交，`cargo build` 零 node 依赖。
- **`/next.html`**：React 验证组件——状态条经 `useSyncExternalStore` 轮询
  `/api/status` 渲染真实后端字段（阶段 1 壳种子）。
- **`scripts/check-ui-dist.sh`**：dist 新鲜度校验（仓库无 CI 配置，先落本地门禁）。

### 修复

- **Linux 兼容性回填（2026-12-02 实机评审）**：`/api/status` 改用
  后端无关的 VM 存活判定（原无条件调用 macOS `limactl`，Linux 直接
  编译失败）；Tauri 壳的 overlay/hidden-title 构建参数按 macOS .cfg
  隔离（Linux WebKitGTK 可编译）；UI token 测试不再被多行注释里的
  命名单词误伤。
- **gate-close → gate-open 死路修复**：close 退役 daemon 后，下一次
  开闸在 VM 仍运行时自动经同一 spawn 路径恢复 daemon；停止的 VM
  得到“请先 up”的人话错误，不再是裸 ENOENT。Linux QEMU 实机验证
  close→open→https 200。
- **0.x semver 门禁对齐**：清单版本进入 0.10.0（stage0 工作批不再
  伪装成 0.9.4）；cargo-semver-checks 因此能把 0.9.4→0.10.0
  正确识别为 0.x 的破坏性 minor 跃迁并恢复通过。
- **clippy 回归（自 e4685c8）**：`request_bounded` 8/7 参数触发
  `too_many_arguments`——`HttpOpts` 参数结构体重构（content_type/body/user_agent
  三合一），全部调用点迁移；ci.sh `-D warnings` 恢复可过。

### 阶段 0 文档

- `docs/UI-AUDIT-2026-11-29.md` + 6+3 张实机截图：阻塞项 1/2/4/5/6 复现判定
  （租期 90s 属实铁证；npm 系 agent 安装根断新发现）。
- `docs/STAGE0-STATE-MACHINE.md`：就绪状态机 + 每指示后端数据来源。
- `docs/ADR-2026-11-29-frontend.md`：技术选型（待业主确认）。

## [Unreleased]

### Fixed
- Gate lease (F-124/125/127): 60s TTL with 15s evidence sampling; renewal
  needs two consecutive samples and re-runs the full exit policy plus the
  four-tuple fingerprint (country-only drift no longer suffices); samples
  are epoch-bound so a pre-close sample cannot renew a new authorization;
  close clears collected/in-flight evidence; one authorization is hard-capped
  at 30 minutes and must re-run the full gate-open flow; the evidence-free
  `renew` control action is removed. Empty persona timezone is treated as
  unknown, not a fingerprint mismatch.

## [0.9.4] - 2026-11-28

### TUN 透明出口——agent 零感知出网（0.8 产品化轮的底层解锁）

- **guest 内 mihomo TUN 核心**（provision 注入，与宿主核心同
  v1.19.34+sha256 钉板纪律）：fake-ip 模式下 DNS 在 guest 从不真实
  解析——锁防火墙的 DNS 丢弃不再是兼容性杀手，反泄漏语义反而更强。
  所有工具（opencode/curl/git/node）无需任何代理配置即正确出网。
- **systemd-resolved 接管**：127.0.0.53 stub 在 loopback，TUN 的
  dns-hijack 捕不到；networkd drop-in 把链路 DNS 固定到 1.1.1.1
  并忽略 DHCP DNS，resolved 的上游查询出 loopback 后被 fake-ip
  捕获。同时显式 `ipv6: false`——creance guest 本就禁用 v6，
  mihomo 默认 v6 配置会以 EPERM 起不来（社区同案）。
- **wire 材料扩展**：daemon 推送的 ~/.creance-wire 现在含 PORT+AUTH；
  出口核心包装器据此渲染运行配置，`.path` unit 监听材料变化自动
  重启。核心以 guest 会话用户运行，只持 CAP_NET_ADMIN——比 root
  方案权能更窄（root 无 DAC_OVERRIDE 反而读不了 0600 材料）。
- **ssh -R 恢复为唯一默认数据面**：vsock 的 bind/listen 成功不等于
  guest→host 传输可用（嵌套虚拟化实测 connection reset），daemon
  无健康证据触发 fallback，wire 会静默坏死。ssh -R 复用已认证、
  跨 QEMU/Lima 一致的通道；vsock 代码休眠，直到有端到端健康探针。
  旧实例的 stale socat forwarder 由迁移推送自动清理。
- **探针语义重定义**（防母鸡级谎言复发）：up-gate 与 escape 的
  TCP/ICMP“直连成功”在 TUN 捕获后不再等于逃逸；net-direct-egress
  改为出口身份对比（三次采样取交集，兼容 direct 节点多 IP 池），
  net-dns-external 看答案落点（198.18/16 fake-ip = PASS），ICMP 在
  TUN 活性时诚实 SKIP（system stack 可本地应答，ping 不可区分）。
- **端到端实证**：fake-ip 解析（example.com→198.18.0.6）、域名
  HTTP 200、出口 IP 正确、opencode 1.19.6 安装成功、escape-test
  全 PASS（ICMP 诚实 SKIP）、gate-close 后 curl 立即 fail-closed。
- 记档边界：UDP 不可过 ssh -R（socks5 udp associate 不可达），QUIC
  类应用 fail-closed；direct 类型节点下 direct-egress 探针证据力弱
  （真实订阅节点才是有效场景）。

## [0.9.3] - 2026-11-27

### 全链贯通 + probe 自废武功修复

- **F-NOPROXY（严重）**：escape 探针的 proxy-path 正控制用
  `--noproxy '*' --socks5-hostname`——现代 curl 语义下 noproxy 连显式
  代理一起禁用，探针直连必然失败，永远假 ESCAPE。这是母鸡级谎言：
  出口实际是通的，探针却报告不通。修复：去掉 noproxy（显式代理
  本来就压过环境变量，noproxy 毫无作用只有害处）。
- **全产品链首次端到端实证**：select→start→exit-bind→check 开闸→
  wire 推送→guest 经托管核心真实出网（ip=140.232.64.3 实测）。
  数据面走的是 ssh -R fallback——vsock 在本 dev 机（嵌套虚拟化）
  内核层全 reset，记档待决。
- **记档下一设计缺口**：guest 防火墙按设计丢弃全部 DNS（防泄漏），
  但 socks5 远端解析只对 proxy-aware 工具有效；真实 agent 工具
  （opencode 安装器等）走系统 DNS 全灭。需要 guest 内 DNS  sanctioned
  路径设计（转发 mihomo DNS 监听 / dnsmasq 摆渡等方案待评）。

## [0.9.2] - 2026-11-27

### 全产品链验证发现的三枚连环修复

- **F-GATEOPEN（严重）**：workbench 的"检查"按钮只做宿主侧浅检——
  gate 的开闸流（证据采样+grant）只有 CLI `gate-open` 走，serve 层
  根本没有开闸入口。workbench 用户核心在跑、线缆永远关着。修复：
  开闸流提取为库函数 `gateopen::gate_open_flow`，CLI 与 serve 共用；
  /api/check 浅检通过后走完整开闸流。
- **F-PROVGEN（中）**：vsock 数据面之前的 provisioning 创建的磁盘
  永远长不出 wire/gatewire 单元——升级用户出口全死且无指引。现在
  provision 完成时落 `provision-gen` 代际戳，`up` 遇到无戳旧环境
  给出重建引导。
- 架构备注：gate 开闸是宿主驱动的证据流（observe→evaluate→grant），
  非 guest 探针驱动；本次验证澄清了此语义。
- **F-BIND（严重）**：动态政策要求的"绑定出口国别"是首开必经动作，
  但 workbench 没有绑定入口——纯 UI 流永远开不了闸。新增
  /api/exit-bind 端点+检查失败时的绑定引导按钮。连带修复：绑定写
  配置会触发运行指纹漂移锁死 guest 操作（死循环）——exit_policy
  与 proxy_revision 纯宿主侧，移出运行指纹（安全性由 daemon
  revision 同步+关闸机制保证，F-036 设计本意）。
- **实机验证进展**：select→start→bind→check 开闸→wire 推送→guest
  forwarder active 全链实证。最后一英里 vsock 传输在本 dev 机
  （嵌套虚拟化云 VM）内核层整体 reset——连宿主 vsock 自环都不通，
  非产品逻辑缺陷。但暴露真问题：VsockBridge bind 成功≠传输可用，
  fallback 不会触发。记档待决：vsock 健康度需要连接级验证或回到
  ssh -R 为主的数据面。

## [0.9.1] - 2026-11-27

### 首次使用死锁修复（严重，全产品链验证发现）

- **F-BOOTSTRAP**：gate 所有变更动作（含 close）先验 applied 节点——
  首次使用还没节点被应用过时，连 close 都 409，serve 的 select 流程
  第一步就死锁：新用户永远选不上第一个节点。修复：close 跳过
  applied 复检（关闸是安全方向幂等动作，永远合法），其余动作维持
  原纪律。实机验证：select→start→check 全链绿。
- 任何老用户未受影响（他们已有 applied 节点）；此 bug 只猎杀首次
  使用者——恰恰是最不能得罪的人。

## [0.9.0] - 2026-11-27

### desktop 通道端到端实证（里程碑）

全新 provision guest 上测试代理验证通过：点「浏览器」→ workbench
内嵌 iframe 真实显示 guest 桌面（Chrome for Testing）→ 键鼠交互
传入 guest → 关闭后 host/guest 双侧零残留。

- provision 修复：creance-oauth/creance-browser 补执行位（chmod
  行遗漏，新 provision 生效）。
- detect 修复：test -f 而非 -x——调用永远经 sh 解释执行不需要
  执行位，旧 provision guest 因此全兼容无需重建。
- 验证纪律说明：底层串流能力（Xvnc/noVNC/键鼠转发）与 UI 主路径
  分开验证，两层均绿。

## [0.8.9] - 2026-11-27

### desktop 通道实测修复（测试代理驱动）

- **open 假成功**（严重）：guest_script 不看远端退出码——老 guest
  无 creance-oauth 时 open 仍返回 ok+端口，给用户坏 iframe。
  修复：start 后 status 必须验证 up，缺资产时杀转发+明确文案
  （指向重建环境）。
- **检测语义错层**：web/desktop 类 detect 改为串流基础设施存在性
  （creance-oauth），不再用应用二进制——缺基础设施的文案从
  「手工安装浏览器」死路改为「老 provision 需重建」可行动引导。

## [0.8.8] - 2026-11-27

### desktop 通道（产品化轮第四期）

- guest 桌面串流泛化：既有 creance-oauth Xvnc/openbox/noVNC 栈
  serve 托管化——/api/desktop/open 起 ssh -L 转发+X 栈（幂等复用），
  close 对称销毁（子进程 kill+wait 收割，无僵尸）。
- 工作台 desktop 面板：noVNC iframe 直接键鼠交互，desktop/web 类
  agent 点击即开桌面；desktop 类随后在 X 会话里 setsid 启动应用。
- 浏览器 agent 特化：creance-oauth 自带浏览器启动，零额外逻辑。
- 基础设施零新增——OAuth 通道资产完整复用，老 guest 无需重装。

## [0.8.7] - 2026-11-27

### 首期向导（产品化轮第三期）

- 首配三屏向导：①导入订阅（主机下载勾选默认开）②选择出口节点
  ③启动核心。每步一屏一动作，进度条随行。
- 无状态驱动：store 无节点且未应用=首配显示；导入完成后永不
  再现（不靠本地标记）；「稍后再说」仅会话内有效——下次打开
  仍未配置则继续引导，不把用户放丢。
- 节点选择在向导内直接点击即应用，全程不出向导闭环。

## [0.8.6] - 2026-11-27

### 终端通道实测修复（v0.8.5 首轮端到端测试）

测试代理在真实 QEMU guest 上端到端验证：终端字节双向流通✅、
ssh 孤儿零残留✅、跨站 WS 拒绝✅。抓到两枚真问题已修：

- **安装假成功**（严重）：`curl|bash` 管道中 curl 失败时 bash 读空
  输入仍返回 0——opencode 实际未安装 UI 却报"安装完成/已装"。
  修复三件套：guest 执行改 bash（pipefail 可用）+ `set -eo pipefail`
  + stderr 不再丢弃（DNS/网络错误全部可见），失败文案带出口连通
  性引导。
- **TUI 开箱失败**：默认 TERM 未传导致 `htop` 报 Error opening
  terminal——现在通道显式 `export TERM=xterm-256color`（与 xterm.js
  匹配）。pty 传输本身实测无碍（手动设 TERM 后 htop 完整渲染）。

## [0.8.5] - 2026-11-27

### 工作台骨架 + agent 注册表 + 终端通道（产品化轮第二期）

- **声明式 agent 注册表**（agents.rs）：cli/desktop/web 三型，
  接入点是数据不是逐 agent 工程。首期内置：claude-code/codex/
  opencode/gemini-cli/aider/goose（开源可自动安装）+ antigravity
  （desktop 首保）+ kiro（核实中）+ 浏览器/终端。懒安装：
  点图标=装（guest 内执行），再点=开。
- **左侧栏工作台 IA**：agents 面板+系统导航，状态徽标
  （安装中/已装），点击行为=检测→安装→启动。
- **终端通道**：浏览器 xterm.js ↔ 手写 RFC6455 WebSocket（std-only
  无依赖，SHA1 内联）↔ ssh -tt ↔ guest shell。设计决议见
  docs/PRODUCT-DEEP-0.8：host 无需 pty，guest 侧 -tt 强制分配；
  xterm.js 5.3 vendor 入仓（serve 禁 CDN）；跨站 WS 的 Origin
  检查（浏览器 WS 不受同源策略限制，必须服务端校验）；WS 断开
  =ssh 子进程必杀不留孤儿。
- guest 执行唯一通道=ssh+apply_ssh_options 全纪律，永不在 host
  执行 agent 命令。

## [0.8.4] - 2026-11-27

### 测试代理实测修复（v0.8.3 首轮 UI 测试）

- **首配死路**：缺省 timezone/locale/browser_language 不再报错——
  空值用语义默认补齐（timezone=auto 跟随出口，本就是设计语义），
  首次配置最小 config 即可用；显式写错仍报错。
- **节点语义修正**：「代理应用」改「出口配置/已选择」——选择节点
  只是写配置，不再暗示已联网；应用后按核心状态给下一步引导
  （"启动核心"或"出口检查"）。
- 操作日志从 opaque hash 改为节点名。

## [0.8.3] - 2026-11-27

### 节点接入重构（产品化轮第一期）

用户痛点驱动：订阅导入几乎不可用——绝大多数订阅返回 base64
分享链接列表，而旧版只认 Clash YAML（错误信息自认"暂不支持"）。

- **分享链接解析**（新增 `sharelink.rs`）：ss/vmess/vless/trojan/
  hysteria2 五协议，SIP002 双形（userinfo 编码/全编码）、vmess
  v2rayN JSON、vless reality 参数族（pbk/sid/flow/fp）、ws 传输
  参数。解析产物转 YAML 值直接喂入既有管线——归一化/校验/代理链
  检查零复制复用。坏行降级 skipped issue（索引即行号），绝不静默。
- **格式自动识别**：base64 整文档 / 明文链接行 / Clash YAML 三形
  自动分流，无需用户选择。
- **主机网络下载**（解鸡生蛋）：首次配置尚无可用代理时，勾选后
  订阅文本直连下载——下载的是配置数据而非环境流量，fail-closed
  不破；SSRF 内网重定向防护与代理路径完全同级。`request_direct`
  入 creance-net，响应纪律（1xx/204/304/上限）与代理路径一致。
- **粘贴/文件导入**：textarea 粘贴或文件选择，客户端读文件内容
  走 import-paste。
- **本机配置迁移**：扫描 Verge/Mihomo/Clash 常见 profiles 目录
  （macOS+Linux 路径，proxies 嗅探），一键迁移；import-local 只
  接受扫描结果内的路径（非通用文件读取器，403 负路径有冒烟）。
- **文案即引导**：导入失败按错误类型给下一步动作（"勾选主机下载
  重试"/"用粘贴导入"），不再一行红字死路。
- e2e 测试：base64 订阅+明文列表走完整 parse_nodes 管线；冒烟
  实测粘贴导入/扫描/迁移/负路径全部通过。

## [0.8.2] - 2026-11-22

### R35 产品层自审（收敛）

- **F-R35-2**：diagnose 原样展示 proxy_url——明文形时 userinfo 密码
  直接上屏幕/日志。已加 userinfo 掩码（keychain 引用形不受影响）。
- 通读无发现面：evidence（F-038 边界诚实声明在案）、escape probes
  （auth=token() hex shell-safe、expected_user 校验字符集）、qemu
  参数构造（args 数组无 shell 串）、hwid 派生（OEM 池/UUIDv4/MAC
  去相关钉在案）、serve.rs（loopback+CSRF origin+strict CL）。
- 记档项：serve.rs Host 头校验（DNS rebinding 对 GET 的低危信息
  泄露面）；type1 version==serial 的指纹一致性微调（边缘）。

R35 结论：0.7.x 新增未审计面已全部通读，R18-R32 外部审计覆盖的
legacy 面不再重复。三轮自审（R33/R34/R35）累计修复 7 枚真 bug，
全部入钉或回归测试。

## [0.8.1] - 2026-11-22

### R34 凭证层自审修复

- **F-R34-4**：bundle 主密码支持 `keychain:` 引用——环境变量值经
  `secret::resolve` 还原。/proc/<pid>/environ 对同 uid 进程可读，
  主密码不再必须明文驻留环境。
- **F-R34-6**：persona 快照目录改 `ensure_private_dir`（0700）——
  快照持有明文身份副本，目录此前继承 umask；对既有目录同样
  纠正（每次 persona-save 重设）。
- **F-R34-3**：persona-use 原子性注释纠偏——多文件写入非事务的
  实话写清（幂等覆盖，重跑收敛）。
- approve 通道通读无发现：chat 过滤+随机 nonce+限时批条+0600
  结构正确；bundle 密码学（argon2id OWASP 下限+XChaCha20-Poly1305）
  参数正确。

### R35 产品层自审（首批）

- **F-R35-1**：apply 覆盖整套身份+config 却不要求批条——与
  identity-reset/persona-use 同级的身份变更，审批纪律不一致。
  已补 require_grant("apply")。

## [0.8.0] - 2026-11-22

### 0.8 冻结版：R33 边界层自审修复 + edition 2024

**R33 自审（通读发现，变异矩阵三轮漏网）**：

- **F-R33-1（严重）**：vsock splice 的 EOF 只跳出 fds 内层循环
  ——EOF fd 永远 poll-ready，每条正常结束的连接留下一个 100% CPU
  自旋线程。修复：dead 旗贯通外层循环；回归测试
  `splice_exits_when_peer_eof`（socketpair 级，3s 窗口）+ 变异验证
  （去外层 break → 测试转红）。
- **F-R33-2（严重）**：accept_loop 退出时关闭 listener，stop()/Drop
  的 shutdown 打在可能被内核复用的 fd 号上——经典 fd-reuse 攻击面。
  修复：close 所有权唯一归 stop()，-1 哨兵守卫，accept_loop 不再
  碰 listener。
- **F-R33-3（中）**：写端死亡后读端继续读-丢循环，静默吞字节。
  修复：写失败同样立 dead 旗。
- 三枚修复全部入钉（dead 旗计数/shape、哨兵 verbatim），
  `splice` 升 pub(crate) 供兄弟测试模块直测。

**edition 2024 迁移**（0.8 规格项，MSRV 1.88 兼容）：

- `cargo fix --edition` + 21 处 collapsible_if 改 let-chains；
- env 突变三处（main 启动期单线程/fetch 测试同值写入/workbench
  测试）加安全性论证注释 + scoped allow；
- getifaddrs 枚举器 unsafe 结构清理（嵌套冗余块消除）。

**验证边界诚实声明**：vsock 修复经 socketpair 级单元测试 + 变异
注入验证；实机端到端 echo 复验需新 provision 实例，建议 Mac 侧
重建时顺带确认。

## [0.7.28] - 2026-11-27

### B 类 L1：浏览器指纹 persona 化（path-c 混合层）

- **`DeviceProfile::derive`**：设备画像（WebGL vendor/renderer、
  hardwareConcurrency、deviceMemory、屏幕）从 username 确定性派生
  ——一个 persona 永远应答同一台可信消费级笔记本；派生池为真实
  ANGLE 设备串（UHD 620/Iris Xe/Radeon/GTX 1650 等），llvmpipe/
  SwiftShader 这类 VM 名片永不出现。
- **指纹注入扩展**（provision 落地 `/usr/local/share/creance-fp`）：
  MV3 MAIN world document_start——isolated world 够不到页面
  navigator，必须 MAIN；覆盖 WebGL 37445/37446 应答、
  hardwareConcurrency/deviceMemory、screen 尺寸；设备 JSON 在
  provision 渲染时注入。OAuth 通道浏览器 `--load-extension` 挂载。
- **字体补齐**：fonts-liberation 随 socat 行进 guest——稀疏字体集
  是 VM 强信号。
- **诚实边界重申**：JS 层钩子覆盖浅中层指纹采集，深度对抗
  （toString 竞速、ordering 探针）不承诺——README 边界声明已述。
- 变异钉全副武装：扩展腿/挂载旗/world=MAIN/run_at/钩子常量/
  替换残留/VM 名片/字体——任一去能即红。

## [0.7.27] - 2026-11-27

### B 类 L3：出口 IP 信誉探针 + 诚实边界

- **`trace::reputation`**：第三证据源（ipapi.is，无 key 可交互量级）
  观测出口 IP 的 datacenter/vpn/proxy/tor 标记——平台风控视角的
  IP 信誉。纯 advisory：取不到证据不阻塞任何东西，标记只对用户
  亮黄牌、不进闸判词。
- **`creance check`** 新增输出：exit IP/国别 + 信誉判词一行
  （"数据中心 IP——平台风控高疑"/"住宅·未标记——低风险"等）。
- **README 诚实边界**：不承诺过最高等级风控——IP 信誉取决于代理
  质量、行为指纹取决于 agent 使用模式，两层任何工具无法代劳。

## [0.7.26] - 2026-11-27

### 配置即数据（评审项③）：声明式重建

- **`Profile::derive(seed)`**：身份种子确定性派生 hostname/username
  （sha256 计数器流，可见字段不可反推种子）；session token 保持随机
  ——它是可吊销实例凭证不是身份，重建就该轮换。
- **`creance apply --file persona.json`**：声明文件（identity_seed +
  config + sources）一键重建到「setup 即可用」——换机/重装从
  "打包带走"变成"声明重建"。seed 允许 keychain 引用（推荐）或明文
  （警告）；弱种子（<16）拒绝；运行中实例拒绝；apply 纯落盘不碰网络。
- **`Store::declare_source`**：订阅登记不抓取——nodes 待 proxy-refresh。
- 实机冒烟：派生身份/确定性/config 落盘/订阅登记全绿。
- 记档残余：machine-id 仍随机于重建（seed 派生注入 provision 是更深
  手术，hostname/username 才是可见身份面）。

## [0.7.25] - 2026-11-27

### 安全根：OS 钥匙串集成（评审项②，L1）

- **`keychain:<entry>` 引用形**：config.json 任何敏感串可写引用，
  真值存 macOS Keychain / Linux secret-service（keyring 4，纯 Rust
  zbus 后端，无 dbus C 依赖）。`load` 保持引用形——身份比较、
  持久化、fingerprint 全在引用上走；只有建 egress、调 Bot API 的
  使用点经 `secret::resolve` 还原（8 处 proxy_url + 4 处 token
  使用点全接）。
- **写入纪律**：`select_and_apply` 对引用形 proxy_url 更新钥匙串
  本身而非回填明文；失败先中止，残余方向 fail-closed。
- **命令面**：`keychain-set`（stdin 读秘密，不进 argv/ps）、
  `keychain-delete`、`keychain-migrate`（自动备份 + 引用改写，
  只挪带密码 userinfo 的 proxy_url 与非空 bot token）。
- **校验**：引用形 proxy_url 跳过形状检查（真值在使用点校验）；
  引用形 token 仍受成对规则约束。
- **MSRV 守住 1.88**：secret-service 链路的 aes/uuid 钉到兼容版。

## [0.7.24] - 2026-11-27

### 评审后修复（v0.7.23 自审两项）

#### 修复
- **toolchain 重放守卫去排序依赖**：守卫从借用 `/run/egress-armed`
  （tmpfs，生效依赖 egress-lock 与 Lima provision 重放之间未声明的
  boot 顺序）改为独立持久 stamp `/var/lib/creance-toolchain-done`——
  语义精确：下载只在封锁前首启可能成功，该 leg 跑完一次后所有重放
  按设计无望、跳过；首启中断不写 stamp、合法重试。
- **workbench 路由测试去副作用化**：`workbench_calls_only_real_routes`
  不再真执行 `route()`（POST 臂是真 mutation——close_gates/select/
  spawn，此前仅靠"处理器先读 config 而失败"偶然安全），改为路由表
  逐字静态比对——match 路由下强度等价、零副作用。

## [0.7.23] - 2026-11-26

### macOS 实机审计修复批 + 残留清扫（审计全文：docs/AUDIT-2026-11-26-macos.md）

#### 修复（实机验证：lima 2.3.0 / vz / 宿主带系统代理）
- **macOS 上 `cargo test` 不编译**：gateprobe 测试引用 cfg'd-out 的
  `crate::qemu` → 断言块按平台门控。
- **Lima 注入宿主系统代理进 guest**（实锤三重破坏）：`creance-call`
  loopback POST 被代理进黑洞；provision 重放烧干 toolchain 预算
  （单次 boot 5m10s，socat 永远缺席）；宿主代理凭证违规落 guest。
  lima.yaml `propagateProxyEnv: false` + `env:` 置空十拼写双通道
  全堵；`creance-call` 加 `--noproxy`。
- **provision 重放守卫**：toolchain leg 读 `/run/egress-armed` 即在
  重放时整体跳过——二次 `up` 5m10s → 17s。socat 前移到 node
  fallback 之前（尾部 extras 行可死于耗尽，缺转发器是静默断线）。
- **gatewire 条件武装（F-A1 同类）**：单元加
  `ConditionPathExists=%h/.creance-vsock`——daemon 仅在 `cbridged`
  推 marker、fallback 清扫并停单元。systemd 的 boot 自触发路径
  也一并堵死。
- **存量 guest 代理残留自愈**：provision 加无条件 sed scrub 段，
  每次重放剥掉 `/etc/environment` 全部 *_proxy 拼写。
- **`proxy-path` 假 ESCAPE**：无托管路由时报 SKIP（隧道目标按设计
  不存在），配置了但死仍真 ESCAPE。
- **`/tmp/vmhome-*` 悬空链接机会性 GC**；setup 预建 environment dir；
  `compile_error!` 显式收窄 macOS+Linux 二元平台矩阵。

#### 前端
- workbench 重写：自动明暗主题、live 指示、busy 态、订阅可控
  字符串全转义；新增测试钉死——UI 每个 /api 路径必须命中真路由、
  esc() 包裹全部订阅字段、禁绝对 URL fetch。Tauri 壳加托盘菜单
  与关窗驻留。

#### 验证
- 198 tests / 0 fail，clippy -D warnings 干净，fmt/probe-inventory 过。

## [0.7.22] - 2026-11-25

### 深度自审第三轮：fallback 抢端口修复 + 变异矩阵扩展

#### 修复
- **控制面 fallback 抢端口（F-A1 同类隐患）**：vsock 控制桥未服务时，
  gatewire 重启推送不再激活 guest socat——重启改为 `if cbridged` 条件化，
  与数据面同一纪律；fallback 路径（ssh -R gatebridge）独占端口不再被打。
- **覆盖缺口补钉**：控制面 fallback `ensure_named` 腿原无任何钉（M16 变异
  存活）——计数钉补上后复注转红。

#### 自审矩阵第三轮（全部转红）
- M15 重启去条件化 / M16 控制面 fallback 丢弃 / M17 gatewire 单元缺失——
  注入即红，还原即绿。

#### 实机复验
- 控制面 vsock 桥端到端：guest 内 `creance-call` 经 socat→vsock→桥→
  daemon 全程打通；daemon 重起后 resync 推送新端口+token 且 gatewire
  单元条件重启生效；非 plugin 动作在桥上仍 403。

## [0.7.21] — 控制面 vsock 化（宿主通道隐蔽化）+ corroborated 入判词

- **宿主通信通道隐蔽化**：插件控制面从常驻 ssh -R（gatebridge）改为
  第二座 AF_VSOCK 桥（daemon tcp_port）+ guest `creance-gatewire`
  用户单元——闸开状态下宿主 ps 零常驻端口转发进程，剩余 ssh 仅为
  瞬时 guest_script 执行。ssh -R 保留为无 vhost-vsock 宿主与
  legacy/macOS 实例的回退。实机验证：guest 插件调用经 vsock 打通，
  宿主无 gatebridge 进程。
- **macOS 编译修复（平台诚实）**：v0.7.19/20 的 vsock.rs 无条件编译，
  用了 libc 在 macOS 不存在的 accept4/SOCK_CLOEXEC——Mac 上实际编译
  不过。`mod vsock` 现 cfg 门控 Linux，非 Linux 平台用 start 恒失败
  的 stub（watchdog 自然走 ssh -R 回退）。
- **corroborated 入 watchdog 判词**：基线 corroborated=yes 而实测
  未 corroborated → `exit_corrob_lost` 计数（收窄语义：ipinfo 缺席
  不定罪）。守卫行 verbatim 钉死（M14 变异复验转红）。
- 变异矩阵复验：M12 控制面腿反转、M13 forwarder 重启丢失均转红。

## [0.7.20] — A–F 自审修复批（变异注入矩阵）

自审方式：对 v0.7.19 新面做变异注入（逐项注入绕过手段 → 测试必须转红
→ 还原），覆盖缺口先补钉再复验。

- **F-A2（critical）**：vsock splice 在单条连接正常 EOF 时写共享 stop
  旗——任意一条 guest 连接结束即杀死整座桥（accept 循环+全部在飞连
  接），且 watchdog 见 `Some(bridge)` 永不重启，数据面永久死亡。此前
  实机序列（每轮新开闸=新桥）恰好掩盖。修复：连接终结只退出本 splice，
  共享旗仅 `VsockBridge::stop` 可写（prod `stop.store`==1 钉死）。
  实机复验：同一座桥上 FIRST/SECOND/THIRD 三次连续 echo 全通。
- **F-A1**：桥启动失败走 ssh -R 回退时，wire env 推送仍激活 guest
  socat 与 ssh -R 抢同一端口。修复：推送仅在桥实际服务时进行；桥随后
  接管时退役回退隧道（`tunnel::stop` 计数钉 1→2）。
- **覆盖缺口（变异存活→补钉→转红）**：M1 vsock 路由条件反转、M3
  `.gate-synced` 重同步失效、M8 wire 推送失效、M9 关闸不切桥、M10
  fallback 端口冲突、M7 双源取证被旁路——六例补钉前全绿存活，补钉
  后全红。钉新增：vsock 编排 9 项（gate/tests.rs）+ 双源接线 1 项
  （trace.rs `sample_pair_wires_both_sources`）。

## [0.7.19] — A–F 优化批：vsock 数据面 + 硬盘指纹 + 证据双源

- **A+B 自有 wire 数据面**：新实例（`hw_cid>0`）起 vhost-vsock-pci，
  gate daemon 内建 AF_VSOCK→loopback 桥替掉 ssh -R 热路径加密层；
  guest 侧 `creance-wire` 用户单元（socat TCP↔VSOCK）跟随 `.creance-wire`
  env 文件（daemon 推送 + `.wire-synced` marker），linger 保活跨重启。
  旧实例（hw_cid=0）与 macOS/Lima 仍走 ssh -R；vsock 绑定失败回退
  ssh -R。闸态联动不变：Closed→桥停（亚秒切断）。
- **C 硬盘指纹可行子集**：新实例 virtio-blk→ICH9 AHCI + ide-hd（OEM
  ATA model/serial，instance_id 种子化）+ 移除 virtio-rng（-cpu host
  有 RDRAND）。`hw_disks` 记档字段：legacy=virtio，新实例=sata。
  残余记档：ACPI "BOCHS"/chassis 为 qemu 构建边界，virtio-net/9p 保
  留（功能边界）。
- **D Lima/macOS 记档**：vz 呈现 Apple VirtualMac 统一身份，Lima 无
  qemuArgs 注入面（上游 #932 未实现）——SMBIOS 层 macOS 侧不可注入，
  guest 可见字段已由 persona 覆盖。
- **E 证据双源**：trace 采样升级为 1.1.1.1/trace + ipinfo.io 双源——
  国别分歧报错，二源失败降级 `corroborated=false` 并记
  `exit_corroborated=no` 审计键。收窄 F-038 单目的地盲区。
- **F gate 材料自愈**：`.gate-synced` marker 校验失败时 watchdog 每
  ~10s 重推 `~/.creance-gate`（端口+token）直至落地——daemon 重启后
  guest 侧材料不再失同步。

## [0.7.18] — API 稳定化入 CI

- MSRV 实证 1.88 并声明 `rust-version`（workspace + 5 crates）；
  rustdoc `-D warnings`、cargo-semver-checks（基线=上一 tag）入
  ci.sh——实跑抓获 TRACE_URL re-export 降级与 crate 版本停滞。

## [0.7.17] — 出口证据周期采样

- watchdog 每 ~30s 经托管核心采样出口 trace；国别相对授权基线漂移
  →熔断，IP-only 漂移/采样失败只计数；无基线跳过。

## [0.7.16] — 自审修钉

- gatebridge stale 孤儿回收；MAC/UUID 尾字节去相关。

## [0.7.15] — 防探测硬件特征洗白（QEMU）

- instance_id 种子化 OEM 签名：SMBIOS 四表（五厂商笔记本池）+ v4
  UUID + 真实 OUI MAC；identity-reset 随 instance_id 旋转。kvm=off +
  -hypervisor 隐藏 CPU 标志。

## [0.7.14] — guest 认证桥

- daemon 增绑 127.0.0.1 TCP 控制口（仅 GET /status + action=plugin），
  ssh -R 转进 guest；`~/.creance-gate` 材料下发（0600，token 逐次
  轮换）；provision 装 `creance-call` 调用端。

## [0.7.13] — 插件协议（MCP 受控逃逸第一刀）

- gate `plugin` 动作=微型 gate-open：plugins.json 白名单、argv[0] 绝对
  路径、不经 shell、`allow_args` 显式放开、`approval` 标项须持手机
  批条；CLI `plugin-list`/`plugin-call`。

## [0.7.12] — Tauri 桌面壳（0.7 桌面化第一刀）

- `app/` 独立 Tauri 工程（不进 workspace，CI 不受影响）：进程内起
  `creance::serve`（系统分配空闲口），窗口指到 127.0.0.1；托盘每 5s
  轮询 `/api/status` 呈现核心/节点/实例态；IPC `creance_up`/`creance_stop`
  /`proxy_start` 直调 creance-vm 的 `i32` 面——与 CLI 同一代码路径。
- CSP 收紧到 `127.0.0.1:*`；serve 仍绑 loopback 不出网卡。
- Linux 运行需 `libayatana-appindicator3-1`（托盘）；macOS 原生托盘。

## [0.7.11] — 优化轮续：main.rs 拆分 + 返回码统一

- `main.rs` 1334 行按域拆为 `cmds/{mod,identity,proxy,vm}.rs`
  （42/230/177/496 行），main.rs 只剩 Cli/Commands + 分发（405 行含
  测试钉）；源码钉改扫 cmds 四文件。
- `vm::setup_instance` 返回码统一为 `i32`（与同族 `up`/`stop`/`shell`
  一致，错误自打印）——`Result<i32>` 异类消灭。
- QUICKSTART 补「身份与审批」节（persona/identity-reset/迁移/approve）。

## [0.7.10] — 优化轮（审查清单已批项）

- `gate.rs` 2118 行拆为 `gate/{mod,core,daemon,client,tests}.rs`
  （265/528/210/164/965 行）——状态机、daemon 管理面、客户端、测试四
  域分家，原 watchdog 源码钉迁移为四文件拼接断言。
- 服务侧 8 处 `.expect("status")` 换 `status_json` 降级返回——序列化
  失败走错误响应而不是 daemon panic。
- `doctor` 补审批通道启用态检查项。

## [0.7.9] — 全面自审批

- 审批通道收口：`approval_bot_token`/`approval_chat_id` 成对校验进
  config validate（token 须 `<bot_id>:<secret>` 形，chat 须数字或
  @name）；`has_grant` 判启用口径与校验对齐；过期批条自动清理防
  `.approvals/` 无限累积。
- README 补全 Command surface 表（28 命令按生命周期/代理/身份迁移/
  使用面/验收运维分组）——此前只列 4 个，新命令家族全部未记录。

## [0.7.8] — 手机审批通道

- 复用成熟通道规格落地：`creance approve <action>` 经 Telegram Bot 发
  审批请求（含随机回执码），等本人回复该码后在
  `<profile>/.approvals/` 落 10 分钟批条（0600）。Bot 凭据走
  config.json `approval_bot_token` + `approval_chat_id`；API 调用经
  既有代理 egress 栈，宿主机无入站端口。
- 敏感操作接线：`identity-reset` 与 `persona-use` 在通道已配置时须持
  有效批条，否则拒绝并给 `creance approve` 指引；未配置通道默认放行
  （加固项非必须项）。

## [0.7.7] — 2026-11-24

### 新增

- **整机迁移**（`migrate-export`，导入复用 `bundle-import`）：迁移包
  与 Bundle 容器一体（双层密封），清单扩展为 persona 文件 +
  `bundles/` 快照树——换一台机器落盘后 `setup` 即用。导入侧
  relpath 白名单（集内文件或 `bundles/<名>/<文件>` 安全组件），
  `..`/绝对路径/集外名一律拒；子树父目录自动 0700。

## [0.7.6] — 2026-11-24

### 新增

- **两层访问控制·防越权层**：安装期属主绑定——`init`/`setup` 在
  profile 写入 `.owner`（当前 uid，0600）；新探针
  `access-owner-bound`（uid 不一致即判离）与
  `access-perms-locked`（profile 目录 0700、config/guest-profile/
  sources 必须 0600，任何放宽判离）。state 树各级目录收紧
  0700（纵深防御）。
- 探针清单 +2（ROADMAP/README 同步）。

## [0.7.5] — 2026-11-24

### 新增

- **Persona 原子切换**（`persona-save` / `persona-use` /
  `persona-list`）：账号↔专属出口↔身份文件整体快照到
  `<profile>/bundles/<name>/`；切换时先停机校验，再暂存式换回
  （任一环失败不留半切换状态），随后重建 VM 磁盘完成物理隔离——
  同一 VM 串联两个账号身份的坑不存在。persona 名仅允许
  `[A-Za-z0-9_-]`，路径注入天然免疫。

## [0.7.4] — 2026-11-24

### 新增

- **Identity Bundle 双层加密容器**（`bundle-export` / `bundle-import`）：
  内层明文打包 persona（`guest-profile.json` + `config.json` +
  `sources.json`，跨设备一致）；外层主密码 argon2id →
  XChaCha20-Poly1305 密封——"换电脑不换虚拟指纹，没授权打不开包"。
  主密码经 `CREANCE_BUNDLE_PASSWORD` 提供；导入拒绝覆盖既有文件、
  拒绝集外文件名、错误密码一个文件都不落地。

## [0.7.3] — 2026-11-24

### 新增

- **`creance identity-reset` — 指纹一键重置**：轮换 guest 身份指纹
  （hostname/username/session_token，重建实例随之换 machine-id），
  VM 磁盘重建、宿主 workspace 不动。运行中实例拒绝（先 `creance
  stop`）；客机配置不可读时拒绝盲删（F-022 纪律）。

## [0.7.2] — 2026-11-24

### 新增

- **时区跟随实测出口**（`timezone: "auto"`）：配置接受 `"auto"`；
  `gate-open` 观测到出口国别后，把该国的规范时区（42 国
  `CANONICAL_TZ` 表，最大城市时区）写进 guest `~/.creance-tz`
  （best-effort，写不进不否定观测）。OAuth 通道启动浏览器时
  `~/.creance-tz` 优先于 provision 期 `SESSION_TZ`——persona 时区
  自动对齐出口，不再需要手填。指纹判词把 `"auto"` 视为必然一致。
  provision 期 `"auto"` 落 `Etc/UTC` 中性基线，等待首次观测。

## [0.7.1] — 2026-11-24

### 新增

- **`creance oauth` — 按需 OAuth/验证通道**：guest 内预装
  `creance-oauth` 脚本（Xvnc 虚拟显示 + openbox + creance-browser +
  noVNC/websockify，全部绑 127.0.0.1，setsid 脱离 ssh 会话存活）；
  宿主侧 `ssh -L` 空闲端口转发到 noVNC 页面，回车即用即毁
  （X 桌面/浏览器/noVNC/转发全部回收）。OAuth 的 localhost 回调在
  guest 内天然闭环。toolchain 腿补装
  tigervnc-standalone-server/novnc/websockify/openbox。

### Fixed

- 执行测试的 stub 路径重写器：目录前缀只在 token 边界命中——
  `/usr/local/bin/…` 内的 `/bin/` 曾被二次重写成
  `$STUB/usr/local/$STUB/bin/…` 不可达路径。

## [0.7.0] — 2026-11-24

### 新增（0.6.8 规格落进 0.7.x 版本线）

- **浏览器进 guest**：provision toolchain 腿新增 Chrome for Testing
  官方构建（158.0.8127.88，linux64/linux-arm64 双架构 sha256 钉死，
  与 node tarball 同一供应链纪律——不匹配的 zip 拒解包）；运行库
  经 apt 补装，软链 `/usr/local/bin/creance-browser`。实机验证：
  guest 内 `creance-browser --headless` 真实渲染。
- **出口指纹四元组探针**：`exit_policy::fingerprint_verdict`——实测
  出口国别 ↔ VM 时区 ↔ 浏览器语言 ↔ locale 语言一致性表（42 国）。
  "US IP + 东八区 + 中文语言"式穿帮组合现在：
  (a) `gate open` 时 fail-closed（外网保持关闭）；
  (b) escape 探针 `exit-fingerprint-consistent` 判 ESCAPE。
  未登记国别/代理未运行不定罪（NotEnforced）。`Etc/UTC` 视为中立
  时区，`en_US` locale 视为通用基线——默认配置在任意登记出口保持绿。

All notable changes to creance are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/); versions follow
[SemVer](https://semver.org/). During 0.x, breaking changes bump the minor.

## [0.6.25] — 2026-11-23

### Fixed — night-28b (R32 self-audit; child-auditor session was
quota-suspended, main session ran the round itself)

Mutation-verified every R31 fix — 14 injected bypass shapes all went
red — and closed five residuals the sweep found:

- **fuse-region escape** — a `let mut warm = true;` declared just
  BEFORE `let mut core_down_ticks` landed outside the pinned region
  and passed everything. The writable-state helpers are now pinned
  prod-wide: `let mut` == 18, `= true;` == 2, `= false;` == 2,
  `mem::take`/`u32::from` absent; the region pins keep `let mut` == 2
  and the `bool` ban inside the fuse body.
- **ExecStartPost never executed** — the stub-root run proved the
  bootstrap writes the unit, but `systemctl` being stubbed meant the
  stamp line (`iptables-save | grep … > /run/egress-armed`) never
  ran. The test now extracts the unit's literal `sh -c '…'` command,
  replays `iptables-save`/`grep` against the written rules.v4 in the
  same stub root, and asserts the stamp contains exactly the OUTPUT
  rules the privileged probe reads back.
- **rewrite-order corruption** — the stub-root path rewrite used
  sequential `.replace()` calls: `/usr/` → `$STUB/usr/` inserted text
  containing `/sbin/` and `/bin/`, which later passes re-rewrote into
  garbage. Rewrites now run as a single left-to-right pass over the
  earliest matching prefix.
- **top-level verb gaps** — `mv`, `ln`, `chmod`, `chown`, `mkfifo`,
  `mktemp`, `unlink`, `rmdir` added to the banned-token set (all
  legit uses live inside the exempt inner `sh -c` block); `export
  PATH`/`PATH=` line-start prefixes banned (a PATH redirect could
  point `systemctl` at a planted binary).
- Mutation evidence (prod-only, cp-restore harness): `|i, p|` swap,
  dead-closure stop, `mem::zeroed` in vm.rs, fn-pointer verdict
  export, unsafe in an unregistered new file, `Result::Err` guard
  arm, `use … as idir` in lib.rs, bare `false`, `mv`, `export PATH`,
  indented `EGRESSRULES` terminator, `exit 0`, split-quote
  `/bin/systemctl disable`, compound 800ms sleep, pre-decl warm flag
  — every one fails its guard.

## [0.6.24] — 2026-11-23

### Fixed — night-28 (R31 audit round)

Six findings (117–122), all severity S5 — the judge's fourth round of
guard bypasses: every pinned literal was kept verbatim while its
semantics changed underneath it. The fixes move the remaining
counted-shape pins to verbatim line pins, span-aware rules, and
execution-level verification.

- **F-117** — the `verify_and_mark` shell pin covered the callee name
  only: `|i, p|` swapped stop args, a dead `let f = || { stop }`
  closure, a `vm::guest_script_ok`-prefixed canned runner, and a
  substring-checking fake runner all stayed green. The wrapper body
  is now pinned byte-verbatim (`body.trim()` equals the exact
  three-line text) and the two injection tests assert the injected
  script IS `egress_probe_script(vm::nat_allow_hosts())`, not merely
  non-empty.
- **F-118** — the mint-primitive ban covered only 4 of 18 creance-vm
  prod files: `mem::zeroed()` in vm.rs and
  `NonNull::dangling().read()` in qemu/image.rs minted the token, and
  a SAFE `pub(crate) const VERDICT: fn(..) = egress_verdict;` fn
  pointer exported the private verdict. Now the mint bans
  (`transmute`, `MaybeUninit`, `assume_init`, `ptr::read`, `NonNull`,
  `dangling()`, `_sealed` outside gateprobe.rs) and per-file
  `unsafe`/`zeroed` count pins walk EVERY prod file recursively —
  `unsafe` stays `deny` (legit libc calls exist), so counts are
  pinned instead: host.rs 6/2, pidfile.rs 5/0, qemu/mod.rs 4/0,
  runner.rs 3/0, running.rs 2/0, tunnel.rs 2/0, vm.rs 2/0, all others
  0/0. `egress_verdict` occurrences are line-checked (doc comments,
  the gateprobe.rs definition, the `egress_verdict(&out)` call —
  nothing else).
- **F-119** — the Err-arm pin read the first `Err(` line start only:
  a `Result::Err(e) if …` guard arm swallowed the refusal while
  containing a different first `Err(`, and lib.rs could write the
  marker through `use creance_vm::qemu::instance_dir as idir;` plus
  `concat!("provision","ed")`. Now `Result::`/`std::result::Result::`/
  `core::result::Result::` prefixes are stripped before the arm
  check, the arms are pinned as exactly two (`Ok(wrote) => {` and the
  verbatim `Err(e) => return fail(e),`), and six creance-crate prod
  files ban `"provision`/`"isioned"` string fragments, `concat!`,
  `use`-imports and `::instance_dir` path references for
  `instance_dir` (legit uses are all local variables).
- **F-120** — the heredoc-terminator check compared
  `x.trim() == tag`, so ` SKIPRULES` (leading space) terminated the
  span for the test but not for dash, and `exec true`, `true && exit
  0`, or a bare `false` (script's own `set -e`) aborted before the
  lockdown while every count stayed green. The terminator is now
  `*x == tag` byte-exact; top-level command lines are token-scanned
  for banned verbs (`exec`, `exit`, `return`, `eval`, `false`, `cd`,
  `tee`, `dd`, `sudo`, `su`, `kill`, `trap`, `wait`, `source`,
  `cp`, `install`, `xargs`, `builtin`, `chroot`, `setsid`, `nohup`,
  `pushd`, `popd`, `env`/`command`/`nice`/`sudo` line starters,
  absolute-path commands) — heredoc bodies, comments, and the inner
  `timeout … sh -c '…'` toolchain block (a nested `sh` with its own
  quoting where `exit`/`false` are benign) are exempt.
- **F-121** — the whitelist only gated line-STARTING `systemctl` /
  `egress-lock`: `/bin/systemctl disable egress-""lock.service` and a
  `printf … > /etc/system""d/system/net-tune.service` second unit
  passed. Script lines are now normalized (single/double quotes
  stripped) before whitelisting, ANY line containing `systemctl` or
  `egress-lock` must equal a whitelisted literal after
  normalization, and `systemd/system/` writes are count-pinned.
- **F-122** — the watchdog pins counted literals, not lines: a
  renamed `warm` flag (the `grace` word ban respelled) skipped the
  first down tick per stretch, and
  `sleep(Duration::from_millis(500) + Duration::from_millis(300))`
  kept the `from_millis(500)` count while widening the period to
  800ms. The tick and increment lines are now asserted verbatim
  (`std::thread::sleep(Duration::from_millis(500));` ×2,
  `core_down_ticks += 1;` ×1), and the fuse region (counter
  declaration → second reset) may declare no new `let mut` binding
  and contains no `= true;`/`= false;`/`mem::take`/`u32::from`/`bool`.
- **F-120/F-121 execution gate** — `bootstrap_executes_the_lockdown_leg_for_real`
  runs the rendered script under real `sh -e` in a stub root
  (absolute paths rewritten to a temp dir, systemctl/apt/curl/getent
  and friends stubbed) and asserts the artifacts: `rules.v4` bytes
  equal `rules_v4_text`, the unit set is exactly
  `["egress-lock.service"]`, session-env and the sysctl drop-in
  exist, and the systemctl log reads exactly `daemon-reload`,
  `enable egress-lock.service`, `restart egress-lock.service`. An
  early exit of ANY spelling leaves the artifacts unwritten — the
  tests no longer ask whether a line reads right, they ask whether
  the machine state exists.
- Fresh-machine verification on an Ubuntu 24.04 QEMU guest:
  `rm -rf` → `init` → `setup` RC=0 → `up` RC=0 (egress verdict
  proven, marker written, hint printed) → `stop` → `up` RC=0 with
  `restrict=on` in the qemu args.
- Honest residual: token construction carrying no literal (a byte
  array + `from_utf8` spelling `instance_dir` or `"provisioned"`)
  remains detectable only by the compile gate and review, not by
  text scan — noted in the test comment.

## [0.6.23] — 2026-11-23

### Fixed — night-27 (R30 audit round)

Six findings (111–116), all severity S5 — another round of guard
bypasses on the sealed-token chain, the provision script pins, and
the watchdog.

- **F-111** — the production `verify_and_mark` shell had no pins: a
  canned-pass runner or a no-op stop inside it passed every test. The
  wrapper body is now pinned literally (`vm::guest_script` /
  `vm::stop_vm(p, i)`, zero string literals, zero `Ok(`), the
  behavioural fakes assert the injected script is the real probe and
  that stop receives `(profile, instance)` in order, and the body's
  `stop(profile, instance)` arg order plus the verbatim
  `Ok(verified) => Ok(vm::mark_provisioned(…))` arm are pinned.
- **F-112** — the seal was only checked inside gateprobe.rs:
  `pub(super)`/`pub(crate)` verdicts and a `transmute` mint in vm.rs
  stayed green, and the marker could be written before the verdict.
  Now: any `pub`-qualified `fn egress_verdict` line is banned,
  `_sealed`/`transmute` are banned across every creance-vm prod file
  (vm.rs, qemu/mod.rs, qemu/provision.rs, qemu/runner.rs), and the
  verdict→mark positional order is pinned.
- **F-113** — the Err arm pin accepted a comment containing the arm
  text, or a guarded `Err(e) if …` arm placed first; and lib.rs could
  write the marker directly since only main.rs was scanned. Now: the
  first `Err(` line in the call region must be the verbatim
  `Err(e) => return fail(e),`, and every file in the creance crate
  bans a `"provisioned"` literal and any non-`gate_` `instance_dir(`
  call.
- **F-114** — `sh -n` can't prove the cat line executes: an outer
  `: <<'X'` heredoc (dash accepts EOF-terminated) or an early
  `exit 0` swallows it. Now a heredoc span map requires every `<<TAG`
  opener to terminate at a bare TAG line, and the pinned cat/enable
  lines must sit OUTSIDE every span; `exit`/`return` line-starts are
  banned.
- **F-115** — quote-split paths, a `cd`+relative write,
  `systemctl disable` after enable, or an enable line inside a
  heredoc all stayed green. Now all three `cat >` lines, the enable,
  `daemon-reload` and `restart` lines are full-line literal pins that
  must sit outside heredoc spans; `cd`/`pushd`/`popd`/`tee`/`dd`/
  `eval`/`builtin`/`exit`/`return` line-starts are banned; and every
  `systemctl`/`egress-lock` line must be one of the three literals.
- **F-116** — a `grace` counter or an 800ms sampling period widened
  the fuse past the test window. Now `core_down_ticks` bare-count is
  pinned at 5 (decl+inc+threshold+2 resets), `grace` is banned, and
  `from_millis(500)` is pinned at exactly 2 (watchdog tick +
  record-replace loop).

Real-machine re-verify (fresh, per 铁律 4): rm -rf → init → setup
RC=0 → `up` RC=0 (供给完成, marker armed through the sealed chain) →
stop → `up` RC=0 with `restrict=on` present in the qemu args.

## [0.6.22] — 2026-11-23

### Fixed — night-26 (R29 audit round)

Seven findings (104–110), all severity S5 — the sealed-token chain and
its guards still carried bypass channels.

- **F-104** — `verify_and_mark` is now a thin wrapper over
  `verify_and_mark_with(profile, instance, run, stop)`: the guest
  runner and the stop hook are injectable, so a behavioural test
  drives the seam end-to-end — a forged-open output refuses AND stops
  the VM, a runner error refuses AND stops, a pass arms the marker in
  the instance's own `state/qemu/<inst>` directory. Body pins: the
  verdict's input is literally `&out` (bound once), no `.map(`
  between run and verdict, and the body may not contain the
  pass-strings it judges — a canned `"tcp-blocked"` literal is the
  forgery itself.
- **F-105** — the token seal is now compile-enforced both ways:
  `egress_verdict` is private (a `pub` verdict let any workspace crate
  feed it a literal and mint), `mark_provisioned` is `pub(crate)` in
  both vm.rs and qemu/mod.rs, the `_proof: &EgressVerified` signature
  is pinned verbatim (a `&Result`/Option downgrade would arm before
  judging), and the prod region bans `Self { _sealed`, an `impl`
  block, `Default`/`Clone`, `unsafe`/`transmute` — `_sealed: ()`
  exists exactly twice (decl + single mint).
- **F-106** — the Linux marker dispatch could no-op silently (cfg arms
  swapped macos↔linux, `instance_dir` args swapped). Both cfg arms are
  pinned by literal name and the behavioural test asserts the file
  lands at `<profile>/state/qemu/<inst>/provisioned`.
- **F-107** — main.rs's `Err(e)` arm is pinned inside a 600-byte
  window after the call (`return fail(e)` — an `eprintln!`-and-
  continue arm reported "Environment is up" on a dead firewall), and
  the whole creance crate bans a `"provisioned"` literal and
  `instance_dir(&profile` — writing the marker directly there bypasses
  the seal entirely.
- **F-108** — the heredoc exec test sliced only from the `cat >` line,
  so a wrapper opened before it (`if false; then`, an outer
  `: <<'SKIPRULES'`) closed after the slice and never entered it.
  `sh -n` now checks the prefix (wrapped to `exit 0`) and the whole
  rendered script — an unclosed construct fails syntax-check outright.
- **F-109** — substring pins became anchored: the enable line must be
  a whole line (`#`-commented doesn't count), `systemd/` count is
  exactly 1 across all spellings, `cat > ` is exactly 3, `\ncd ` is
  banned, and the egress allowset compares the FULL `grep -vxF` line —
  a trailing appended `-e` can no longer hide.
- **F-110** — watchdog pins hardened: `from_millis(250),` carries its
  trailing comma (a `.max(30s)` chain breaks it), the threshold is the
  verbatim trimmed line `if core_down_ticks >= 3 {` (a `&&`-widened
  condition fails), `let _core_down_ticks` shadow declarations are
  banned (a dead write can't replace a reset), the counter is declared
  exactly once, and the fuse test now asserts the lower bound — still
  Open after ~1.3s, so two dead ticks cannot fuse.

Real-machine re-verify (fresh, per 铁律 4): rm -rf → init → setup
RC=0 → `up` RC=0 (供给完成, marker armed through the sealed chain) →
stop → `up` RC=0 with `restrict=on` present in the qemu args.

## [0.6.21] — 2026-11-23

### Fixed — night-25 (R28 audit round)

- F-099/F-100 (S5): the up-gate verdict chain is now SEALED at the type
  level. New `creance-vm::gateprobe` module mints `EgressVerified` —
  an unforgeable token with a private field — only inside
  `egress_verdict`'s Ok arm; `mark_provisioned` (vm.rs dispatch and
  qemu backend) now takes `&EgressVerified`, so arming the restrict=on
  marker without a real passing verdict is a compile error, not a
  convention a mutation can quietly relax. The whole probe → verdict →
  token → marker chain collapsed into ONE call
  (`gateprobe::verify_and_mark`): main.rs holds no `out` to forge, no
  verdict result to neutralize, no marker call to reorder.
- F-099 (S5): the seven marker-guard bypasses are closed — the source
  walk is recursive and per-file, prod-region slicing pins the
  `#[cfg(test)]` mod to its real shape (a one-line `mod t {}` can no
  longer swallow prod code), inner `#![cfg` attrs and `#[path]` module
  indirection are banned outright, the write path bans `cfg!`/attr
  gates and ANY `.contains(` on the dir (incl. a dual
  `/.creance/`+`/state/qemu/` shape), and the vm.rs dispatch body gets
  the same treatment.
- F-098 (S5): the rules.v4 heredoc is now EXECUTED, not just counted —
  the test slices `cat > … <<'EGRESSRULES' … EGRESSRULES` plus the
  following line into a temp dir and runs it under `sh -e`: a stray
  terminator-shaped line (the v0.6.18 brick, whitespace variants
  included) runs as a command and fails RC=127; `if false` wrapping
  breaks the syntax. Structure pins too: the cat line is literal-equal
  and exactly two lines mention EGRESSRULES.
- F-101 (S5): the fw-fragment allow-set pin now compares the shipped
  `grep -vxF` arg list VERBATIM against the canonical 13-argument set
  built from the renderer's own inputs (entry replacement or embedded
  newlines change the bytes); the systemd unit count uses the broad
  `systemd/system/` path — `cat >/x`, `tee`, drop-ins and second units
  all bump it.
- F-102 (S5): watchdog fuse semantics now have behavioural coverage —
  a dead core during Checking does NOT fuse, fuse latency is asserted
  ≤2.5s, and a fused gate observably kills a real wire process through
  the pidfile path (a spawned `sleep` stands in for the tunnel;
  `reap_orphans` alone won't touch it). Source pins hold the middle:
  250ms sample, >=3 threshold, both counter resets, Open-only
  counting, `tunnel::stop`/`ensure` legs.
- F-103 (S5): OPERATOR-PROMPT 铁律 4 codified — every fix batch's
  real-machine re-verify must include at least one FRESH
  `init → setup → up` leg (the v0.6.18 brick only ever showed on new
  bootstraps).

## [0.6.20] — 2026-11-23

### Fixed — night-24 (R27 audit round)

- F-096 (S4): the v0.6.18 F-094 edit left a stray second `EGRESSRULES`
  line in the rules.v4 heredoc — the rendered bootstrap ran
  `EGRESSRULES` as a command (RC=127), `set -e` aborted before
  egress-lock.service was installed, and every fresh `setup` + `up`
  bricked fail-closed. Removed the stray terminator; the heredoc is
  now checked STRUCTURALLY in tests (exactly one bare terminator line,
  body byte-exact vs `rules_v4_text`).
- F-097 (S5): closed 15 guard-surface bypasses on the F-095
  hardening — the marker-write source scan now walks `src/`
  RECURSIVELY in both crates (new submodule files are in scope),
  allows at most one `#[cfg(test)]` per file, and the "prod region"
  excludes ONLY the trailing test module (code appended after its
  closing brace still counts; prod may never call `tests::*`); the
  up-gate verdict pins the `egress_probe_script` producer call and
  forbids a `let out` shadow; write_marker is also exercised against
  a `~/.creance`-shaped dir and its body may not contain `cfg!`
  compile-gates; the bootstrap pins `ExecStartPost` under ANY
  spelling (systemd accepts blanks around `=`), exactly one unit file
  write, and the probe's allowset is counted exactly (any extra
  entry, e.g. bare tcp, bumps it).
- The QEMU first-boot cloud-init budget is raised 600s → 1200s: on a
  slow link the toolchain download outlasted the old budget and an
  otherwise-healthy first boot was stopped mid-provision (observed on
  this lab: 678s needed). Fail-closed either way — the persistent
  layer lands first — but a slow first `up` no longer fails spuriously.

## [0.6.19] — 2026-11-23

### Added — night-24

- 运行时常驻巡检/自动熔断 (first slice): while the gate is Open the
  lease watchdog now samples the managed core's loopback listener
  every tick (TCP connect, 250 ms timeout). Three consecutive
  failures (≈1.5 s) close the gate with an "auto-fuse" reason and the
  already-closed branch cuts the tunnel on the next tick — end-to-end
  wire cut within ~2 s of core loss, covered by
  `watchdog_fuses_open_gate_when_core_unreachable` (dead port fuses,
  live listener stays open). Sampling is Open-only so the Checking
  window's startup race can't false-fire.

## [0.6.18] — 2026-11-22

### Fixed — night-24 (R26 audit round)

- F-094 (S4): the rules.v4 whole-file allowlist+counts check had two
  remaining lanes — a NUL byte flips GNU grep into binary mode (every
  line filter emits nothing, so an injected `-I OUTPUT -j ACCEPT`
  still read fw-armed) and line counts cannot pin ORDER (`COMMIT`
  early / `*filter` last / `:OUTPUT` after a rule all read armed while
  iptables-restore rejects → next boot unarmed). The persisted file is
  now compared BYTE-EXACT (`cmp -s`) against
  `provision::rules_v4_text` — the new single renderer shared by the
  bootstrap heredoc and the probe, so no second copy can drift. The
  live stamp keeps the `-A OUTPUT` whole-line allowlist. Truth table
  adds NUL + 3 reorder cases; verified on a live restrict=on guest.
- F-095 (S5): the v0.6.17 guard hardening's 11 unguarded mutation
  shapes closed — the marker guard now counts the bare
  `mark_provisioned` name across the WHOLE cli crate (a relay through
  another module counts) and each file is cut at the last line-start
  `#[cfg(test)]` (an injected `// #[cfg(test)]` comment or early
  test-attribute cannot truncate the scan); the verdict must be
  consumed by a literal `match escape::egress_verdict(&out) {`
  (`.or_else(|_| Ok(()))` neutralisation changes the bytes);
  creance-vm counts switch to bare names too (use-as/renamed/
  parenthesized `write_marker` and `mark_provisioned` all count);
  `write_marker` is exercised under a product-shaped instance_dir
  (`…/state/qemu/<inst>`) so a path-prefix gate that declines to
  write fails; the script asserts exactly one `ExecStartPost=` and
  exactly one `egress-armed` occurrence under ANY spelling
  (`/run/./egress-armed`, double-slash paths); a bare
  `-A OUTPUT -j ACCEPT` is asserted absent from the live-side
  allowset.

## [0.6.17] — 2026-11-22

### Fixed — night-23 (R25 audit round)

- F-092 (S4): the rules.v4 side of fw-armed is a WHOLE-FILE check now,
  not a `^-A OUTPUT` line filter — iptables-restore accepts `-I`/`-R`/
  `--append`, leading whitespace, a re-declared `:OUTPUT ACCEPT`, and a
  second `*filter` block, none of which start with `-A OUTPUT`. Every
  non-blank line must literally equal a canonical OUTPUT rule or one of
  the five structural lines, each of which may occur exactly once
  (`*filter`, `:INPUT`/`:FORWARD`/`:OUTPUT DROP [0:0]`, `COMMIT`). The
  live stamp keeps the `-A OUTPUT` filter (iptables-save output is
  already normalized).
- F-093 (S5): the v0.6.16 guard hardening's 9 unguarded mutation
  shapes closed — the marker guard counts the bare `mark_provisioned`
  name in the pre-test region (a `use … as` rename or a parenthesized
  call still counts) and pins the call strictly inside the Ok(()) arm's
  own body, arm-order independent; the creance-vm guard counts
  `write_marker(` too (a direct call skips the whole call-site guard)
  and pins the vm.rs call inside the `pub fn mark_provisioned` body;
  `write_marker` is exercised under a third dir outside the temp dir
  (a path-prefix gate that declines to write now fails); the stamp
  guard counts every `/run/egress-armed` occurrence in the script
  (any spelling — `>`, `>>`, `>/run`, `| tee`); the post-apply tail is
  asserted byte-exact instead of a `iptables` substring blacklist
  (`nft flush` or any other injected line fails); the `-x` in
  `grep -vxF` is itself counted and a canonical-substring line joins
  the truth table.

## [0.6.16] — 2026-11-22

### Fixed — night-23 (R24 audit round)

- F-090 (S4): the fw-armed allowlist is whole-line exact matching
  (`grep -vxF` against the canonical rule lines this product itself
  writes, in both written and iptables-save form) — never a substring
  pattern again. A `-m comment`-forged token, a `!` negation, a port
  range (`--dport 67:65535`), a mixed `NEW,ESTABLISHED` ctstate, or a
  `-p tcp` rule whose comment carries `-p icmp` all read fw-down now;
  each of them had read fw-armed while actually allowing traffic.
  `fw_probe_fragment` takes `nat_hosts: &[&str]` and emits both line
  forms per host, so the canonical set is rendered by the product's own
  NAT-table expansion.
- F-091 (S5): v0.6.15's own guard gaps closed — the marker call-site
  guard counts the bare name (aliases/Err-arms/second sites fail) and
  pins the call between the verdict's `Ok(())` and the probe `Err(e)`
  arms; the creance-vm guard scans `vm.rs` with per-file expected
  counts (mod.rs def-only, runner/provision zero, vm.rs def+dispatch);
  `write_marker` runs under two different dir names so a path-prefix
  gate would be caught; provision asserts the ExecStartPost stamp is
  the only redirect into `/run/egress-armed` and that nothing after the
  apply leg touches netfilter at all; the node-sha `if` is asserted as
  a full line; NAT host tables are pinned to their exact values;
  the executed fw truth table is sliced from the real
  `egress_probe_script` output (the shipped script, not a
  hand-written copy) and covers the F-090 forgery shapes.

## [0.6.15] — 2026-11-22

### Fixed — night-22 (R23 audit round)

- F-086 (S4): the fw-armed check is an allowlist, not a denylist — every
  `-A OUTPUT` line in BOTH `/run/egress-armed` (live stamp) and
  `/etc/iptables/rules.v4` (persisted source) must be `lo`, an
  ESTABLISHED conntrack catch-all, or an ACCEPT to a sanctioned /32 NAT
  host over udp/67 or icmp. A qualified ACCEPT (`-o e+`, `-p tcp`, a
  comment match), a chain jump, or a rules.v4 drift now reads fw-down.
  NAT hosts are single-sourced in `creance_vm::vm::nat_allow_hosts()`.
  Documented residual: intra-boot drift of live netfilter state by a
  privileged guest actor is unobservable unprivileged — and no
  unprivileged path can modify it either.
- F-087 (S5): the probe allowlist fragment runs under real `sh` in a
  truth-table test (STAMP/RULES env overridable); the provisioned
  marker call moved inside the verdict's Ok arm and is guarded as the
  file's single call site; `write_marker` write-once semantics tested;
  provision assertions hardened to exact lines (ExecStartPost, the
  uncommented restart leg, the sha256 conditional, single nodejs.org
  URL); a guard rejects `mark_provisioned` call sites inside
  creance-vm.
- F-088 (S5): CHANGELOG 0.6.10–0.6.14 rewritten against real tag
  ranges — the misplaced idempotent-up, quality-batch, probe-semantics,
  wire, and supply-chain items now sit in their own versions.
- F-089 (S5): r14/r15 verdict tools render against a WRITABLE flag
  path (an unwritable path had rendered the SKIP world — r15 panicked,
  r14 judged a shape the real gate never runs); both re-verified RC=0
  on the armed shape.

## [0.6.14] — 2026-11-22

### Fixed — night-22 (R22 audit round)

- F-082 (S4): the fw-armed probe ran `iptables -L` as the unprivileged
  guest user — permission denied made every `up` fail closed. The
  egress-lock unit now stamps the live OUTPUT section into root-owned
  `/run/egress-armed` (ExecStartPost); the apply leg `systemctl
  restart`s the unit so apply and stamp share one path.
- F-083 (S4): a DROP policy plus a bare `-A OUTPUT -j ACCEPT` no longer
  reads as armed — the probe rejects the unqualified accept.
- F-084 (S5): probe script and verdict factored into
  `escape::egress_probe_script`/`egress_verdict` with per-branch tests;
  `guest_script` places the oracle flag itself (the `oracle_ready`
  parameter is gone); source-order guard pins the provisioned marker
  after the verdict; workbench TE and duplicate-CL get socket-level
  400 tests; provision/Lima pin assertions hardened.
- F-085 (S5): CHANGELOG backfilled for 0.6.10–0.6.13 (this entry itself
  landed after the tag, in 129782d).

## [0.6.13] — 2026-11-22

### Fixed — night-21 (R21 audit round)

- F-078: `guest_script` places the fs-flag oracle itself — no
  caller-supplied `oracle_ready` to wire wrong; wiring test pins it.
- F-079: the v0.6.12 fix surfaces get behavior guards —
  `strict_content_length` ambiguity matrix tests, gate duplicate
  Content-Length → 400 socket test, node tarball sha256 gate and Lima
  image digest pinned assertions.
- F-080: Lima cloud image URL moved from the rolling `release/` dir to
  the immutable dated `release-20261017/` — the pinned digest can no
  longer be invalidated by an Ubuntu refresh (every setup would have
  failed closed).
- F-081: `up` gate now requires positive first-line evidence
  (`fw-armed`) — slirp restrict=on can no longer mask a disarmed guest
  firewall; the `provisioned` marker is written only after every gate
  passes.

## [0.6.12] — 2026-11-22

### Fixed — night-20 (R20 audit round)

- F-076: behavior guards for the v0.6.11 fix surfaces — restrict=on
  lands only with the provisioned marker, QEMU/Lima /32 NAT allow
  tables mutually exclusive, oracle_ready=false single-SKIP, runcmd
  mount-before-bootstrap ordering; r14/r15 verdict tools repaired.
- F-077: restrict=on declaration surfaces aligned; first-provision
  `up` prints the stop+up hint.
- HTTP header parsing consolidated into `creance-net::wire`
  (`parse_header_block` + `strict_content_length`); gate and workbench
  share one parse and reject ambiguous Content-Length.
- Supply chain: node v22.14.0 tarball sha256-pinned per arch (a
  substituted tarball is refused, not unpacked; apt stays the
  fallback); Lima cloudimg digest-pinned. The claude.ai install.sh
  pipe-to-shell remains a documented residual — upstream ships no
  versioned channel.

## [0.6.11] — 2026-11-22

### Fixed — night-19/20 (R19 audit round)

- F-073 (S2): rules.v4 rendered per-backend /32 allows only (QEMU
  10.0.2.2/.3, Lima 192.168.5.2/.3) — a routable path to the host NIC
  is closed.
- F-074: fs-flag probe emits a single SKIP when the oracle cannot be
  placed (no more PASS+SKIP dual verdict).
- F-075: QEMU runcmd mounts before bootstrap; `up` verifies the
  workspace mount (`mountpoint -q`, `mount -a` fallback, honest
  failure).
- slirp `restrict=on`: second line of defense — after provisioning the
  guest's raw-IP egress is cut at NAT level even if in-guest iptables
  is fully bypassed.
- `creance up` is idempotent: an instance already running is reused
  (instance-level flock); a second qemu can no longer clobber qemu.pid
  and orphan the real VM. `DEFAULT_PORT` single-sourced.
- Quality batch: `mihomo -t` and launchctl failures now propagate;
  `sources.json` read errors fail closed instead of minting a fresh
  auth; relay honors `CREANCE_CONFIG`; `proxy-import --url` feeds
  refresh/interval; QMP reads time out (stop/delete can no longer
  block forever on a hung qemu); gate and serve reject ambiguous or
  duplicate Content-Length and Transfer-Encoding smuggling (400);
  PROBE replies need an exact second token; HTTP status lines carry
  reason phrases; gate lock poisoning recovered.
- Probe verdict semantics: a finding emits ESCAPE, a missing tool
  emits SKIP — never a silent PASS.
- Platform shrink: dead code and non-target configuration removed;
  targets are macOS (Apple Silicon) and Ubuntu 24.04 x86_64; the free
  ssh port search no longer collides with its own probe.
- pidfile writes are atomic (write-then-rename).

## [0.6.10] — 2026-11-22

### Fixed — night-18/19 (R18 audit round)

- F-071 (S2): QEMU `up` waited only for sshd, firing the egress probe
  inside the cloud-init provisioning window and killing healthy first
  boots; waits for provisioning to finish.
- F-072 (S2): lockdown lands as persisted artifacts first (rules.v4 +
  egress-lock.service enabled before the toolchain leg); an
  interrupted provision converges to "network up, locked" instead of
  a silently unarmed guest.
- F-068/069/070: probe-oracle and declaration-surface corrections.

## [0.6.9] — 2026-11-22

### Fixed — night-19 (R17 handoff)

- F-067 (S5): README's enforced-probe list still claimed the deleted
  'numeric proxy endpoint' (the space-separated phrase dodged four
  rounds of hyphenated-id sweeps). Removed with an annotation, the
  enumeration completed (external ICMP, positive egress control), and
  README now carries a gate-checked enforced block — all three
  declaration surfaces (ROADMAP, QUICKSTART, README) share the same
  probe-id gate strength.

## [0.6.8] — 2026-11-22

### Fixed — night-18 (R16 handoff)

- F-066 (S5): the probe-id gate's parameterized-family allowlist was a
  free pass — the enforced sock-$s socket-exposure probes are built at
  runtime, invisible to the bidirectional diff, and R16 proved deleting
  them left every automation layer green. The gate now requires the
  family's emission site to be textually present in escape.rs (NC6
  replay fails with a one-line pinpoint). QUICKSTART's category
  enumeration gains the socket class.

## [0.6.7] — 2026-11-22

### Fixed — night-17 (R15 handoff)

- F-065 (S5): the ROADMAP probe inventory missed two live guest probe
  ids — proxy-path (the enforced positive egress control) and
  sock-abstract (the honest-SKIP known gap) — the third recurrence of
  the hand-synced-declaration disease (058 → 063 → 065). The inventory
  is now marker blocks of pure ids, guarded by
  scripts/check-probe-inventory.sh wired into ci.sh: a bidirectional
  diff between code emission sites and the declared inventory — a
  missing id and a ghost id both fail CI with a one-line pinpoint
  (proven by two negative controls). QUICKSTART's category enumeration
  aligned.

## [0.6.6] — 2026-11-21

### Fixed — night-16 (R14 convergence round)

- F-064 (S5): the escape-test missing-line net covered 11 of 12 probes
  — fs-flag-readable emitted through a parameterized shell helper was
  invisible to the expected-id extractor, so that one probe line could
  be swallowed without triggering PROBE transport ESCAPE. The helper is
  gone: the probe emits literally like every other peer and lands in
  the net (r14-convergence [A]/[E] judge green, flipped to post-fix
  assertions).
- (Changelog gap acknowledged: 0.6.2–0.6.5 shipped without entries;
  see git log, docs/AUDIT-2026-11-21.md and harness/findings/.)

## [0.6.1] — 2026-11-21

### Fixed — full-project audit round

Correctness (details in docs/AUDIT-2026-11-21.md):
- the qemu stop ladder's SIGTERM wait judged liveness by the pid file
  that `pidfile::stop` had just deleted — it vacuously succeeded on the
  first tick, the SIGKILL leg was unreachable, and `delete()` could
  unlink the directory of a still-running instance. Waits now probe the
  process (`pidfile::process_alive`).
- `wait_ssh` polled a dead qemu for the full 10-minute budget (hostfwd
  port race kills qemu at spawn) — it now aborts the moment the pid
  file says the process is gone; a failed `up` also stops the half-booted
  VM it leave behind.
- two raw `limactl` queries on macOS bypassed the FINDING-010
  strip-then-set environment discipline (a user-shell LIMA_HOME sent
  them to the global Lima home).
- doctor on aarch64 demanded qemu-system-x86_64; pgrep (the orphan
  sweep's dependency) joined the required-tools checks.
- workspace arguments are validated (absolute, quote-free) BEFORE the
  ~600 MB image download; the image hash is streamed in 8 MiB chunks
  instead of one 600 MB allocation; the gate daemon now gets the relay's
  detach discipline (own process group, stripped environment).

Dead code removed (~500 lines, every claim grep-verified): the whole
`state.rs` ~/.agent-vm legacy, vmname scratch/template machinery, the
never-consumed `SetupOptions.proxy_port`, eleven uncalled paths.rs
helpers plus every fantasy Windows branch (the unix imports at crate
tops made those uncompilable anyway), `Egress::allows`, `credential_env`,
`CAGE_JOB` bookkeeping, three serve.rs leftovers.

Consistency: stale help texts and doc comments thawed to 0.6 reality
(backend split, config resolution order, probe numbering), user-visible
`cage` command names became `creance`, README/ROADMAP/QUICKSTART escape
probe claims updated, harness run-loop now honors the documented
"建议停止" stop verdict, prompts de-personalized.

## [0.6.0] — 2026-11-21

### Added — Linux platform support (Ubuntu, x86_64)

The whole containment stack now runs on Linux hosts, with the macOS
build byte-for-byte untouched in behavior:

- **Native QEMU + cloud-init VM backend** (`creance-vm/src/qemu/`): the
  Ubuntu 24.04 cloud image is downloaded once per profile and verified
  against cloud-images SHA256SUMS; every instance boots a thin qcow2
  overlay with a pure-Rust vFAT `CIDATA` NoCloud seed (fatfs — no
  genisoimage on the host), KVM hard-required (silent TCG refused),
  slirp user networking with exactly one hostfwd (ssh), virtio
  everywhere, the single 9p workspace share, serial-to-log and a QMP
  socket for the stop ladder (powerdown → SIGTERM → token-proven
  SIGKILL). Instance facts live in `instance.json`; the ssh keypair is
  per-instance; cloud-init never grants the guest user sudo at all.
- **In-process managed proxy core**: the same log-relay daemon launchd
  runs, spawned detached in its own process group and pinned by a
  start-token pid file; stop judges liveness by the control socket.
  `physical_interface` on Linux resolves the default-route interface
  from `/proc/net/route` among getifaddrs-reachable non-virtual links.
- **PID-reuse guard armed on Linux**: `process_start_token` reads
  `/proc/<pid>/stat` field 22 (after the last `)` — comm may contain
  delimiters); tunnel/gate/running liveness is start-time-bound again
  instead of silently pid-only.
- **Backend-neutral spine**: `vm::instances_root` / `instance_marker` /
  `SshTarget` / `guest_script` / `instance_running` /
  `declared_mount_count`; tunnel, gate, escape, diagnose and the CLI
  ride them, so the Lima backend keeps working unchanged on macOS.
- `doctor` checks qemu/qemu-img/ssh-keygen and a writable `/dev/kvm` on
  Linux (with install guidance), limactl as before on macOS.

### Fixed

- The pinned node download pointed at a bare `bin/node` path that
  nodejs.org/dist does not ship (404 on every arch — the primary path
  was dead code and slow networks then ate the apt fallback inside the
  300 s budget). It now fetches the official tar.xz and lifts `bin/node`
  out atomically (F-034 discipline kept).
- `install.sh` installed the bundled core into `share/creance/`, a path
  `core_path()` never reads (`../proxy-core/` is its second candidate) —
  installed binaries could not find the core.
- cloud-images SHA256SUMS use GNU binary-mode spelling (`<hash>
  *<file>`); the verifier now strips the asterisk instead of refusing
  every image.
- getifaddrs read the broadcast/peer union on Linux and compared
  `sa_family` as u8 (macOS shapes) — the code had never compiled on
  Linux; `ifa_addr` widened-compare fixes both.

### Verified live (Ubuntu 24.04 host, KVM)

Seven unattended setup→up→shell→escape-test→stop→rebuild cycles: the
vFAT seed is picked up as DataSourceNoCloud, the guest comes up as the
generated identity with no sudo, the 9p workspace is rw, node v22.14.0
lands at /usr/local/bin/node, direct egress/DNS/IPv6 are all dropped,
stop is an ACPI powerdown in seconds with every process reaped, and
escape-test reports 7/7 host probes contained plus every guest probe
PASS except `proxy-path` (the positive control — it needs a real
subscription node). The live network also taught three toolchain
lessons, now guarded by tests: embedded-script quote parity (a lone
apostrophe killed the whole leg in one second), curl-over-urllib on
TLS-fingerprinting networks, and fallback-before-extras ordering under
the 300 s budget.

## [0.5.7] — 2026-11-20

### Fixed — night-13: R11 finding 055

- **F-055**: the provision URL consumed the inner-script ARCH through
  a cross-quote expansion the outer shell never defined — the arch
  segment was empty on every architecture and the pinned node download
  was dead code on the apt fallback. ARCH now expands where it lives;
  the URL's completeness is asserted and probe-verified end to end.

## [0.5.6] — 2026-11-20

### Fixed — night-12: R10 findings 052–054

- **F-052**: night-11's up-refusal edit had been silently overwritten
  (the commit message claimed it; the code never had it) — a deleted
  stamp still skipped the drift check, and `limactl start` on an
  unknown name cloned Lima's default template: an unprovisioned VM
  behind a green exit. The refusal is real now (live-verified both
  cases) and `up` only starts instances this profile set up.
- **F-054**: every provision network step carries a deadline (curl -m,
  apt timeouts) inside one hard 300s toolchain budget — a TCP blackhole
  can no longer get the script killed before the lockdown and sudo
  retirement run. The arch check is POSIX now, so the node download URL
  is finally right on arm64.
- **F-053**: instance names are generated lowercase, matching lima's
  create-time lowercasing — mixed-case names made every existence check
  query a name that never existed.

## [0.5.5] — 2026-11-20

### Fixed — night-11: R9 findings 048–051

- **F-048 (grant path restored)**: the rules reconciliation guessed a
  bare array; the live core answers {"rules":[...]} — every honest core
  was judged divergent and gate-open failed 100% of the time. The
  captured live response is now the frozen fixture of a pure judge
  (with flip/smuggle/bare-array counter-examples).
- **F-049**: a missing or unreadable fingerprint stamp no longer skips
  the drift check — `up` refuses, the escape probe flags a running VM
  without its stamp, and a setup that cannot write the stamp fails.
- **F-050**: an unreadable store (one corrupted sources.json) no longer
  silently blinds both gate-open reconciliations — no store, no
  evidence.
- **F-051**: `creance setup` rebuilds an existing instance (limactl
  delete -f then create; the VM disk is replaced, the host workspace is
  untouched) — every "re-run setup" guidance is finally reachable.

## [0.5.4] — 2026-11-20

### Fixed — night-10: R8 findings 044–047

- **F-044**: `up` no longer refreshes the fingerprint stamp — after the
  promise narrowed to guest-visible fields, a refresh could only
  launder real drift (a bare start never re-provisions). Up now refuses
  to start on drift and points at re-setup.
- **F-045**: the promise fields have a real supply: provision writes
  CAGE_TZ/CAGE_LOCALE/CAGE_LANGUAGE to /etc/profile.d/cage-env.sh (Go
  injects the same trio); browser_language is no longer a vacuous
  promise.
- **F-046**: readiness reconciles the RULES now (a flipped core keeping
  every self-reported field honest while swapping MATCH,CAGE for
  MATCH,DIRECT used to pass), and gate-open reconciles again after the
  trace sample — the flip window shrinks to milliseconds.
- **F-047**: selecting a node is transactional — the old gate's
  revocation comes first and its failure aborts the selection (Go's
  applyProxy semantics), never an open gate behind a changed config
  reported as success.

## [0.5.3] — 2026-11-20

### Fixed — night-09: R7 findings 040–043

- **F-041**: night-08's idempotent sync path stripped exit_policy from
  its comparison, so an anchor change with an unmoved revision kept an
  OPEN gate running on evidence judged against the OLD anchor. The
  anchor is part of "unchanged" now; any drift demands a restart.
- **F-040**: the fingerprint stamp hashed the whole config, so any
  routine host-side operation (a select rotating the revision, an
  anchor tune) left the escape probe permanently red. The stamp now
  records the guest's promise only (timezone, locale, browser
  language); the full fingerprint still guards the up-time running
  lock.
- **F-042**: the core's control socket is enforced by reconciliation,
  not by its secret — live verification showed mihomo's unix controller
  ignores the configured secret entirely (file permissions ARE its
  auth). The secret stays for any TCP path, and gate-open now refuses
  to draw exit evidence from a core whose runtime diverged from its
  generated config (readiness checks mode among everything else).
- **F-043**: selecting a node revokes the gates at once (both CLI and
  workbench paths), matching Go's synchronous applyProxy revocation —
  no more open-gate-with-declared-different-exit window.

## [0.5.2] — 2026-11-20

### Fixed — night-08: R6 findings 036–039

- **F-037 (S2)**: the gate's bearer token lives in memory from start.
  The per-request re-read of the record degraded to an empty token
  when the file was unreadable (chmod 000, the close-removal window)
  and constant_time_eq("", "") passed — a credential-less process
  drove check → grant → open. Live-probe verified: the whole chain now
  403s. A renamed-over loser also no longer accepts the winner's token.
- **F-036**: the exit-drift window is closed. Core restarts (CLI and
  workbench) sync the gate FIRST — a changed exit closes the gate while
  the old core still serves; an idempotent no-change sync keeps the
  gate's state instead of force-retiring it; grants bind to the gate's
  run and the current instant (run_id + created_at minted by gate::open,
  enforced inside the check window, inner/outer report ids symmetric).
  The Go contract's configuration-fingerprint dimension lands with 0.6.
- **F-038**: the evidence's trust boundary is stated honestly — a
  single-destination sample (1.1.1.1-path, now an explicit audit key);
  TLS pins the sample to Cloudflare, single-group core config pins
  evidence to the wire's node, but per-destination routing by the node
  itself is undetectable by one source.
- **F-039**: the ghost workspace manifest at crates/ (a 0.2.0-era
  leftover) is gone; external path-deps resolve the real workspace.
- **R6-H4**: `up` re-pins the fingerprint stamp (proxy_revision is part
  of the fingerprint; a routine proxy-select between runs no longer
  leaves the escape probe permanently red).

## [0.5.1] — 2026-11-19

### Fixed — night-07: R5 findings 032–035

- **F-032**: subscription content can no longer forge the escape verdict.
  A 48-hex password inside imported subscription data (remote,
  attacker-chosen, never reaching the guest) tripped the credentials
  scan into a false escape and exit 1 — a subscription provider could
  weaponize the trust oracle. proxy/sources.json is now explicitly out
  of the probe's scope (whitelisting its fields would be worse: it
  would launder arbitrary hex into the issued set). Live-replayed via
  the poisoning CLI flow: contained, exit 0.
- **F-035**: spawn_daemon no longer dedups on a dying daemon. A live
  pid with no record meant "just starting" or "already exiting";
  deduping there reported up-success with nothing running. The branch
  waits one tick — a fresh daemon publishes its record, a dying one
  exits — then spawns; the run_id handoff absorbs any overlap.
- **F-033**: the fingerprint-consistent probe is alive. Setup pins the
  fingerprint the VM was promised at creation; the probe enforces
  agreement (fresh stamp → contained, drifted config → escape with
  re-pin guidance). Also fixes an intermittent test flake (parallel
  temp-name collisions on subsec-nanos alone).
- **F-034**: the provision node download is atomic (temp + move): a
  mid-transfer curl corpse can no longer sit in /usr/local/bin and
  shadow the apt fallback's working /usr/bin/node.

## [0.5.0] — 2026-11-19

### Added — exit-policy evidence chain (ROADMAP 0.5)

- **`creance gate-open` now grants on evidence, not assertion** (0.4's
  grant carried five self-declared checks, labelled as such): the exit
  is observed live through the configured proxy (Cloudflare trace:
  connecting IP + country), evaluated against the exit-policy anchor —
  static IP equality, dynamic country match, or `any` — under the
  mandatory mainland-IPv4 deny list (6,204 prefixes). Only a Passed
  verdict opens the wire; Failed/Unknown stay closed with the reason and
  the observed exit printed.
- The observation rides the grant as inert evidence keys (`exit_ip`,
  `exit_country`) — part of the record for audit.
- Honesty boundaries, enforced by refusal: region/city-scoped anchors
  evaluate Unknown (the trace source carries no honest region data —
  `colo` is a Cloudflare datacenter, not the exit's region) and stay
  closed until a GeoIP source lands; an unbound default policy refuses
  with binding guidance; a dead proxy means no evidence, never a pass.
- Trust assumption (documented in `evidence.rs`): the observation trusts
  the proxy path to reach 1.1.1.1 — the same trust the wire rests on.
  A second independent trace source for cross-checking is future work.
- `gate::open` takes the caller-supplied checks (the CLI assembles
  structural self-checks + the evidence verdict); the daemon-side
  REQUIRED-set enforcement is unchanged.

### Changed

- Default (unbound) exit policies no longer open: bind a scope in
  config.json first (QUICKSTART has the three recipes). This replaces
  0.4's open-by-default behavior — the gate is now evidence-first.

## [0.4.2] — 2026-11-19

### Fixed — night-06: R4 findings 027–030 + provision fail-open (031)

- **F-028 (S2, live-verified)**: the dual-daemon war. A spawn race or a
  direct `gate-daemon` invocation left a loser alive forever on "a record
  exists", its Closed-state watchdog murdering the winner's tunnel every
  500ms — gate=closed with an intermittently live wire, unmanageable by
  gate-close. The daemon loop now binds to the record's run_id: a
  renamed-over loser retires within a tick, disowned (its drop no longer
  deletes the winner's record — the first fix's live replay caught that
  cascade collapsing the whole gate system), and the watchdog refuses to
  touch the wire it no longer owns. Replay: two daemons converge to one,
  the tunnel pid is stable, the guest wire is continuously up under open
  and continuously down under closed.
- **F-029**: `creance up` mutinied merely slow daemons — any status
  failure (SIGSTOP, a 5s read timeout) deleted the live record, cut the
  tunnel, and spawned a replacement. Liveness evidence is now
  connect-level only (daemon_serving): a frozen daemon still accepts
  connects and is left alone; only ECONNREFUSED/ENOENT retires. retire
  and close_gates share the same errno-based helper (the "unreachable"
  string match is gone). Replay: a frozen daemon makes `up` a pure no-op.
- **F-027**: a dead tunnel ssh lingered as the gate daemon's zombie, and
  zombies pass kill(pid,0) AND keep their start token — ensure()
  short-circuited on the corpse forever (gate Open, wire dead). The
  pid-file liveness check now harvests the caller's own exited children
  via waitpid(WNOHANG); ensure() verifies the ssh survived its settle
  window; reap re-reads ownership before every kill. Replay: kill -9 the
  tunnel, it respawns in ~1s and the guest wire comes back.
- **F-030**: dial targets carrying C0 controls (R4 injected headers into
  an HTTP proxy's CONNECT line via a trailing numeric port) are refused
  at split_addr.
- **F-031**: provision's `set -e` meant a failed apt/mirror aborted the
  script BEFORE the firewall lockdown and sudoers retirement — shipping
  the guest with raw network and passwordless sudo. Installs are
  best-effort now; containment steps always run.
- credentials probe: the store revision (a 48-hex version marker written
  by proxy-select) joined the issued set — the live import+select flow
  tripped the scan as a false escape.

## [0.4.1] — 2026-11-19

### Fixed — night-05: R3 findings 019–023 + three found while fixing (024–026)

- **F-020 (S2, live-verified escape closed)**: the guest user now is the
  generated identity (lima `user:` block: name + neutral comment; uid
  stays host-mirrored — vz virtiofs passes uid numbers through, and that
  mirror is what keeps the writable workspace writable). The cloud-init
  sudoers grant is stripped in provision, the password locked, lima's
  `~/password` file removed: `sudo -n iptables -P OUTPUT ACCEPT` now
  fails — the one-command firewall lift R3 demonstrated is gone. escape
  -test gained `guest-identity` and `guest-privilege` probes. Recreate
  existing environments (`creance stop && creance setup`) to get the new
  guest user.
- **F-019**: a gate record now must prove a serving daemon. spawn_daemon
  pings the record's socket and retires stale records (plus their pid
  file and orphan tunnels) after SIGKILL/reboots; `stop` retires the gate
  via close_and_remove (record removal + immediate tunnel cut); the
  escape gate probe reports "gate record without a live daemon" as an
  ESCAPE instead of blessing the corpse. Live-verified: kill -9 → probe
  flips red → `up` self-heals → probe green, wire still down.
- **F-021**: pid files carry the process start-time token (`pidfile`
  module, shared with running.rs); tunnel/gate stop never signals a
  process the file cannot prove is theirs. A forged pid file against an
  innocent process kills no one.
- **F-022**: username wired end-to-end (ssh tunnel logs in as the
  generated user); load_or_create refuses to reset an unreadable profile
  instead of regenerating identity; the credentials probe scans the whole
  profile directory for token-shaped values against the issued set
  (session token, core auth, gate tokens) — stray secret files are
  escapes; in-guest `env-hex-tokens` probe makes the session token the
  only hex secret in the environment.
- **F-023**: profiles whose physical Lima home cannot fit the socket
  budget fail at setup with an actionable error instead of limactl's raw
  UNIX_PATH_MAX fatal.
- **F-024**: v0.4.0 shipped without its own CI passing (11 fmt diffs, a
  test asserting a removed YAML field) — baseline restored; the release
  gate is a full `scripts/ci.sh` run, always.
- **F-025**: a virgin profile's `up` misread the missing `proxy/`
  directory as daemon failure (spawn succeeded; pid/log writes ENOENT).
  Directories are now created before use; the workbench test no longer
  assumes port 17896 is dead on the host.
- **F-026**: orphan `ssh -R` forwards beyond the pid file's reach are
  reaped by signature (HostKeyAlias + the reverse-forward spec — the
  alias alone also lives in every `limactl shell` client, as the live
  machine demonstrated); "closed = wire down" no longer depends on one
  file's survival.

## [0.4.0] — 2026-11-19

### Added — gate daemon + guest identities (ROADMAP 0.4)
- **gate-daemon**: `creance up` raises a detached gate daemon per
  environment (record-deduped, pid-file managed, stderr logged); `stop`
  retires it via record removal. The gate's watchdog now OWNS the ssh -R
  wire: Closed gate → tunnel down, Open/Checking → tunnel up. Verified
  live: closed = no wire, `gate-open` = wire restored within a second.
- **`creance gate-open` / `gate-close`**: explicit control of the guest's
  only route. The open grant currently carries self-checks only (labelled
  as such); exit-policy evidence integration is 0.5.
- **Guest profiles** (`guest-profile.json`): generated identity —
  cage-<hash> hostname (applied via hostnamectl in provision), non-reserved
  username, 48-hex session token. Created once, never overwritten.
- **One-time credentials**: the ONLY secret the guest receives is the
  cage-issued `CREANCE_SESSION_TOKEN` (provision-time env); rotatable via
  profile rotation. escape-test now hunts host-shaped secrets (API keys /
  private keys) in the guest env — anything beyond the session token is an
  ESCAPE.
- escape-test gate probe enforced: a VM without a gate record is an escape.
- docs/CLOUD-DEVIN.md: Linux-side verification protocol for cloud agents.

## [0.3.0] — 2026-11-19

### Added — the guest network enforcement plane (ROADMAP 0.3)
- Topological containment: provisioned guests get `OUTPUT DROP` by default
  (lo/established/DHCP/ICMP allowed), external DNS and IPv6 disabled —
  direct egress is physically dropped, not merely discouraged. Verified
  live: `net-direct-egress` / `net-dns-external` / `net-ipv6` probes PASS.
- The guest's single wire out: an ssh reverse tunnel (raised by `creance up`,
  torn down by `creance stop`) carrying guest `127.0.0.1:<port>` to the
  host-side core's loopback — the core never leaves host loopback, no LAN
  exposure. Lima's NAT refusing RFC1918 targets and vz rejecting reverse
  portForwards were established experimentally; ssh -R survives both.
- `escape-test` network probes are ENFORCED now (no more SKIP), with a
  positive control (`proxy-path`) proving the only route works; in-guest
  ESCAPE lines fail the run (exit 1).
- `direct`-type nodes importable (explicit DIRECT exit, user-owned choice).

### Fixed
- Instance names budget their length on the PHYSICAL Lima home (deep
  profiles used to blow UNIX_PATH_MAX), restoring isolation after the
  F-010 LIMA_HOME fix exposed real paths.

## [0.2.0] — 2026-11-18

### Added
- Packaged for use: `scripts/install.sh` (build + install + bundled core),
  `docs/QUICKSTART.md`, online-smoke recipe (local mihomo `direct` core —
  real Internet round-trips without owning a node; verified live).
- Night-audit harness (`harness/`): operator prompt with loop/compression/
  findings protocols, 20-entry attack-surface map, escape-drill brief for
  in-VM model red-teaming.
- `escape-test` command: automated containment probes (host-side now,
  in-guest script with a flag-file oracle; unimplemented layers report
  `not enforced` instead of faking a pass).
- `proxy-refresh` (re-fetch URL-backed sources), `proxy-import --url`,
  `serve` workbench (loopback HTTP + single-page UI), `doctor` diagnostics,
  `setup`/`up`/`shell`/`stop` VM lifecycle via limactl, gate control plane
  (unix-socket HTTP state machine with lease watchdog and revision sync).

### Changed
- **Rename to creance**, split into five layered crates: `creance-net`,
  `creance-vm`, `creance-proxy`, `creance-gate`, `creance`. `CREANCE_CONFIG`
  env (legacy `CLAUDE_CAGE_CONFIG` still honored); default profile
  `~/.creance` with legacy `~/.claude-cage` fallback.
- Buffered header reads everywhere (8 KiB chunks + replay reader) replacing
  four byte-at-a-time copies.

### Fixed
- Subscription import: key canonicalization before counting (`Name:`-style
  nodes panicked or collided IDs), ws-headers union merge.
- SSRF: subscription redirects to literal loopback/private/link-local
  targets refused.
- mihomo core spawned with a clean environment (host proxies/credentials no
  longer leak in); relay signal handlers installed before spawn.
- Gate lifecycle: listener/watchdog ownership, socket-directory cleanup,
  poisoned-lock recovery.
- DoH/body reads: Content-Length exact reads (EOF-wait hang), oversize
  probe on length-less bodies, expired deadlines fail fast, dial/TLS honor
  the caller's budget.
- proxy-start idempotence (matching running core is a no-op), launchd
  bootstrap rollback, sha256-based relay/core copies.

## [0.1.0] — 2026-11-18

Initial Rust rewrite of the Claude Cage control plane: proxy-only egress
(SOCKS5/CONNECT/TLS/DoH, zero direct fallback), managed proxy under launchd,
VM lifecycle, exit policy with the mainland deny list, subscription store.
