# R4 网络生产方案评审：先 wire-only/no-NIC，不把透明 netstack 当默认主线（2026-12-07）

依据：vz-native spike、现有 guest TUN/wire 架构、Apple Virtualization 文档、smoltcp/sing-tun/mihomo 公开实现。本文是对 `VMRUNTIME-DESIGN-2026-12-07.md` 中“R4 透明 netstack”的重新评审，不是简单照搬原假设。

## 结论先行

**不建议把自研透明 TCP/UDP netstack 作为 vz-native 生产化的第一主线。**

更好的路线是：

1. guest 内继续由 mihomo TUN/fake-ip 做应用透明出口；
2. guest 上游继续连接 loopback wire；
3. wire/control/desktop 全部迁移到 virtio-vsock；
4. 正常运行态 VM **不配置任何 NIC**；
5. 只有 provisioning 专用启动才临时挂 NAT/网络，完成后重启用无 NIC 形态。

这条路线复用已经实证过的 guest TUN + wire 数据面，比“宿主机用 Rust 重写一个透明 TCP/IP 栈”更小、更安全、更容易审计。正常运行态没有 NIC时，guest 不是“防火墙规则正确地阻止直连”，而是**没有通往宿主的以太网/IP NIC 可走直连**（loopback 与受控 TUN 仍存在，但它们不构成上游出口），拓扑约束更强。

透明 netstack 不是永久否定；它降级为备选/后续研究项。只有当未来出现“必须让 guest 看见真实三层网络语义”的需求（例如 raw IP、ICMP、复杂 UDP 协议、非 socks 兼容 wire）时，才值得投入。

## 为什么原 R4 假设需要修正

vz-native spike 的判断是：生产化核心难点是透明 TCP/UDP netstack。这个判断在“vz-native 必须给 guest 一张可用 IP 网卡”的前提下成立。

但 creance 现有产品架构并不依赖 guest 直接发 raw IP：

- provision 已在 guest 安装 mihomo TUN；
- DNS 走 fake-ip，应用看到的地址是 `198.18.0.0/16` 合成地址；
- guest mihomo 的上游是 `127.0.0.1` 的 wire SOCKS；
- `creance-wire` forwarder 已能把 guest loopback TCP 桥到宿主 AF_VSOCK listener；
- guest egress-lock 仍作为第二层防线丢弃 raw egress。

也就是说，runtime NIC 在当前产品语义里主要服务两类事情：

1. provisioning 阶段下载系统包/工具链；
2. ssh/desktop/control 通道。

这两类都不必然需要一张真实 NIC：provision 可以是专用启动形态；ssh/desktop/control 可以桥接到 vsock。

## 候选方案对比

| 方案 | 安全语义 | 工程风险 | 性能/正确性 | 结论 |
|---|---|---|---|---|
| A. Rust/smoltcp 透明 netstack | host-held Ethernet endpoint，拓扑强 | 高：要实现 TCP/UDP/DNS/NAT/backpressure/资源隔离 | smoltcp 无 SACK、无 SWS avoidance、无 timestamp；虚拟链路低延迟可降低影响，但 adversarial guest 资源消耗难 | 备选，不做第一主线 |
| B. Go gVisor/sing-tun sidecar | 同样可达 host-held | 中高：引入 Go 进程/构建链/生命周期；VZ 帧是 L2，sing-tun 主要面向 L3 TUN | gVisor TCP 更完整，sing-tun 明确启用 SACK；但跨语言运维复杂 | 不选为默认；可作为应急参考 |
| C. wire-only/no-NIC + vsock | 运行态无 NIC，最强 fail-closed | 中：vsock 控制面、VZ 进程所有权、provision 双阶段 | 复用现有 mihomo/socat 数据面；无需重写 TCP/IP | **推荐主线** |
| D. 保留 backend NAT + guest 防火墙 | 当前形态 | 低 | 已工作 | 兼容/回退，不是 vz-native 目标形态 |

