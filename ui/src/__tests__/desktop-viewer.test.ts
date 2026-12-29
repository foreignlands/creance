import { afterEach, expect, it, vi } from 'vitest';
import { readFileSync } from 'node:fs';

class Viewer {
  static attempts: Viewer[] = [];
  mode?: 'shrink' | 'native';
  requestWindowClose = vi.fn();
  close = vi.fn();
  fit(mode: 'shrink' | 'native') { this.mode = mode; }
  constructor(public screen: Element, public url: string, public ready:()=>void, public lost:(codec:boolean)=>void) {
    Viewer.attempts.push(this);
  }
}

vi.mock('../display/session', () => ({
  displaySession: (...args:ConstructorParameters<typeof Viewer>) => new Viewer(...args),
}));

async function mount(hash = '#instance=guest-a') {
  vi.resetModules();
  vi.useFakeTimers();
  Viewer.attempts = [];
  const html = readFileSync(new URL('../../desktop.html', import.meta.url), 'utf8');
  const button = () => Object.assign(new EventTarget(), {
    disabled: false, hidden: false, textContent: '', click(this: EventTarget & { disabled: boolean; hidden: boolean }) {
      if (!this.disabled && !this.hidden) this.dispatchEvent(new Event('click'));
    },
  });
  const nodes = new Map<string, ReturnType<typeof button>>();
  function el(id: string) {
    if (!nodes.has(id)) nodes.set(id, button());
    return nodes.get(id)!;
  }
  const doc = Object.assign(new EventTarget(), {
    hidden: false, getElementById: el,
    querySelector: () => ({ getAttribute: () => 'fixture +/' }),
    fullscreenEnabled: true, fullscreenElement: null,
    documentElement: { dataset: {}, requestFullscreen: vi.fn() }, exitFullscreen: vi.fn(),
  });
  vi.stubGlobal('window', new EventTarget());
  vi.stubGlobal('matchMedia', () => Object.assign(new EventTarget(), {matches:false}));
  vi.stubGlobal('document', doc);
  vi.stubGlobal('location', { protocol: 'https:', host: 'localhost:12345', hash });
  await import('../desktop');
  function control(name: string) {
    expect(html).toContain('id="desktop-' + name + '"');
    return el('desktop-' + name);
  }
  function hidden(hide: boolean) {
    doc.hidden = hide;
    doc.dispatchEvent(new Event('visibilitychange'));
  }
  return { doc, hidden, control, client: Viewer.attempts[0] };
}

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

it('asks before sending the active-window shortcut and never ends the shared desktop', async () => {
  const { client, control, hidden } = await mount();
  const confirm = vi.fn().mockReturnValue(false);
  Object.assign(window, {confirm});
  const close = control('close-window');
  expect(close.disabled).toBe(true);
  client.ready();
  expect(close.disabled).toBe(false);
  close.click();
  expect(confirm).toHaveBeenCalledWith(expect.stringMatching(/Alt\+F4[\s\S]*OpenCode[\s\S]*Quit/));
  expect(client.requestWindowClose).not.toHaveBeenCalled();
  confirm.mockReturnValue(true);
  hidden(true);
  close.click();
  expect(confirm).toHaveBeenCalledOnce();
  hidden(false);
  close.click();
  expect(client.requestWindowClose).toHaveBeenCalledOnce();
  expect(client.close).not.toHaveBeenCalled();
  expect(control('status').textContent).toBe('已连接');
  confirm.mockImplementationOnce(() => { client.lost(false); return true; });
  close.click();
  expect(client.requestWindowClose).toHaveBeenCalledOnce();
  expect(close.disabled).toBe(true);
  control('reconnect').click();
  const next = Viewer.attempts[1];
  expect(close.disabled).toBe(true);
  next.ready();
  control('pause').click();
  expect(close.disabled).toBe(true);
  expect(next.requestWindowClose).not.toHaveBeenCalled();
});

it('starts with the whole guest visible and can switch to native size without reconnecting', async () => {
  const { client, control } = await mount();
  expect(control('scale').disabled).toBe(true);
  client.ready();
  expect(client.url).toBe('wss://localhost:12345/api/desktop-ws?token=fixture%20%2B%2F&instance=guest-a');
  expect(client.mode).toBe('shrink');
  expect(control('scale').textContent).toContain('实际');
  control('scale').click();
  expect(client.mode).toBe('native');
  expect(control('scale').textContent).toContain('适应');
  control('scale').click();
  expect(client.mode).toBe('shrink');
  expect(control('scale').textContent).toContain('实际');
  expect(control('scale').disabled).toBe(false);
  expect(Viewer.attempts).toHaveLength(1);
});

