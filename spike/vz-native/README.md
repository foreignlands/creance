# vz-native spike

目的：验证 creance 能否在 macOS Apple Silicon 上不经过 Lima，直接由 Rust 驱动
Virtualization.framework 启动 Ubuntu，并由宿主 Rust 进程持有虚拟网卡，把
“唯一出口”从 guest 内 iptables 约束升级为宿主拓扑约束。

**这不是产品代码，不并入主线。** 本目录是独立 Cargo workspace；不要把它加入根
workspace，也不要把这里的实现直接复制进 `crates/`。结论见
`../../docs/SPIKE-2026-12-06-vz-native.md`。

## 目录

- `src/vm.rs`：Virtualization.framework 生命周期、EFI/machine identifier、串口、
  virtio-blk、host-held/NAT 网络、vsock listener/echo。
- `src/netstack.rs`：最小 smoltcp 用户态网络栈；ARP/ICMP、SOCKS5 over TCP、DNS over
  TCP-through-mihomo、逃逸流量计数。
- `src/qcow.rs`：纯 Rust qcow2 顺序读取并转换 raw（spike 用，非通用写入器）。
- `scripts/prepare-assets.sh`：下载并校验 Ubuntu arm64 cloud image，转换 raw。
- `scripts/make-seed.sh`：生成 NoCloud seed 与自动化探针。
- `vz.entitlements`：`com.apple.security.virtualization`。

## 构建与运行

```sh
cargo build
codesign -f -s - --options runtime --timestamp=none \
  --entitlements vz.entitlements target/debug/vz-spike
./scripts/prepare-assets.sh
./scripts/make-seed.sh hostheld work/seed-hostheld.iso
cp -c work/noble-arm64-base.raw work/test.raw
mkdir -p work/vm-test
./target/debug/vz-spike boot \
  --disk work/test.raw \
  --seed work/seed-hostheld.iso \
  --network host-held \
  --work-dir work/vm-test \
  --duration-secs 90 \
  --console-log work/console.log \
  --net-log work/net.log
```

宿主侧测试用 mihomo 必须监听 `127.0.0.1:17896`；本 spike 只验证了 DIRECT 规则的
mihomo 路径，不等于真实订阅节点验证。

每次 `cargo build` 后都要重新 `codesign`；没有 hardened runtime + entitlement 时，
Virtualization.framework 会以“缺少 com.apple.security.virtualization”拒绝配置。

## 已验证的探针语义

cloud-init 会把 `VZSPIKE_*` 行写入 `/dev/hvc0`（宿主 console log）：

- `VZSPIKE_DIRECT_CURL exit=28 http=000`：guest root 清光 iptables 后，直连
  `https://1.1.1.1` 仍超时。
- `VZSPIKE_SOCKS_CURL exit=0 http=200`：显式 SOCKS5 经宿主 netstack/mihomo 可出网。
- `VZSPIKE_DNS_DIRECT exception=TimeoutError`：guest 直接 UDP 53 到外网失败。
- `VZSPIKE_DNS_GATEWAY ok=true`：发往宿主 netstack 的 DNS 可获得应答。
- `VZSPIKE_VSOCK_ECHO ok=true`：guest 可通过 virtio-vsock 与宿主 echo 往返。

## 硬边界

- netstack 是 spike 级最小实现，不是生产透明代理；TCP 可靠性、UDP/ICMP、并发和
  backpressure 都不能直接上产品。
- 只验证 arm64 Ubuntu cloud image + EFI；没有验证 x86_64 或非 Ubuntu。
- DMI 仍暴露 `Apple Inc.` / `Apple Virtualization Generic Platform`，反指纹问题
  不因绕开 Lima 自动消失。