### smoltcp 的客观限制

smoltcp  README 明确列出 TCP 能力边界：支持窗口缩放、乱序重组、keep-alive、RTO、delayed ACK、Nagle，CUBIC/Reno 可选；但 SACK、silly window syndrome avoidance、timestamping 等未实现。它可用于 spike，也确实适合裸机/嵌入式，但生产 transparent proxy 面对的是**可能运行不可信代码的 guest**。缺失的不只是峰值性能特性，还包括异常流量、资源消耗和边角兼容性风险。

### gVisor 的客观优势与代价

sing-tun/gVisor 是更完整的用户态 TCP/IP 栈，代码明确启用 TCP SACK，并有 UDP NAT/timeout/过滤模型。mihomo 自身 TUN 也使用 sing-tun。问题是：

- 它是 Go 生态，不是 Rust；
- creance 需要新增一类 Go helper 的供应链、构建、签名、生命周期和崩溃治理；
- VZ file-handle attachment 传的是 Ethernet frame，而 sing-tun 的常规入口是 L3 TUN packet，中间仍要写 L2/L3 适配；
- 这会把“Rust 重构”的性能/供应链叙事稀释掉。

因此 gVisor 是重要参考，不应成为默认实现。

## 推荐主线：wire-only/no-NIC 生产形态

### 运行态拓扑

```text
agent / browser / CLI in guest
        │
        ▼
guest mihomo TUN + fake-ip
        │
        ▼ SOCKS to 127.0.0.1
guest creance-wire forwarder (socat or Rust replacement)
        │
        ▼ virtio-vsock
host runtime supervisor
        │
        ▼ local SOCKS
host mihomo managed core
        │
        ▼
selected proxy exit
```

关键点：VM 正常运行态**没有 virtio-net 设备**。guest 内即便 malware 清掉 iptables、硬编码 DNS、禁用 mihomo，也没有 IP NIC 可以发直连流量。fail-closed 从软件策略提升为设备拓扑事实。

### provisioning 双阶段

网络只在 setup/provision 阶段存在：

1. **provision boot**：临时挂 QEMU user-mode NAT 或 vz backend-managed NAT；执行 cloud-init、包安装、工具链准备、egress-lock 写入。
2. **seal/restart**：provision 完成后写入 marker，停止 VM。
3. **runtime boot**：以零 NIC 配置启动；agent 只在此时进入。

这不是把 provisioning 直连风险伪装成不存在，而是把它限制在“用户尚未放入 agent 的一次性安装启动”。后续懒安装 agent/浏览器工具仍可在 runtime boot 中工作，因为应用层流量会走 guest TUN → wire → managed exit，不需要 NIC。

实现上要处理：

- cloud-init/networkd 不在无 NIC 启动时长时间等待；
- runtime disk 标记 provision 完成，未完成则禁止 runtime boot；
- 若 provision 中断，下一次仍走 provision boot，不进入 agent runtime；
- egress-lock 继续保留，作为未来调试/兼容 NIC 形态的 defense-in-depth。

### 控制面迁移到 vsock

先指出一个真实鸡生蛋：当前 gate daemon 推送 `~/.creance-wire` 材料仍走 `guest_script`/ssh；无 NIC 后这条推送路径本身也消失。因此 **wire-only 不能先做网络裁剪再补控制面，必须先完成 vsock 控制面**，否则 gate open 后 guest forwarder 永远拿不到 PORT/AUTH。

无 NIC 后 ssh 不能再依赖 IP hostfwd。最低成本方案不是立刻重写一套 RPC，而是把现有 ssh 字节流桥到 vsock：

1. guest 内启动 forwarder：`VSOCK-LISTEN:<control-port>` → `127.0.0.1:22`；
2. host ssh 使用 `ProxyCommand`/stdio bridge 连接 vsock；
3. 终端、desktop `ssh -W`、文件复制、exec 都继续沿用 ssh 语义；
4. 后续再评估是否用专用 guest agent 取代 ssh。

