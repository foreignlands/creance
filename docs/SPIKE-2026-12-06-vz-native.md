# SPIKE：vz-native 可行性判定（2026-12-06)

对应任务书：`docs/BRIEF-2026-12-02-vz-native.md`  
代码位置：`spike/vz-native/`（独立 worktree / 独立 Cargo workspace）  
测试机：Mac15,8，Apple M3 Max，64GB，macOS 27.2.1 (26B131)，arm64  
状态：**不推送、不合并、不进入主线 workspace**

## 一句话判定

**可行，但价值主要不是“启动性能碾压 Lima”，而是网络拓扑所有权。**

实测证明：宿主 Rust 进程可以直接驱动 Virtualization.framework 启动 Ubuntu，并持有
虚拟网卡另一端；guest 即使 root 清光 iptables，也没有任何宿主网络命名空间可逃逸。
真正需要产品化投资的是 host-held netstack 的透明 TCP/UDP 代理能力，而不是 VM 启动本身。

## 验收矩阵

| 项 | 结果 | 证据 / 说明 |
|---|---:|---|
| V1 直接起 Ubuntu | ✅ 通过 | EFI + raw virtio-blk + 串口，Ubuntu 24.04.5 arm64 可启动并登录 |
| V2 host-held 网卡硬指标 | ✅ 通过（spike 语义） | 清 iptables 后直连 curl/DNS 均失败；经宿主 netstack/mihomo 成功 |
| V3 vsock | ✅ 通过 | guest 连接宿主端口 1024，echo `ok=true bytes=16` |
| V4 machine identity | ✅ 通过（有边界） | 持久 `machine-id.bin` 使 DMI product UUID 重启不变；`/etc/machine-id` 是磁盘内身份，二者不能混同 |
| V5 并排测量 | ✅ 完成 | 冷启动接近 Lima；宿主 RSS、二进制和依赖面显著更小 |
| 生产替代 Lima | ⚠️ 条件性可行 | 需先产品化透明 netstack、生命周期、镜像/seed/实例管理 |

## 关键实测证据

### V1：启动与 shell

- Virtualization.framework `startWithCompletionHandler` 返回延迟多次为 **110–121ms**。
- 这不是完整 shell ready 时间；完整 Linux userspace/cloud-init/serial getty 仍是秒级。
- 同一已初始化磁盘，串口 autologin shell 出现时间三次采样：
  **9.798s / 10.201s / 9.892s**（均值约 9.96s）。

### V2：host-held 网络硬指标

自动化 cloud-init 探针在 guest 内执行 `iptables -F && iptables -X` 后输出：

```text
VZSPIKE_IPTABLES_FLUSHED rc=0
VZSPIKE_DIRECT_CURL exit=28 http=000
VZSPIKE_SOCKS_CURL exit=0 http=200
VZSPIKE_DNS_DIRECT exception=TimeoutError
VZSPIKE_DNS_GATEWAY ok=true bytes=61
```

含义：

1. `https://1.1.1.1` 直连超时：guest 没有默认 NAT 后路。
2. 直接 UDP DNS 到 `8.8.8.8` 超时：DNS 也没有裸出口。
3. 显式 SOCKS5 到宿主 netstack 后再经宿主 mihomo，HTTPS 返回 200。
4. 发往宿主 netstack 的 DNS 查询可应答；宿主端把 DNS-over-TCP 经 mihomo 发出。

**拓扑结论**：这不是“guest 内规则配置正确所以没漏”，而是宿主根本没给 guest 一张
通向真实网络的网卡。guest root 改 iptables/nftables 不会改变这个事实。

**诚实边界**：spike netstack 只实现 SOCKS-aware TCP 正路径和最小 DNS 正路径；它不是
透明代理。因此“不会漏”已经成立，但“所有普通工具零感知可用”尚未成立。后者是产品化
工作量核心。

### V3：vsock

宿主日志：

```text
VZSPIKE_VSOCK_LISTENING port=1024
VZSPIKE_VSOCK_ACCEPTED fd=9
VZSPIKE_VSOCK_ECHOED bytes=16
```