it('allows a single explicit frame retry after loss, preserving scale and ignoring stale events', async () => {
  const { client, control } = await mount();
  client.ready();
  client.lost(false);
  expect(control('status').textContent).toContain('中断');
  expect(control('reconnect').hidden).toBe(false);
  control('reconnect').click();
  control('reconnect').click();
  expect(Viewer.attempts).toHaveLength(2);
  const next = Viewer.attempts[1];
  next.ready();
  control('scale').click();
  client.lost(false);
  expect(control('status').textContent).toBe('已连接');
  control('pause').click();
  expect(next.close).toHaveBeenCalledOnce();
  control('reconnect').click();
  expect(Viewer.attempts[2].mode).toBe('native');
});

it('keeps brief switches warm and restores an idle viewer once, without reopening the app', async () => {
  const { client, control, hidden } = await mount();
  client.ready();
  control('scale').click();
  hidden(true);
  vi.advanceTimersByTime(4999);
  hidden(false);
  vi.advanceTimersByTime(5001);
  expect(client.close).not.toHaveBeenCalled();
  hidden(true);
  vi.advanceTimersByTime(5000);
  expect(client.close).toHaveBeenCalledOnce();
  client.lost(false);
  expect(control('status').textContent).toContain('暂停');
  expect(Viewer.attempts).toHaveLength(1);
  hidden(false);
  hidden(false);
  expect(Viewer.attempts).toHaveLength(2);
  expect(Viewer.attempts[1].mode).toBe('native');
  expect(control('scale').disabled).toBe(true);
  Viewer.attempts[1].lost(false);
  hidden(true);
  vi.advanceTimersByTime(5001);
  hidden(false);
  expect(Viewer.attempts).toHaveLength(2);
});

it('handles a suspended timer before the visibility event cancels it', async () => {
  const {client, hidden} = await mount();
  client.ready();
  hidden(true);
  vi.setSystemTime(Date.now() + 70000);
  hidden(false);
  expect(client.close).toHaveBeenCalledOnce();
  expect(Viewer.attempts).toHaveLength(2);
  Viewer.attempts[1].ready();
  vi.advanceTimersByTime(30000);
  expect(Viewer.attempts[1].close).not.toHaveBeenCalled();
});

it('never auto-opens after an explicit pause, a page exit or codec failure', async () => {
  const {client, hidden, control} = await mount();
  client.ready();
  control('pause').click();
  hidden(true);
  vi.advanceTimersByTime(6000);
  hidden(false);
  expect(Viewer.attempts).toHaveLength(1);
  control('reconnect').click();
  Viewer.attempts[1].ready();
  hidden(true);
  vi.advanceTimersByTime(6000);
  window.dispatchEvent(new Event('pagehide'));
  hidden(false);
  expect(Viewer.attempts).toHaveLength(2);
  control('reconnect').click();
  hidden(true);
  Viewer.attempts[2].lost(true);
  vi.advanceTimersByTime(6000);
  hidden(false);
  expect(Viewer.attempts).toHaveLength(3);
});

it('refreshes just the viewer on request, never duplicates a pending connection', async () => {
  const {client, control} = await mount();
  const refresh = control('refresh');
  refresh.click();
  expect(Viewer.attempts).toHaveLength(1);
  client.ready();
  refresh.click();
  refresh.click();
  expect(client.close).toHaveBeenCalledOnce();
  expect(Viewer.attempts).toHaveLength(2);
  client.lost(false);
  Viewer.attempts[1].ready();
  expect(control('status').textContent).toBe('已连接');
});

it('ends a hung handshake and never echoes a remote failure or auto-retries', async () => {
  const { client, control } = await mount();
  vi.advanceTimersByTime(30_000);
  expect(client.close).toHaveBeenCalledOnce();
  expect(control('status').textContent).toContain('超时');
  client.ready();
  expect(control('status').textContent).toContain('超时');
  control('reconnect').click();
  const next = Viewer.attempts[1];
  next.lost(true);
  next.lost(false);
  vi.advanceTimersByTime(300_000);
  expect(control('status').textContent).toContain('解码');
  expect(control('status').textContent).not.toContain('untrusted');
  expect(Viewer.attempts).toHaveLength(2);
});

