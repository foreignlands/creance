// 桌面串流查看器（STRICT-REVIEW §5.3 第二层）：noVNC 资产宿主内嵌，
// 浏览器 WebSocket → serve 的 Rust 桥 → ssh -W → guest Xvnc:5900。
// guest 不再有 websockify/Python 面。
import RFB from '@novnc/novnc/lib/rfb.js';
import './desktop.css';

function token(): string {
  return document.querySelector('meta[name="creance-token"]')?.getAttribute('content') ?? '';
}

const statusEl = document.getElementById('desktop-status')!;
const screenEl = document.getElementById('desktop-screen')!;

const proto = location.protocol === 'https:' ? 'wss' : 'ws';
const url = `${proto}://${location.host}/api/desktop-ws?token=${encodeURIComponent(token())}`;

const rfb = new RFB(screenEl, url, {});
rfb.scaleViewport = true;
rfb.resizeSession = false;
rfb.addEventListener('connect', () => {
  statusEl.textContent = '已连接';
});
rfb.addEventListener('disconnect', (e: Event) => {
  const detail = (e as CustomEvent).detail;
  statusEl.textContent = detail?.clean ? '已断开' : '连接中断——桌面未在运行？';
});
rfb.addEventListener('securityfailure', (e: Event) => {
  statusEl.textContent = `安全协商失败：${(e as CustomEvent).detail?.reason ?? '未知'}`;
});