macOS vz-native 的特殊约束：Apple 的 `VZVirtioSocketDevice` API 挂在 VM 对象的 `socketDevices` 上，host 侧不是一个全局 AF_VSOCK socket；从 API 形态推断，**谁启动/持有 VM，谁才能连接 guest vsock 端口**。这一点必须在 supervisor spike 中实证。这要求 vz-native runtime 有一个长期存活的 per-environment supervisor 进程，并通过私有 Unix domain socket 向 CLI/serve 暴露受控桥接能力。这个 supervisor 不是控制面云服务，只是本机 runtime 进程。

Linux QEMU 则可以直接使用 host AF_VSOCK/UDS 形态，但应走同一 `ControlTransport` 抽象，避免产品层分裂。

注意现实约束：0.9.4 已把 ssh -R 恢复为唯一默认数据面，因为宿主 vsock bind/listen 成功不代表 guest→host 传输可用；嵌套虚拟化云内核上出现过连接直接 reset。wire-only 路线不是“直接打开现有 vsock 代码”——必须先加入端到端健康证据、传输失败回退和吞吐/背压测试，否则只是把已知静默坏死换个位置。

### N1 低风险落地状态（2026-12-07 云端 Linux 实测）

已落地的不是默认切换，而是一个显式 opt-in 的控制面 seam：

- `creance-vm/src/control.rs` 定义 `ControlTransport::{Ip,Vsock}`；默认仍为 `Ip`，`CREANCE_CONTROL_TRANSPORT=vsock` 才启用实验路径，非法值直接失败。
- QEMU `SshTarget` 现在携带 guest CID 与 provisioning generation；只有 generation≥2 的磁盘才被允许走 ssh-over-vsock，老磁盘给出“重建环境”错误而不是静默超时。
- provision generation 2 安装 system 级 `creance-sshwire.service`：`VSOCK-LISTEN:2222` → `127.0.0.1:22`。必须是开机即起的 system unit——no-NIC 后不存在“第一次 IP ssh 登录”来启动 user manager。认证仍是 sshd/pinned host key，不新增 trust bypass。
- provision generation 3 增加 `/etc/needrestart/conf.d/creance-sshwire.conf`：unattended-upgrade 后 needrestart 不得自动重启该 libc-linked forwarder；generation 2 磁盘仍可启动 no-NIC，但 doctor 会建议重建以获得控制面稳定性硬化。
- host 隐藏命令 `creance control-stdio <cid> <port>` 作为 ssh `ProxyCommand`；所有既有 ssh 调用点仍走同一个 `apply_ssh_options` 入口，因此 terminal、desktop `ssh -W`、exec、wire 材料推送共享同一 transport seam。
- Tauri 壳也识别同一 helper 模式，避免桌面进程把自身路径写进 `ProxyCommand` 后无法执行。

云端 scratch QEMU 实测（cid 已分配、guest 内临时启动同命令的 forwarder）：

- vsock echo 在 stdin 保持打开时仍能双向收发；
- 完整 OpenSSH over vsock 命令返回 `vsock-ssh-ok`；
- `CREANCE_CONTROL_TRANSPORT=vsock creance shell` 集成路径返回 `integrated-vsock-ok`；
- 未设置变量时默认 IP hostfwd 仍返回 `default-ip-ok`；非法 transport 值 fail-fast。

这轮实测同时抓到两个实现级问题并已修复：AF_VSOCK connect 不受 ssh `ConnectTimeout` 保护，必须非阻塞 connect/poll 加 5 秒上限；ProxyCommand 的 stdout 是管道，Rust stdout 缓冲会把 ssh banner 藏到 EOF，必须每帧 flush。它们正是为什么不能把“socket 能开”当成健康证据。