it('keeps full-screen changes local and detaches when leaving the page', async () => {
  const { doc, control, client } = await mount();
  client.ready();
  const fullscreen = control('fullscreen');
  fullscreen.click();
  expect(doc.documentElement.requestFullscreen).toHaveBeenCalledOnce();
  Object.assign(doc, { fullscreenElement: doc.documentElement });
  doc.dispatchEvent(new Event('fullscreenchange'));
  expect(fullscreen.textContent).toContain('退出');
  fullscreen.click();
  expect(doc.exitFullscreen).toHaveBeenCalledOnce();
  expect(client.close).not.toHaveBeenCalled();
  expect(Viewer.attempts).toHaveLength(1);
  window.dispatchEvent(new Event('pagehide'));
  expect(client.close).toHaveBeenCalledOnce();
  expect(control('recovery').hidden).toBe(false);
  expect(control('reconnect').textContent).toContain('恢复');
});

it('pauses when its workspace pane stays hidden even though the window is visible', async () => {
  const {client,control} = await mount();
  client.ready();
  const frame = {hidden: true, hasAttribute: (name: string): boolean => name === 'hidden' && frame.hidden};
  Object.assign(window, {frameElement: frame});
  window.dispatchEvent(new Event('creance-pane-change'));
  vi.advanceTimersByTime(4000);
  frame.hidden = false;
  window.dispatchEvent(new Event('creance-pane-change'));
  vi.advanceTimersByTime(5500);
  expect(client.close).not.toHaveBeenCalled();
  frame.hidden = true;
  window.dispatchEvent(new Event('creance-pane-change'));
  vi.advanceTimersByTime(5500);
  expect(client.close).toHaveBeenCalledOnce();
  expect(control('status').textContent).toContain('暂停');
});

it('counts continuous hiding across sidebar and window changes only once', async () => {
  const {client, hidden} = await mount();
  client.ready();
  const frame = { hidden: true, hasAttribute: () => frame.hidden };
  Object.assign(window, {frameElement: frame});
  window.dispatchEvent(new Event('creance-pane-change'));
  vi.advanceTimersByTime(4000);
  hidden(true);
  vi.advanceTimersByTime(1000);
  expect(client.close).toHaveBeenCalledOnce();
  hidden(false);
  expect(Viewer.attempts).toHaveLength(1);
  frame.hidden = false;
  window.dispatchEvent(new Event('creance-pane-change'));
  expect(Viewer.attempts).toHaveLength(2);
});

it('returns to the same reading position after idle release, refresh and a fit toggle', async () => {
  const {client, control, hidden} = await mount();
  function attachViewport(v: Viewer) {
    const pane = Object.assign(new EventTarget(), {scrollLeft: 0, scrollTop: 0});
    Object.assign(v.screen, {firstElementChild: pane});
    v.ready();
    return pane;
  }
  const pane = attachViewport(client);
  control('scale').click();
  pane.scrollLeft = 550;
  pane.scrollTop = 260;
  pane.dispatchEvent(new Event('scroll'));
  hidden(true);
  pane.scrollLeft = pane.scrollTop = 0;
  pane.dispatchEvent(new Event('scroll'));
  vi.advanceTimersByTime(5001);
  hidden(false);
  const returned = attachViewport(Viewer.attempts[1]);
  expect([returned.scrollLeft,returned.scrollTop]).toEqual([550,260]);
  control('scale').click();
  returned.scrollLeft = returned.scrollTop = 0;
  returned.dispatchEvent(new Event('scroll'));
  control('scale').click();
  expect([returned.scrollLeft,returned.scrollTop]).toEqual([550,260]);
  control('refresh').click();
  pane.dispatchEvent(new Event('scroll'));
  const refreshed = attachViewport(Viewer.attempts[2]);
  expect([refreshed.scrollLeft,refreshed.scrollTop]).toEqual([550,260]);
});

it('keeps the original instance across reconnects and refuses an unbound page', async () => {
  const { client, control } = await mount();
  client.lost(false);
  control('reconnect').click();
  expect(Viewer.attempts[1].url).toContain('&instance=guest-a');
  await mount('');
  expect(Viewer.attempts).toHaveLength(0);
});
