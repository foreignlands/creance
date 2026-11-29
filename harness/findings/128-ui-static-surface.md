# FINDING-128: 嵌入静态资产裸奔：无 CSP/安全头/缓存策略，生产服务直接暴露 `next.html` 半成品，旧页存在内联事件与内联样式

- **编号**: 128
- **严重度**: S4（安全加固/正确性：扩大 XSS 与调试面后果；loopback 威胁模型下非独立 RCE）
- **攻击面**: A10（本轮新增：serve UI 静态管线）
- **发现时间**: 2026-11-29T16:10:00Z
- **发现者会话**: night-audit-2026-11-29/T4
- **状态**: 待修复

## 复现（必须）

```sh
cat harness/tools/t1-desktop-csrf/evidence.txt  # 内嵌 UI HTTP probes 段
python3 - <<'PY'
import re, pathlib
s=pathlib.Path('ui/dist/index.html').read_text()
print('eventhandler', bool(re.search(r'\son[a-z]+\s*=',s,re.I)), 'inline-style', bool(re.search(r'\sstyle\s*=',s,re.I)))
PY
```

scratch serve 实测：`GET /` 与 `GET /assets/main-B7JdX41V.css` 响应只有 Content-Type/Length/Connection，无 CSP、X-Content-Type-Options、Referrer-Policy、Cache-Control；`GET /next.html` 生产返回 200；`/dev-kit.html`/`design-mock.html` 404；带 query 的 `/index.html?x=1` 因未剥离 query 返回 404；HEAD `/` 走不到 GET 路由返回 JSON 404。

- **期望**: HTML 至少 `nosniff`、 restrictive CSP、明确 cache 策略；未完成的 next/dev 资产不进生产嵌入表；query 不影响静态路径匹配。
- **实际**: 无安全头；`next.html` 及其 module JS 都在 committed `ui/dist` 并被生产 serve；旧 `index.html` 有内联事件处理与 style 属性，若未来加 CSP 需要同时重构。

## 根因猜测

`serve.rs` 手写响应只设 Content-Type/Length；嵌入表机械纳入 `ui/dist` 全量文件，没有生产 allowlist。

## 未验证想法

`/next.html` 是否为有意公开入口未确认；按 0.10 设计文档它仍属替换中半成品。

## 建议修复方向（供第二天的人参考，非结论）

统一安全头 helper；HTML `Cache-Control: no-store`、hash assets 长缓存；静态路由先拆 query 再查表；生产嵌入表显式 allowlist（排除 dev-kit/design-mock/next 直至达标）；逐步移除此页内联事件/样式后再落地 CSP。