边界仍明确：这只是 host-initiated ssh 控制面证据；既有 guest-initiated wire 数据面（`VSOCK-CONNECT:2:<port>`）在嵌套云内核上的传输坏死问题没有因此被推翻。`vsock` 不是默认值，也不能在首次 provision 前假定可用；老 generation 1 环境需要重建才会拥有 sshwire。

### UDP/DNS/QUIC 策略

wire-only 不改变现有 guest mihomo 语义：

- DNS 仍 fake-ip；
- TCP 仍由 mihomo 上游到 wire；
- UDP 是否转发由 mihomo/wire 能力决定；不支持时必须 fail-closed；
- QUIC/UDP443 默认仍按网络泄露评审的保守策略处理；
- WebRTC 不能绕出 VM，因为无 NIC；但它可能在 guest 私网/TUN 面上形成指纹，浏览器策略仍需配置。

## 如果未来仍做透明 netstack，验收必须满足这些硬条件

只有当 wire-only 无法覆盖未来需求时，才允许重启透明 netstack 项目。届时不得以“spike 能 curl 200”为生产证据，必须满足：

1. **帧模型**：`VZFileHandleNetworkDeviceAttachment` 是 data-link Ethernet frame；smoltcp Ethernet MTU 需包含 14 字节 Ethernet header（1514），不能沿用 IP MTU 1500。
2. **L2 白名单**：只回答 guest MAC 到 gateway MAC 的 ARP；broadcast/multicast/unknown ether type 全计数并丢弃。
3. **IPv4 only 初始版**：IPv6 全drop；不实现“半套 v6”。
4. **TCP 终止**：正确 SYN/ACK/FIN/RST、乱序重组、重传、窗口、backpressure、连接表上限、half-close；对 adversarial guest 做内存/连接速率约束。
5. **UDP 策略**：DNS fake-ip 优先；非 DNS UDP 默认 fail-closed，启用时必须有 association timeout、NAT 表上限和目的端审计。
6. **ICMP**：不为伪装而伪造公网 echo；要么本地明确回答 gateway，要么丢弃。探针不能把“ gateway 可达”误写成“公网直连可达”。
7. **性能**：单连接吞吐、并发连接、长时间 idle、突发 small writes、large downloads 全部基准化；CPU 不得恒定 polling 100%。
8. **安全测试**：fuzz/mutation frame、fragment、TCP flag abuse、资源耗尽、guest 清 iptables、DNS/UDP/ICMP/direct-IP 负路径。
9. **证据链**：foreign frame/unknown protocol/drop counters 进入 escape-test/status，不得静默。

## 推荐实施分期（替代原 R4 单个大坑）

### N0：决策修正（本轮）

- 记录“不以透明 netstack 为第一主线”的原因。
- 更新 VmRuntime 路线，把 network ownership 的目标从“必须 host-held NIC”扩展为“首选 no-NIC wire-only，host-held 作为可选能力”。

### N1：控制传输抽象（云端可先做）

在 Rust 侧定义统一接口：

- `SshStdioTransport`（当前 fallback）
- `VsockStdioTransport`（目标）
- `RuntimeControlBridge`（向 ssh/desktop/exec 提供 stdio-like channel）

先做类型、生命周期、取消、错误语义和单元测试，不改变现有行为。

### N2：Linux QEMU no-NIC 实验

低风险实验路径已落地并产品化为持久配置（2026-12-07）：profile config 现在携带 `runtime_network`/`control_transport`（默认 `nat/ip` 且默认值不写入 canonical config），`creance runtime-mode none` 会原子持久化 `none+vsock`，`creance runtime-mode nat` 恢复 `nat+ip`；`CREANCE_QEMU_RUNTIME_NETWORK`/`CREANCE_CONTROL_TRANSPORT` 只保留为显式 debug override。缺少 generation/vsock/控制面条件仍在 spawn 前 fail-fast。默认 `nat` 形态不变。首次 provisioning 仍走 NAT hostfwd；后续 runtime boot 可显式无 NIC。

