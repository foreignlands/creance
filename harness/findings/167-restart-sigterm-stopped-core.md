# FINDING-167: noroute 修复的 SIGTERM 治不了「停住的核心」——修复动作对它要治的病症（wedge/freeze）不对症，SIGSTOP/cgroup freezer 场景必然走到收闸

- **编号**: 167
- **严重度**: S4（自愈有效性；fail-closed 方向不受影响）
- **攻击面**: C3（gate 看门狗/探针，F-159/F-160 修复面）
- **发现时间**: 2026-12-15（夜审 r9，静态 + 主会话实机日志）
- **发现者会话**: r9 夜审
- **状态**: 待修复

## 复现（必须）

代码（f1da8a1）：`RESTART_SCRIPT`（probe.rs:161-164）

```sh
pkill -x -u "$(id -u)" creance-egress 2>/dev/null; exit 0
```

`pkill` 不带信号名 = SIGTERM。任务书环境事实（本机实测过的行为）：
**在客体 Linux 上，收到 SIGSTOP 的进程不投递 SIGTERM，直到 SIGCONT**。
于是：

1. 客体核心被停住（会话用户 `kill -STOP`、job control、cgroup freezer、
   或任何表现为 T 状态的 wedge）→ 探针连续两次 noroute → 修复发射；
2. SIGTERM 处于未决态，核心 T 状态不变，`Restart=always` 不触发
   （进程活着）→ 修复无效；
3. 修复间距 20s、预算 3 次 → ~60-90s 内烧完 → give_up 收闸。

实机佐证（主会话，`wire-break-n9b.log` freezecore 段）：核心
`core_state=Tsl` 期间 `wire_heal_restart` 计数 1→2 而核心 pid 不变；
`+62s continued the core` 后核心才带未决 SIGTERM 死亡、systemd 换新
pid（15651→24155）。`wire-break-n9b-stall.log` 同型：STOP 期间
restart 计数不变、SIGCONT 后立刻换进程。

- **期望**: noroute 修复要能治「核心卡死」——这正是它存在的理由
  （F-160 的触发场景、模块注释 probe.rs:17-26 自己写的设计目标）。
- **实际**: 对「hung 但活着」（mihomo 死循环等）SIGTERM 或许可治；
  对「STOPPED」结构性无效——修复只在故障恰好自己消失时才间接生效。

## 根因猜测

RESTART_SCRIPT 沿用了 F-144 时代的 `pkill` 默认信号；当时修复要治的是
「boot replay 清掉路由，核心需要重建规则」（活着但规则错），SIGTERM 足够。
F-159/160 把修复的职责扩到「核心卡死」后，信号选择没有跟着升级。

## 未验证想法

- mihomo/creance-egress 真实卡死形态里 STOPPED 占比多少——未实测
  （无闸）；若所有真实 wedge 都是「活着不响应」，本条的实际影响小，
  但任务书已把「一个收到信号也不退的核心」列为可在客体造出的形态。
- SIGKILL 直接杀是否丢 mihomo 的状态文件导致下一轮起不来——未验证
  （ReloadBehaviour 未见文档）。

## 建议修复方向（供第二天的人参考，非结论）

- `pkill -KILL -x -u "$(id -u)" creance-egress`——SIGKILL 对 STOPPED
  进程有效。既有钉不拦这个改动：
  `guest_scripts_stay_inside_the_session_users_privileges`（probe.rs:818-826）
  钉的是 `pkill -x -u "$(id -u)" creance-egress` 子串与 `pkill` 次数，
  加 `-KILL` 后两者仍成立。
- 或者 `pkill -TERM` 后跟 `sleep 2; pkill -KILL` 的两段式（保留 flush
  机会），注意钉测试要同步改。
