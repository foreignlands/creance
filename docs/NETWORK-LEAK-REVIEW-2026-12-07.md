# 网络泄露与路径指纹防御评审（2026-12-07）

范围：业主提出的 ISP、DNS 泄露、WebRTC 泄露、RTT/TCPing 不对等、计算机网络/BGP 路由指纹。结论只分级为 **可防御 / 可缓解 / 不可完整防御**，不承诺“免检测”。

## 总结

| 风险面 | 判定 | creance 现状/路线 |
|---|---|---|
| DNS 泄露 | **可防御** | guest TUN + fake-ip 方向正确；host-held netstack 会把它升级为拓扑约束 |
| WebRTC 泄露 | **可防御到可缓解** | 浏览器在 guest 内天然隔离宿主 LAN；仍需 Chromium policy + UDP 策略 + 探针 |
| ISP/ASN/BGP 暴露 | **不可伪装，只能选路和如实评分** | 机房 ASN 无法变成住宅 ISP；应做节点质量评分而非造假 |
| RTT/TCPing/跨层时延不对等 | **不可完整防御** | SOCKS/HTTP 代理天然有跨层断点；低级 VPN/TUN 可缓解但不能消灭 |
| TCP/UDP/QUIC 旁路 | **可防御** | host-held endpoint 或 guest TUN fail-closed 都能收口；UDP 必须有明确策略 |

## 1. DNS 泄露：可防御，而且我们已有正确方向

公开资料一致指出：透明代理下 `redir-host` 会真实解析域名并把真实 IP 返回给应用，结构上更容易产生 DNS 泄露；`fake-ip` 返回保留段合成地址，让代理解析连接时重新获得域名上下文。mihomo 官方文档也明确 `enhanced-mode` 可取 `fake-ip` / `redir-host`（默认 redir-host）。来源：

- mihomo DNS 配置文档：<https://wiki.metacubex.one/en/config/dns/>
- redir-host/fake-ip 结构差异说明：<https://blog.l3zc.com/en/2026/05/dns-leak-misunderstanding/>
- TUN/fake-ip 工作方式说明：<https://clashadmin.com/en/blog/articles/clash-tun-fake-ip-dns-configuration-2026.html>

creance 当前 provision 已在 guest 内使用 mihomo TUN、`enhanced-mode: fake-ip`、`198.18.0.1/16` 和 DNS hijack，并修过 systemd-resolved 旁路问题。这是正确路线。

仍需补强：

1. **把 DNS 泄露探针从“系统 resolver”扩展到“应用硬编码 resolver”**：直接 UDP 53、TCP 53、DoT 853、常见 DoH IP 都应作为 guest 探针。
2. **不要把“能解析”误判为“没泄露”**：应同时验证解析路径和最终出口证据。
3. **vz-native 的最强解是 wire-only/no-NIC**：runtime 正常运行态不提供上游 NIC，硬编码 DNS 根本没有出宿主的路径；host-held endpoint/netstack 是次强的备选，不再默认第一主线。
4. 浏览器 Secure DNS/DoH 可能绕过系统 resolver，但只要底层全部 fail-closed 经 TUN/host-held endpoint，它不会绕到宿主真实出口；它仍可能向 DoH 服务商暴露查询内容，应有策略决定允许或拒绝。

## 2. WebRTC 泄露：浏览器在 guest 内已经消掉宿主 LAN 面，但仍要主动收口

WebRTC ICE 会收集 host/srflx 等 candidate；srflx 是 STUN 服务器看到的公网地址。uBlock 文档提醒：mDNS 隐藏的是局域网地址，不等于隐藏公网 IP。来源：

- uBlock WebRTC 说明：<https://github.com/gorhill/uBlock/wiki/Prevent-WebRTC-from-leaking-local-IP-address>
- Chrome Enterprise `WebRtcIPHandling`：<https://chromeenterprise.google/policies/web-rtc-ip-handling/>

creance 的结构性优势：浏览器跑在 guest 内，WebRTC host candidate 最多看到 guest 私网接口，看不到宿主 LAN、宿主 VPN 接口或宿主真实内网拓扑。

但仍有两种风险：

1. srflx candidate 可能暴露代理出口之外的直连公网地址（如果 UDP/STUN 存在旁路）；
2. guest 私网地址/虚拟网卡名本身成为环境指纹。

建议：