实现中抓到一个关键 QEMU 陷阱：只是省略 `-netdev/-device virtio-net` 并不等于无 NIC——QEMU 会补一张默认 user-mode NIC。实验分支必须显式传 `-nic none`。这也说明网络拓扑断言必须以 guest `ip link` 实证，不能以命令行“没写网卡”推断。

scratch QEMU 全生命周期实测（2026-12-07，真实重建磁盘，不再手工对齐 generation）：

- provision boot：`creance setup` 后首次 `creance up` 走默认 NAT/hostfwd，cloud-init `status: done`，行为 egress guard 通过；`provisioned=ok`，`provision-gen=2`。
- runtime boot：`stop` 后最初以 `CREANCE_CONTROL_TRANSPORT=vsock CREANCE_QEMU_RUNTIME_NETWORK=none creance up` 启动，24 秒返回成功；qemu 进程含 `-nic none` 与 `vhost-vsock-pci`，无 `-netdev`/hostfwd。2026-12-07 后续又验证持久配置路径：`creance runtime-mode none` 后在同一已 provisioned 磁盘上无 env 执行 `up`，22 秒成功，live contract 为 `none+vsock`；这证明 NEW boot intent 已从命令/编排层一路传入 QEMU argv 与 boot contract，而不是 runner 重新读取进程环境。
- 无 NIC 拓扑：guest `ip -o link` 在闸开前只有 `lo`；开闸、egress core 启动后为 `lo,creance0`，没有任何 `enp*`/上游 NIC。测试后恢复默认 NAT，guest 重新出现 `enp0s3` 且默认 IP ssh 控制可用；随后又在默认 NAT 形态完成 `gate-open` + `curl https://example.com` 200 回归，证明全局 resolver 改动没有破坏默认路径。
- boot/systemd 语义：`systemctl is-system-running=running`；`systemd-networkd-wait-online` 在无 NIC boot 为 `inactive` 而不是 degraded，不阻塞 `up`。boot-time `creance-sshwire.service` 自动 active，且以 guest 非 root 用户运行（`/dev/vsock` world-rw，无需 root）。
- 控制面：ssh/exec/gate/wire 推送均经 `control-stdio` + AF_VSOCK 工作；`ssh -R` wire tunnel 也骑在同一 ssh-over-vsock 控制连接上，无需 guest-initiated vsock 数据面。
- DNS 自举：无 networkd link 时原 per-link drop-in 不存在，systemd-resolved 会报 “No appropriate name servers or networks”。provision 现在写入全局 `resolved.conf.d`（`DNS=1.1.1.1`、`Domains=~.`）；无 NIC boot 中 resolved 仍有全局路由域，查询再被 TUN fake-ip/dns-hijack 捕获。
- 托管核心正路径：托管核心（direct-egress 节点）+ `gate-open` 后，guest wire listener 存在、`creance-egress` active、`resolvectl query example.com` 返回 `198.18.0.5` fake-ip，`curl https://example.com` 返回 200，出口 IP 可观测。因 runtime 无 NIC，这个 200 不可能是 guest 直连。
- fail-closed 精确形态：`gate-close` 后 guest wire listener 消失，`curl https://example.com` 与 numeric `https://1.1.1.1/` 都返回 `000`，OpenSSL 侧为 `SSL_ERROR_SYSCALL`；wire 材料文件与 egress 服务仍可存在，但实际 loopback wire 已断开。
- escape-test：guest 网络探针在 no-NIC + open 状态全部给出预期结果（`net-direct-egress PASS`、`net-dns-external PASS`、`net-ipv6 PASS`、`proxy-path PASS`；ICMP 按 TUN 语义诚实 SKIP）。本轮 scratch 的总退出码当时仍被无关的陈旧 `serve-token-*` host hygiene 项打红；2026-12-07 后续已修正语义：精确、私有、单 token 的 serve-token 工件属于已发行状态。修正后在同一 no-NIC + open 环境、且 profile 内存在 serve-token 工件时，`escape-test` 实际退出码为 0。
- wire 材料下发仍是 gate daemon 的异步同步：`gate-open` 返回后可能需要十秒级才看到 `.creance-wire`/listener/egress active。这不是 no-NIC 新引入的问题，但后续产品状态机应把“闸开”和“wire ready”分开建模。

