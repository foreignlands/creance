# FINDING-130: Tauri 壳存在但没有有效 IPC 边界设计：窗口是 remote external URL，三个自定义命令实际不可调用；CSP 配置不作用于 serve 页面，且无单实例/退出清理契约

- **编号**: 130
- **严重度**: S4（正确性/安全边界混乱；当前主要表现为死代码与错误安全感）
- **攻击面**: A11（本轮新增：Tauri 桌面壳）
- **发现时间**: 2026-11-29T16:10:00Z
- **发现者会话**: night-audit-2026-11-29/T5
- **状态**: 待修复

## 复现（必须）

```sh
nl -ba app/src/main.rs | sed -n '80,165p'
cat app/tauri.conf.json
# 结论所依赖的 Tauri 2.12.7 行为已摘录在下方正文；依赖源码在 cargo registry
```

`cargo check --manifest-path app/Cargo.toml` 在 `/tmp` 副本通过。生成物 `capabilities.json` 为 `{}`；Tauri 2.12.7 的 `on_message` 对 non-local origin 强制 ACL，`resolve_access` 为空即拒绝。主窗口用 `WebviewUrl::External(http://127.0.0.1:<random>)`，不是 `tauri://localhost` 也不是 frontendDist local URL，因此 `creance_up/creance_stop/proxy_start` 对这条页面实际不可调用；UI 源码也没有任何 `invoke()` 使用。

- **期望**: 桌面壳要么明确不用 Tauri IPC（删除命令与误导性配置），要么把工作台作为受控本地上下文并用 capability 精确授权；CSP/单实例/退出语义应与实际一致。
- **实际**: 三个命令是注册但不可达的 dead IPC；`tauri.conf.json` 的 CSP 不会被嵌入 HTTP serve 响应（实测 serve 无 CSP 头）；无 single-instance 插件或锁，重复启动会各自起 serve 并操作同一 profile；托盘 quit 直接 `app.exit(0)`，只结束进程内 serve，不停止已启动的托管核心/guest/desktop ssh 资源。

## 根因猜测

壳把 Tauri 当窗口容器，同时把真正 UI 放在随机端口 external origin；没有意识到 Tauri ACL 将 external origin 当 remote content。托盘生命周期没有区分“退出控制台”与“停止代理服务”。

## 未验证想法

未运行 GUI 实测托盘菜单；结论来自源码、编译生成 ACL 与 Tauri 运行时代码。Linux/Android iframe 与 IPC 注入差异未实机验证。

## 建议修复方向（供第二天的人参考，非结论）

最简：删除 dead IPC 和无效 CSP 或转为文档化无 IPC 壳。若要启用 IPC：不要用 external serve origin 作为主信任上下文；改为本地 asset/protocol 或显式 remote capability 最小授权，并考虑 iframe/remote 内容不可区分问题。加单实例锁；quit 前明确询问/执行 stop_core、desktop close、清理 ssh 转发，或文档化“退出 UI 不停止代理”。