guest 探针：

```text
VZSPIKE_VSOCK_ECHO ok=true bytes=16
```

这意味着 macOS 上可用 virtio-vsock 做宿主↔guest 控制/证据通道，不再只能依赖
`ssh -R` 或 ssh 控制连接。是否替换数据面要另行做性能/可靠性测试；本 spike 只证明
通道存在且可双向传字节。

### V4：machine identity

宿主侧 `work/vm-*/machine-id.bin` 成功持久化，内容为 plist UUID。首次启动 guest DMI：

```text
VZSPIKE_DMI_UUID e100eecc-5451-be44-bf8a-5a58dfa4dc72
VZSPIKE_DMI_PRODUCT Apple Virtualization Generic Platform
VZSPIKE_DMI_VENDOR Apple Inc.
```

同一 workdir 同一磁盘重启后：

```text
/etc/machine-id = 5ff66254c3904a858bf71e4c0558cc4b
product_uuid    = e100eecc-5451-be44-bf8a-5a58dfa4dc72
MAC             = 02:76:73:70:69:6b
```

结论：

- `VZGenericMachineIdentifier` 可持久化并稳定映射到 SMBIOS/DMI product UUID。
- `/etc/machine-id` 是 Linux 磁盘内身份；fresh clone 会重新生成，不能拿它误判
  VZ machine identifier 失效。
- MAC 由配置固定，重启不变。
- **指纹风险**：DMI vendor/product 明确暴露 Apple 虚拟化。绕开 Lima 并不会自动解决
  反指纹；creance 的设备画像仍需单独设计。

## V5：与 Lima 并排测量

对照 Lima 使用完全隔离的 `LIMA_HOME=/tmp/vzspike-lima-home` 临时实例，已删除；
未碰既有 `~/.creance` 或既有 Lima 实例。两边均为 2 CPU / 2GiB / Ubuntu arm64。

| 指标 | vz-native spike | Lima 2.3.0 (vz driver) | 备注 |
|---|---:|---:|---|
| framework/start 调用返回 | 0.110–0.121s | 不直接暴露 | vz-native 只到 VM start accepted |
| provision 后冷启动到可用 shell/READY | 约 9.96s | 10.814s | 非严格同终点；vz 是 serial autologin，Lima READY 含 SSH/systemd/boot scripts |
| 空闲宿主 RSS | ~27.3 MiB | hostagent ~132.7 MiB + ssh mux ~2.1 MiB | 同机相对信号；RSS 不等于完整 VM 内存成本 |
| 二进制/安装面 | release 2.4 MiB；debug 11.9 MiB | Homebrew Cellar 108 MiB | Lima 含模板/guest agent/nerdctl 等完整生态 |
| 依赖数 | cargo tree 去重 75 个 crate | 未逐一统计 Go 模块 | 两者口径不可直接等价 |
| unsafe | 81 个 `unsafe {}` 块，76 个在 `vm.rs` | 不适用 | 大部分来自 objc2 FFI 调用 |
| spike 代码量 | Rust 1415 行 + shell 153 行 | 不适用 | 不含生成绑定和依赖源码 |

性能判断：

- **冷启动不是决定性差异**。两者都使用 Virtualization.framework 时，Linux userspace
  与 cloud-init/ssh/systemd 才是主要时间。
- **宿主资源占用和依赖面差异明显**。vz-native spike 是一个 2.4MiB release 二进制，
  没有 Lima hostagent/gvproxy/controlmaster/模板/provisioner 这一整套常驻抽象。
- **架构收益大于跑分收益**：宿主直接持有帧设备，网络失败语义、证据链和最小依赖
  都可由 creance 自己定义。

## Lima 对照中观察到的 AI/工程摩擦

隔离 Lima 实例首次启动从 23:50:32 到 23:55:04，约 **4 分 32 秒**，其中大量时间花在
containerd/guest agent/boot scripts 等通用 provision 步骤。重启后 READY 为 10.8s。
日志还显示：