云端嵌套环境的 guest-initiated AF_VSOCK 数据面曾证明可能内核层 reset；本轮实证的是 host-initiated ssh-over-vsock 控制面以及骑其上的 ssh -R wire。它足以支撑 no-NIC 实验主线，但不能外推为所有 AF_VSOCK 数据面形态在所有宿主内核可用。

### N3：vz-native supervisor spike

macOS 必须验证：

- per-environment supervisor 能持有 VM；
- VZ vsock listener/host connect 能同时服务 data/control；
- supervisor 崩溃/重启时 VM 状态与 cleanup 语义清晰；
- unix socket 权限、pid ownership、并发连接、backpressure 正确。

### N4：runtime boot 默认切换

只有当 N2/N3 实证后才允许 vz-native 或 QEMU runtime 默认 no-NIC。保留显式 debug fallback：有 NIC 的兼容模式只能用于诊断，不作为 agent 默认。

## 对 VmRuntime 能力模型的修正

`NetworkOwnership` 已增加 `NoRuntimeNetwork`：runtime 正常运行态没有 guest NIC；所有应用出口经由 guest TUN + vsock/ssh wire。它比 `HostHeldEndpoint` 更强，也不应被表述成“网络能力缺失”。对 agent 产品语义来说，它是网络收口完成态。`/api/status.runtime` 现在同时报告静态后端能力与可信 active boot contract：QEMU spawn 记录 network/control/pid/start-token，只有 pid/start-token 匹配且 qemu 存活才生效；无 NIC boot 后续 ssh 控制面也从该 contract 继承，不再依赖每个调用进程重复设置实验环境变量。

## 最终建议

下一轮 VmRuntime 低风险实施不要先写透明 netstack。先做：

1. `NoRuntimeNetwork` 能力词汇和状态暴露；
2. control/wire transport 抽象；
3. Linux QEMU provision/runtime 双阶段网络形态设计；
4. vz-native supervisor 任务书。

透明 netstack保留为研究附录。这样更符合业主长期架构与性能优先的方向：删掉一个高风险网络栈，而不是新增一个高风险网络栈。

## N4 默认切换评审（2026-12-07，云端结论）

结论：**暂不默认切换**。wire-only/no-NIC 的方向、实验路径和状态建模已经成立，但“默认”还缺一组产品级闭环；现在切换会把一个强拓扑实验变成支持风险。

已成立证据：

- provision NAT → runtime no-NIC 的显式实验路径完成真实 QEMU 全生命周期验证；
- no-NIC boot 中 guest 只有 `lo`（开闸后另有 `creance0` TUN），托管核心正路径、fake-ip DNS、fail-closed、恢复 NAT 均实证；
- wire-ready 不再只凭 marker：材料匹配 + owned ssh -R pid/start-token，真实 QEMU 上观察到 `syncing → ready → off`；
- 首次材料同步 10 秒节流已消除，实测 open→ready 约 1.3 秒；
- QEMU boot contract 已绑定 pid/start-token，`/api/status.runtime` 能区分 NAT 与 no-NIC；无 NIC boot 后续 CLI/serve 自动继承 vsock 控制面，显式 `ip` 会 fail-fast。

默认切换前仍缺：

