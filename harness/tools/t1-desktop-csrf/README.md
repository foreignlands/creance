# t1-desktop-csrf

桌面通道 CSRF 复现夹具：guest 侧恶意回环页面经 no-cors fetch、sendBeacon、HTML 表单和 WebSocket 打宿主 `creance serve` 的变更端点；不含真实订阅地址或令牌。