- 对 guest 内 Chromium/Chrome 设置 `WebRtcIPHandling=disable_non_proxied_udp`。官方语义：UDP 只在配置的代理支持 UDP 时使用，否则退到 TCP。
- 保持 mDNS 隐藏 local IP；不要开启 `WebRtcLocalIpsAllowedUrls` 例外。
- 明确 UDP 策略：要么代理链路支持 UDP 并全程经出口，要么 fail-closed。不能出现“TCP 走代理、UDP/STUN 直连”。
- 增加一个 ICE 探针页/探针脚本，作为 escape-test 的浏览器面证据。

## 3. ISP/ASN/BGP：不可伪造，只能选路、评分、告知

服务端识别代理最常见、最高信号的被动特征就是 ASN/前缀归属。住宅用户通常来自 Comcast/Deutsche Telekom/ISP ASN，代理和 VPN 常来自 DigitalOcean/M247/Datacamp/AWS 等托管 ASN。公开资料：

- proxy detection 的 datacenter IP/ASN 说明：<https://incolumitas.com/2021/10/16/7-different-ways-to-detect-proxies/>
- VPN 检测系统的 ASN/BGP 分类：<https://ipasis.com/blog/building-vpn-detection-system-saas>
- 代理地理位置测量研究：<https://www.contrib.andrew.cmu.edu/~nicolasc/publications/Weinberg-IMC18.pdf>

结论很硬：

- 如果订阅节点在机房，**没有任何本地容器技术能把它的 ASN 伪装成住宅 ISP**。
- BGP 路由、prefix owner、peering、traceroute 都不是客户端可伪造属性。
- 防御方式不是“洗白”，而是**节点选择与风险透明化**：显示 ASN 类型、机房/住宅/移动、IP 风险分、出口实际地理位置与宣称地理位置是否一致。

可做：

1. egress evidence 增加 ASN/ORG/Prefix 字段（ipinfo/RIPEstat/Team Cymru 等，需 pin 数据源）。
2. 节点库按 ASN 类型评分：住宅/移动/机房/教育/政府/未知。
3. 对“宣称国家”和“测量/路由推断国家”做一致性提示；差异只作为风险，不自动断言欺诈。
4. 不做 BGP 伪装、不购买“洗 IP”黑产能力。

## 4. RTT / TCPing / 跨层时延不对等：不可完整防御

CalcuLatency（USENIX Security 24）指出：代理会让应用层 RTT、传输层 RTT、网络层 RTT 出现非平凡差异；即使 ICMP 不响应，也可用 TCP/0trace 等估计网络层路径。来源：

- <https://www.usenix.org/system/files/usenixsecurity24-ramesh.pdf>
- Bitcoin P2P proxy 测量中 TCPing/ICMP latency 差值方法：<https://doi.org/10.1145/3427796.3427840>

对 creance 的含义：

- 使用 SOCKS/HTTP 节点时，目标服务器看到的 TCP 终点是代理出口；应用数据还要额外走 client→proxy。跨层 RTT 差是结构性的。
- TUN/WireGuard/OpenVPN 这类低层链路能减少一部分应用层/传输层不连续，但仍然不能改变“服务器看到的是出口 IP，用户实际在出口之后”的物理事实。
- 选择离用户近、稳定低抖动节点可以降低异常程度，但这不是隐身。

因此这项应列为 **不可完整防御**。可做缓解：

1. 节点测量增加 TCP connect RTT、TLS first byte RTT、应用层 RTT 三档，帮助选择低差异节点；
2. 不把 RTT 伪装成别的值，不注入假延迟或假应答；
3. 在 UI 中用“可检测风险”而非“安全/不安全”二元表达。

## 5. 对 vz-native / VmRuntime 的直接约束

vz-native spike 已证明 host-held endpoint 可行。结合本评审，VmRuntime 的网络接口必须把以下能力列为第一阶段验收：

- 首选形态是 runtime 正常运行态无上游 NIC；若未来保留 NIC，则 guest 所有 IP/UDP/TCP 流量只到宿主 runtime endpoint，且无默认 NAT 后路。
- runtime 对硬编码 DNS、WebRTC UDP、QUIC UDP 有显式策略：代理、拒绝或计数，不允许静默直连。
- escape-test 必须包含 direct TCP/UDP/DNS/ICMP + browser ICE 证据。
- egress evidence 必须记录 ASN/ORG/country，并把“ASN 类型不可伪装”写入 UI 文案。

## 最终判断

这些风险不是否定 creance 路线的理由，反而证明路线正确：**应用层代理工具和浏览器设置无法系统解决这些问题，只有 runtime/拓扑/证据链一体化才能收口。** 但必须诚实：DNS/WebRTC/UDP 旁路可以防；ASN/BGP/跨层 RTT 不能洗白，只能选路、测量、呈现。