1. ~~**provision seal/reboot 编排**~~（2026-12-07 已实现并云端实机验证）：显式请求 sealed runtime 时，首次 `up` 先用临时 NAT+IP 完成 provisioning；egress 行为证据和 marker 落地后，同一 `up` 编排自动停止临时 boot、以无运行时网卡 + ssh-over-vsock 重启，并在最终拓扑重新跑行为防线验证。gate daemon/wire/readiness marker 只在最终 boot 上建立。实测 fresh profile：单次 `up` 206 秒完成 provisioning→seal→reboot→最终验证；`provisioned`/`generation=2` 后 final contract 为 `none+vsock`，QEMU 参数含 `-nic none` 且无 hostfwd，guest links 仅 `lo`，sshwire active，iptables stamp armed，wire ssh -R 经 vsock ProxyCommand 建立。crash/顺序恢复路径也实测：已 provisioned 的 NAT runtime 上再次以 sealed env 执行 `up` 会自动停止临时形态并 reboot 为 `none+vsock`。过程中补修两个真实运输层问题：provisioning 末尾 networkd restart 可把 in-flight ssh 黑洞数分钟（统一 ServerAlive keepalive）；同进程 stop 需 zombie-aware liveness。仍缺的是默认化产品决策，不再是编排本身。
2. **长时稳定性证据**：ssh-over-vsock control + 骑其上的 ssh -R wire 已证明可用；2026-12-07 补测 20MiB guest→host 传输 0.37s 完成（约 54MiB/s，单点吞吐而非性能承诺）。同一 sealed no-NIC QEMU 环境完成 2 小时 reauth-aware wire soak：118/118 次分钟级 HTTPS 小请求成功、0 failure；4 次 25 分钟间隔 `gate-open` 重授权全部 rc0 且出口均 US；初始/中段/末尾三轮 4 路并行 ×10MiB sustained/backpressure 均 4/4 成功（各约 40MiB，39–40 秒）。诚实边界：约 72 分钟时 guest sshwire/socat 服务发生一次重启，ssh -R/gatebridge pid 从 1259361/1259125 更换为 1309380/1309376；daemon 在一个探针周期内重建，118 次探针无一失败。因此这证明的是服务级稳定性与自愈，不是单条 ssh 连接永不掉线。后续代码级追查发现高置信根因：Ubuntu unattended-upgrade/needrestart 会因 libc 更新重启 socat 类 vsock 代理，Canonical Noble `sshd-vsock` 公开案例与我们日志形态一致；新 provision 已写入 needrestart override，将该重启延迟到计划内 guest reboot。已有磁盘需重建获得该硬化；默认化前仍建议在修复后的新磁盘复跑一次长时 soak。
3. **桌面/终端全通道回归**：2026-12-07 已在 no-NIC boot 实机补验：terminal WebSocket 输入/输出闭环返回 `term-vsock-ok`；`/api/desktop/open` 成功后 desktop WebSocket 首帧为 `RFB 003.008\n`，证明 browser→serve WS→ssh -W→guest Xvnc 字节链经 boot-contract vsock 控制面工作。仍缺长时交互回归。
4. **恢复/诊断产品化**：2026-12-07 已补两层——`creance doctor` 显示下一次 boot 的 network/control request、实例 provision generation/vsock CID/live boot contract；`creance runtime-mode nat|none` 提供持久恢复/实验入口，env 只作显式 debug override；自动回退仍不会静默发生。仍缺更产品化的向导/按钮式恢复面与 UI 状态呈现。
5. **macOS 等价路线**：vz-native supervisor skeleton 因 Mac 关机未开始。Linux 可先领先，但如果默认语义分裂，状态机、文档和 support 成本都要按平台明说。
6. **老环境迁移**：generation<2 磁盘没有 boot-time sshwire；`runtime-mode` 现在会在设置/查询 sealed 模式时前置显示重建警告，但默认化仍必须把“重建/迁移”作为明确向导步骤，而不是只依赖 CLI 警告或启动失败。

建议门禁：先完成 1，再补 2 的长时/大流量证据，并把 4 写成用户可理解的恢复面；之后可以讨论 **Linux QEMU 新环境默认 no-NIC**，老环境和 macOS 继续 NAT 兼容。是否接受平台领先策略是业主决策，不应由实现侧静默发生。

