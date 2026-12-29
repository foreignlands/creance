import './theme';
import './desktop.css';
import { displaySession, type DisplayScale } from './display/session';

function token(): string {
  return document.querySelector('meta[name="creance-token"]')?.getAttribute('content') ?? '';
}

const statusEl = document.getElementById('desktop-status')!;
const screenEl = document.getElementById('desktop-screen')!;

const proto = location.protocol === 'https:' ? 'wss' : 'ws';
// Keep the original target even after the page has been backgrounded.
const instance = new URLSearchParams(location.hash.slice(1)).get('instance');
const url = `${proto}://${location.host}/api/desktop-ws?token=${encodeURIComponent(token())}&instance=${encodeURIComponent(instance ?? '')}`;
const button = (name: string) => document.getElementById('desktop-' + name) as HTMLButtonElement;
const scale = button('scale');
const refresh = button('refresh');
const closeWindow = button('close-window');
const fullscreen = button('fullscreen');
const pause = button('pause');
const reconnect = button('reconnect');
const recovery = document.getElementById('desktop-recovery')!;
const message = document.getElementById('desktop-message')!;

let viewer: ReturnType<typeof displaySession> | undefined;
let scaleMode: DisplayScale = 'shrink';
let left = 0;
let top = 0;

function restorePosition() {
  const viewport = screenEl.firstElementChild;
  if (!viewport || scaleMode !== 'native' || backgrounded()) return;
  viewport.scrollLeft = left;
  viewport.scrollTop = top;
}

let handshake: ReturnType<typeof setTimeout>;
const idleMs = 5000;
let background: { since: number; timer: ReturnType<typeof setTimeout> } | undefined;
let resumeOnVisible = false;

function clearBackground() {
  if (background) clearTimeout(background.timer);
  background = undefined;
}

// Release the viewer only. The shared desktop and its windows belong to the guest.
function detach(status: string, paused = false) {
  clearTimeout(handshake);
  clearBackground();
  resumeOnVisible = false;
  const old = viewer;
  viewer = undefined;
  old?.close();
  statusEl.textContent = status;
  closeWindow.disabled = true;
  scale.disabled = true;
  refresh.disabled = true;
  pause.hidden = true;
  screenEl.hidden = true;
  message.textContent = paused
    ? '已停止接收画面，来宾窗口没有被关闭。'
    : '请检查环境是否运行并已安装显示组件。旧环境可继续使用终端。';
  reconnect.textContent = paused ? '恢复查看' : '重新连接';
  recovery.hidden = false;
}

// CSS hiding a frame does not change its document.visibilityState.
function backgrounded() {
  return document.hidden || window.frameElement?.hasAttribute('hidden');
}

function releaseBackgroundViewer() {
  detach('后台查看已暂停', true);
  resumeOnVisible = true;
}

function visibilityChanged() {
  if (backgrounded()) {
    if (viewer && !background) {
      const timer = setTimeout(() => {
        if (background?.timer === timer && backgrounded()) releaseBackgroundViewer();
      }, idleMs);
      background = { since: Date.now(), timer };
    }
    return;
  }
  if (background) {
    // Suspended WebViews can deliver visibilitychange before an overdue timer.
    if (Date.now() - background.since >= idleMs) releaseBackgroundViewer();
    else {
      clearBackground();
      // A fitted canvas can have been measured at zero width while hidden.
      if (viewer) applyScale();
    }
  }
  if (resumeOnVisible) connect();
}

function applyScale() {
  viewer?.fit(scaleMode);
  restorePosition();
  const shrink = scaleMode === 'shrink';
  scale.textContent = shrink ? '实际大小' : '适应窗口';
  scale.title = shrink ? '画面超出窗口时自动缩小，点击切换到 100% 查看文字' : '当前为 100%，点击查看完整桌面';
}

function connect() {
  if (!instance) {
    statusEl.textContent = '缺少来宾信息，请从工作台重新打开桌面。';
    return;
  }
  if (viewer) return;
  closeWindow.disabled = true;
  resumeOnVisible = false;
  refresh.disabled = true;
  pause.hidden = false;
  recovery.hidden = true;
  screenEl.hidden = false;
  statusEl.textContent = '正在连接…';
  scale.disabled = true;
  let client: ReturnType<typeof displaySession>;
  try {
    client = displaySession(screenEl, url, () => {
      if (client !== viewer) return;
      clearTimeout(handshake);
      restorePosition();
      const viewport = screenEl.firstElementChild;
      viewport?.addEventListener('scroll', () => {
        if (viewer !== client || scaleMode !== 'native' || backgrounded()) return;
        left = viewport.scrollLeft;
        top = viewport.scrollTop;
      });
      scale.disabled = refresh.disabled = closeWindow.disabled = false;
      statusEl.textContent = '已连接';
    }, unsupported => {
      if (client !== viewer) return;
      detach(unsupported ? '当前系统不支持无损视频解码' : '桌面连接中断');
      if (unsupported) {
        message.textContent = '请检查宿主 WebCodecs 和 H.264 4:4:4 解码支持。Ubuntu 可检查 gstreamer1.0-libav。';
      }
    });
  } catch {
    detach('无法建立桌面连接');
    return;
  }
  viewer = client;
  applyScale();
  handshake = setTimeout(() => {
    if (client === viewer) detach('桌面连接超时');
  }, 30_000);
  visibilityChanged();
}

scale.addEventListener('click', () => {
  if (!viewer) return;
  scaleMode = scaleMode === 'shrink' ? 'native' : 'shrink';
  applyScale();
});
refresh.addEventListener('click', () => {
  if (!viewer || refresh.disabled) return;
  detach('正在刷新画面');
  connect();
});
closeWindow.addEventListener('click', () => {
  const current = viewer;
  if (!current || closeWindow.disabled || backgrounded()) return;
  if (!window.confirm('向来宾的当前窗口发送 Alt+F4？请先确认选中了要关闭的窗口，并保存工作。\n\nOpenCode 首次退出时，请在应用内选择 Quit。后台服务可能继续运行。')) return;
  if (viewer === current && !backgrounded()) current.requestWindowClose();
});
fullscreen.hidden = !document.fullscreenEnabled;
fullscreen.addEventListener('click', async () => {
  try {
    if (document.fullscreenElement) await document.exitFullscreen();
    else await document.documentElement.requestFullscreen();
  } catch {
    fullscreen.hidden = true;
  }
});
document.addEventListener('fullscreenchange', () => {
  fullscreen.textContent = document.fullscreenElement ? '退出全屏' : '全屏';
});
pause.addEventListener('click', () => detach('已暂停查看', true));
reconnect.addEventListener('click', connect);
document.addEventListener('visibilitychange', visibilityChanged);
window.addEventListener('creance-pane-change', visibilityChanged);
window.addEventListener('pagehide', () => {
  resumeOnVisible = false;
  if (viewer) detach('已暂停查看', true);
});
connect();