- hostagent 自动重写 `http_proxy`/`https_proxy` 为 guest 可见地址；
- gvproxy、DNS、UDP/TCP port forward、SSH ControlMaster、guest agent 多层同时存在；
- 默认能力面广，但行为面也大，排障需要理解 Lima 模板、hostagent、gvproxy、guest agent
  与 cloud-init 的交互。

这些不是 Lima 的“错误”，而是通用开发环境产品的合理设计；只是 creance 的目标是
强约束 agent 工作台，不需要也不想要这么大的隐式行为面。

## vz-native 自身摩擦清单

1. **签名/entitlement 是硬门槛**：本地 debug binary 也必须 hardened runtime +
   `com.apple.security.virtualization`，否则配置校验失败。
2. **objc2 生命周期心智成本高**：VZ 对象需要 main dispatch queue、Retained 对象、
   delegate、completion handler 精确保活；这解释了 `vm.rs` 中 76 个 unsafe 块。
3. **qcow2 不支持**：`VZDiskImageStorageDeviceAttachment` 只接受 raw；spike 用
   `qcow2-core` 做顺序转换，绕开了 qemu-img 依赖。
4. **串口自动化脆弱**：手工 sleep/expect 很容易撞 login/getty 时序；最终可靠方案是
   cloud-init 把探针写到 `/dev/hvc0` 并配置 serial autologin。
5. **MTU 口径容易错**：VZ 的 MTU 是 IP 层 1500；smoltcp Ethernet device 的
   `max_transmission_unit` 要包含 14 字节 Ethernet header，即 1514。
6. **SOCKS 解析要处理粘包**：connect response 后 TLS ClientHello 可能与 SOCKS 请求
   同包到达；不转发剩余 handshake 会造成 HTTPS timeout。已修。
7. **VZ 网络帧是 Ethernet frame**：Unix datagram socketpair 每个 datagram 一帧，
   没有 QEMU socket 的 length prefix。

## 对 creance 的路线建议

### 建议采纳的方向

1. **把 vz-native 作为 macOS 中长期 runtime 方向推进**，但不要直接替换 Lima。
2. 先抽象出 `VmRuntime` trait：现有 Lima runtime 与 vz-native runtime 并存，用同一
   acceptance suite 对比。
3. macOS 的 vz-native 第一版只做 creance 需要的窄功能：
   - raw cloud image + cloud-init seed；
   - serial evidence channel；
   - host-held Ethernet endpoint；
   - virtio-vsock control/evidence channel；
   - stable machine identifier/persona profile。
4. **网络产品化是主工程**：在宿主 netstack 实现透明 TCP/UDP 转发到 mihomo，而不是
   要求 guest 工具显式 SOCKS。建议评估成熟 Rust 用户态网络/代理组件，spike 的
   smoltcp 代码只作为协议验证，不直接进生产。
5. 保留 ssh/serial 作为调试通道，但把机器证据、健康检查、实验探针迁到 vsock。

### 不建议的方向

- 不建议为了启动 1 秒级差异重造整个 runtime；实测 cold boot 差距不是数量级。
- 不建议把 spike netstack 直接并入 `crates/`；它目前只证明拓扑，不具备生产透明代理
  的可靠性、并发、UDP、backpressure 和错误恢复语义。
- 不建议把反指纹目标寄托在“绕开 Lima”上；Apple Virtualization Generic Platform
  仍然高度可识别。

## 最终判词

**vz-native 路线可行，且符合 creance 的长期架构方向。** 它最大的收益是把网络所有权
从外部 VM 管线路由器收回宿主 Rust 进程，使 fail-closed 从配置正确性升级为拓扑事实；
其次是 2.4MiB 级单二进制、低 RSS、无 Lima/gvproxy/controlmaster 隐式行为面。

但 Lima 仍是有价值的过渡 runtime：它已经解决了大量生命周期、provision、ssh、
cloud-init 和跨版本边缘问题。正确路线不是“马上删掉 Lima”，而是并行实现一个窄而硬的
vz-native runtime，用真实验收套件逐步替换。