## 参考来源

- Apple `VZFileHandleNetworkDeviceAttachment`：<https://developer.apple.com/documentation/virtualization/vzfilehandlenetworkdeviceattachment>
- Apple `VZVirtioSocketDevice`：<https://developer.apple.com/documentation/virtualization/vzvirtiosocketdevice>
- smoltcp README/feature matrix：<https://github.com/smoltcp-rs/smoltcp/blob/main/README.md>
- sing-tun gVisor stack：<https://github.com/SagerNet/sing-tun/blob/dev/stack_gvisor.go>
- mihomo TUN 文档：<https://wiki.metacubex.one/en/config/inbound/tun/>
- Lima/vsock 进程所有权调研参考：<https://github.com/archcorsair/drawbridge/blob/a3b23dfa/docs/transport.md>

## wire-ready 健康证据建模（2026-12-07 设计约束）

N2 实证同时暴露一个产品事实：`gate-open` 成功只代表授权窗口和 daemon 启动，不代表 wire 材料已经落到 guest。现阶段 daemon 会异步推送 `~/.creance-wire` 并用 state dir 内 `.wire-synced` 记录，因此短暂窗口内 UI 会看到“核心运行 + 闸门开”，但 guest 实际还没有可用 wire。下一轮不能把这段竞态隐藏掉，必须把状态说实。

设计约束：

1. **wire truth 归 gate daemon**。CLI/serve 不应靠猜 `.wire-synced` 文件直接宣称 ready：marker 只证明某次材料推送成功，不证明 transport 仍活着，也不证明它匹配当前 endpoint。
2. 状态至少分 `off/syncing/ready/degraded/unknown`：
   - `off`：gate closed 或 daemon 不存在；
   - `syncing`：gate 非 closed，但材料尚未确认落到 guest；
   - `ready`：材料匹配当前 endpoint，且当前 transport（ssh -R 或 vsock bridge）有存活证据；
   - `degraded`：材料匹配但 transport 证据缺失/冲突，或 endpoint revision 漂移；
   - `unknown`：legacy record/状态损坏，不能推断。
3. `ready` 不能只用“端口能 connect”判断：宿主 loopback connect 证明的是托管核心入口，不证明 guest 侧通路。ssh -R 形态至少要核对 owned tunnel pid/start-token；vsock 形态要由 daemon 记录 bridge active/error。
4. wire-ready 是健康/展示状态，不是新授权维度；它不得放宽 gate-open 授权，也不得让 UI 把 `syncing` 说成“已可联网”。
5. SSH-over-vsock control + ssh -R wire 的 N2 主线与传统 IP control + ssh -R wire 共用同一状态语义；区别只在 transport evidence，不得分叉产品含义。

实施状态：gate daemon 已同步计算 `off/syncing/ready/degraded/unknown`，`/api/status.gate.wire` 经生成类型暴露，legacy 工作台只展示事实文案。当前 ssh -R 的 ready 证据是材料匹配 + owned tunnel pid/start-token；vsock wire 因生产路径仍禁用，bridge 活跃证据仍是未来强化项。该状态只用于健康展示，不参与授权放宽。2026-12-07 云端真实 QEMU 补验：初始 closed/off；raw check/grant 后立即 open/syncing；约 10 秒材料推送节流后 `.wire-synced` 落地、owned ssh -R pid 存在，状态转 open/ready；`gate-close` 后 tunnel pid/process 消失并回到 closed/off。该补验使用隔离 scratch profile、fake 节点与 dummy loopback core，只验证 wire 状态/transport 证据链，不宣称真实出口可用。随后首轮同步延迟优化复测：grant 后 0.27–1.03s 仍为 open/syncing，1.28s 转 open/ready；close 后 tunnel pid/process 消失。
