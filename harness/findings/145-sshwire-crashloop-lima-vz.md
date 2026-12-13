# FINDING-145: creance-sshwire.service 在 Lima/vz 客体上崩溃循环（10 分钟 199 次重启）——「Inert until a host connects」的设计前提被现场证伪

- **编号**: 145
- **严重度**: S5
- **攻击面**: B4（供给 gen2/3）/ D 面（单元条件设计）
- **发现时间**: 2026-12-13T10:15Z（主会话走查实测；r4-night 复核立案）
- **发现者会话**: j1 首启验证（实机）+ r4-night（立案）
- **状态**: 新发现

## 复现（必须）

Lima/vz 客体（Ubuntu 24.04）内：

```sh
systemctl status creance-sshwire.service   # 或 systemctl show -p NRestarts
cat /sys/class/... /dev/vsock              # ls -l /dev/vsock
```

- **期望**: provision.rs:261-266 注释的设计——「Inert until a host connects … ssh -R/IP
  remains the default until end-to-end vsock health evidence exists」——单元在 Lima/vz 上
  应当惰性（不工作也不扰民）。
- **实际**（`/tmp/creance-j1-1213/evidence/guest-reboot-no-network.txt` 节录）：

  ```
  ### creance-sshwire.service on Lima/vz (no vsock)
  enabled
  Result=success NRestarts=199 ExecMainStatus=0
  /dev/vsock        # ← 存在！
  ```

  `/dev/vsock` 在 Lima/vz 客体**存在**（lima vz 直通 vsock 设备），`ConditionPathExists=
  /dev/vsock`（provision.rs:270）放行；`systemctl enable`（:285）无条件执行；
  `socat VSOCK-LISTEN:2222` 在该环境起不来 → `Restart=always`+`RestartSec=3` →
  10 分钟 199 次重启（≈每 3s 一轮，与 RestartSec 吻合）。

## 根因猜测

单元条件只检查「设备节点存在」，不检查「vsock LISTEN 在此 guest 内可用」；而 enable
是无条件的（:285）。core.rs:126-131（gate 侧 hw_cid=0 的注释「macOS/Lima 没有 vhost-vsock」）
只对**宿主侧**成立——客体侧的 /dev/vsock 由 Lima vz 提供，两侧行为不一致正是缝隙。
后果是持续的进程churn + journal 噪音（每 3s 一条失败），无 containment 影响（该单元只是
无人连接的控制面前向器；`User={username}`+`NoNewPrivileges` 限制了它自身的权限面）。

## 未验证想法

- QEMU 后端的客体里 socat 是否可用（那边才是该单元的目标场景）——未验证。
- socat 失败的具体 errno（guest 内核缺 vmw_vsock_vmci/virtio 传输？CID 0？）——未抓取。

## 建议修复方向（供第二天的人参考，非结论）

- enable 条件化：脚本里 `if [ -e /dev/vsock ] && socat -u OPEN:/dev/null VSOCK-CONNECT:2:0 2>/dev/null; then enable; fi` 之类的活性探测后再 enable；
- 或 unit 内加 `StartLimitIntervalSec/Burst` 防抖 + `ExecStartPre` 探测，失败即
  `RemainAfterExit` 静默退出，别用 Restart=always 硬循环。

## 证据

- `/tmp/creance-j1-1213/evidence/guest-reboot-no-network.txt`（NRestarts=199 + /dev/vsock 存在）
- `crates/creance-vm/src/provision.rs:261-285`（设计注释 vs 无条件 enable）
