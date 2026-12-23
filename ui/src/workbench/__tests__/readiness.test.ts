import { afterEach, describe, expect, it, vi } from 'vitest';

class StubTerminal {
  static opened: StubTerminal[] = [];
  constructor() { StubTerminal.opened.push(this); }
  loadAddon = vi.fn();
  open = vi.fn();
  write = vi.fn();
  dispose = vi.fn();
  onData = vi.fn();
  onResize = vi.fn();
  cols = 80;
  rows = 24;
}
class StubFit {
  fit = vi.fn();
  proposeDimensions = () => ({ cols: 80, rows: 24 });
}
class StubSocket {
  static opened: StubSocket[] = [];
  constructor() { StubSocket.opened.push(this); }
  readyState = 1;
  close() { this.readyState = 3; }
  send = vi.fn();
  onmessage!: (e: { data: ArrayBuffer | string }) => void;
  onclose!: () => void;
  onopen!: () => void;
}
vi.mock('@xterm/xterm', () => ({ Terminal: StubTerminal }));
vi.mock('@xterm/addon-fit', () => ({ FitAddon: StubFit }));
vi.mock('@xterm/addon-webgl', () => ({ WebglAddon: class {} }));

const stopped = {
  onboarding_complete: true, applied: false, core_running: false, core_state: 'unknown',
  store_state: 'empty', nodes: 0, vm_state: 'stopped', up_in_flight: false,
  readiness: {
    label: '环境已停止', reason: '已有环境可以启动', rows: [], reminders: [],
    action: { id: 'start_environment', label: '启动环境' },
  },
};

// Exercise the production entry point with only the DOM surface it uses.
const summary = {
  action: 'up', run_id: 43, state: 'succeeded', phase: 'done', started_at: 1, finished_at: 2,
  next_step: '', retryable: false,
};

async function mount(status: () => Response, start?: () => Response, lookup?: () => Response, stored?: object) {
  vi.useFakeTimers();
  vi.resetModules();
  StubSocket.opened = [];
  StubTerminal.opened = [];
  const element = () => ({
    textContent: '', innerHTML: '', style: { display: 'none' }, hidden: false,
    disabled: false, onclick: () => {}, addEventListener: vi.fn(), after: vi.fn(),
    classList: { add: vi.fn(), remove: vi.fn(), toggle: vi.fn() },
    append: vi.fn(), prepend: vi.fn(), focus: vi.fn(), children: [],
    scrollIntoView: vi.fn(), value: '',
  });
  const elements: Record<string, ReturnType<typeof element>> = {};
  const get = (id: string) => elements[id] ??= element();
  const buttons: ReturnType<typeof element>[] = [];
  const history = element();
  const inputs: ReturnType<typeof element>[] = [];
  vi.stubGlobal('window', { addEventListener: vi.fn() });
  const saved = new Map<string, string>();
  if (stored) saved.set('creance-operation', JSON.stringify(stored));
  vi.stubGlobal('sessionStorage', {
    getItem: (k: string) => saved.get(k) ?? null,
    setItem: (k: string, value: string) => saved.set(k, value),
    removeItem: (k: string) => saved.delete(k),
  });
  vi.stubGlobal('document', {
    getElementById: get, addEventListener: vi.fn(),
    createElement: (tag: string) => {
      if (tag === 'details') return history;
      const item = element();
      if (tag === 'button') buttons.push(item);
      if (tag === 'input') inputs.push(item);
      return item;
    },
    querySelectorAll: () => buttons, querySelector: () => ({ getAttribute: () => 'token' }),
  });
  const fetch = vi.fn(async (path: string, _options?: RequestInit) => {
    switch (path) {
      case '/api/status': return status();
      case '/api/up': return start?.() ?? Response.json({ accepted: true, run_id: 43 }, { status: 202 });
      case '/api/events': return Response.json({ events: [{ action: 'up', run_id: 43, ok: true }] });
      case '/api/operations/up/43': return lookup?.() ?? Response.json(summary);
      case '/api/operations': return Response.json({ operations: [
        { ...summary, run_id: 91, started_at: 1700000100, finished_at: 1700000101 },
        { ...summary, action: 'stop', run_id: 87, state: 'unknown', started_at: 1700000000, finished_at: undefined },
      ] });
      case '/api/agents': return Response.json([{ id: 'test', kind: 'cli', name: 'Test', note: '', installable: true, updatable: true },
        { id: 'native', kind: 'desktop', name: 'Native', note: '', installable: true, updatable: false },
        { id: 'web', kind: 'web', name: 'Browser', note: '', installable: false },
        { id: 'manual', kind: 'desktop', name: 'Manual', note: '', installable: false }]);
      case '/api/agents/detect': return Response.json({ installed: true });
      case '/api/nodes': return Response.json([]);
      default: throw Error(path);
    }
  });
  vi.stubGlobal('fetch', fetch);
  await import('../../legacy/workbench-app.js');
  await vi.advanceTimersByTimeAsync(0);
  return { get, fetch, history, inputs, actions: () => buttons.filter(b => !b.hidden) };
}

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

describe('workbench readiness', () => {
  function messages(get: Awaited<ReturnType<typeof mount>>['get']) {
    return get('log').prepend.mock.calls.map(([line]) => line.append.mock.calls[0][1]).join('\n');
  }

  it('verifies native installation once, never auto-launches and reports incomplete installs', async () => {
    const { get, fetch } = await mount(() => Response.json(stopped));
    const click = get('agent-list').addEventListener.mock.calls[0][1];
    const row = { dataset: { id: 'native' }, classList: get('agent-list').classList };
    const event = { target: { closest: () => row } };
    let valid = false;
    const calls: string[] = [];
    fetch.mockImplementation(async path => {
      calls.push(path);
      if (path.endsWith('/detect')) return Response.json({ installed: false });
      return Response.json(valid ? { ok: true } : {error: '签名校验失败'}, {status: valid ? 200 : 409});
    });
    await Promise.all([click(event),click(event)]);
    expect(calls).toEqual(['/api/agents/detect','/api/agents/install']);
    expect(messages(get)).toContain('签名校验失败');
    expect(messages(get)).not.toContain('安装完成');
    expect(get('ast-native').textContent).toBe('');
    valid = true;
    await click(event);
    expect(calls).toEqual(['/api/agents/detect','/api/agents/install','/api/agents/detect','/api/agents/install']);
    expect(messages(get)).toContain('下载并验证');
    expect(messages(get)).toContain('再次点击启动');
    expect(get('ast-native').textContent).toBe('已装');
  });

  it('waits for desktop dispatch, coalesces clicks and requires a launch receipt', async () => {
    const { get, fetch } = await mount(() => Response.json(stopped));
    const click = get('agent-list').addEventListener.mock.calls[0][1];
    const row = { dataset: { id: 'manual' }, classList: get('agent-list').classList };
    const event = { target: { closest: () => row } };
    let release!: (response: Response) => void;
    const pending = new Promise<Response>(resolve => { release = resolve; });
    fetch.mockImplementation(async path => {
      if (path.endsWith('/detect')) return Response.json({ installed: true });
      if (path.endsWith('/open')) return Response.json({ ok: true, port: 0 });
      return pending;
    });
    const first = click(event);
    await vi.advanceTimersByTimeAsync(0);
    const again = click(event);
    await vi.advanceTimersByTimeAsync(0);
    expect(fetch.mock.calls.filter(([path]) => path.endsWith('/launch-desktop'))).toHaveLength(1);
    expect(messages(get)).not.toContain('Manual');
    release(Response.json({}));
    await Promise.all([first, again]);
    expect(messages(get)).toContain('未确认启动');
    fetch.mockImplementation(async () => Response.json({ installed: true, ok: true }));
    await click(event);
    expect(messages(get)).toContain('请在来宾桌面确认窗口');
  });

  it('serializes browser and native launches with shared desktop shutdown', async () => {
    const { get, fetch } = await mount(() => Response.json(stopped));
    const click = get('agent-list').addEventListener.mock.calls[0][1];
    const choose = (id: string) => click({
      target: { closest: () => ({ dataset: { id }, classList: get('agent-list').classList }) },
    });
    const close = Reflect.get(window, 'closeDesk');
    Object.assign(window, { confirm: () => true });
    let release!: (response: Response) => void;
    const pending = new Promise<Response>(resolve => { release = resolve; });
    fetch.mockImplementation(async path => path.endsWith('/open')
      ? pending : Response.json({ installed: true, ok: true }));
    const first = choose('manual');
    await vi.advanceTimersByTimeAsync(0);
    const next = choose('web');
    const shutdown = close();
    await vi.advanceTimersByTimeAsync(0);
    release(Response.json({ ok: true }));
    await Promise.all([first, next, shutdown]);
    expect(fetch.mock.calls.filter(([path]) => path.endsWith('/open'))).toHaveLength(1);
    expect(fetch.mock.calls.filter(([path]) => path.endsWith('/close'))).toHaveLength(0);
    await close();
    expect(fetch.mock.calls.filter(([path]) => path.endsWith('/close'))).toHaveLength(1);
    await choose('web');
    expect(fetch.mock.calls.filter(([path]) => path.endsWith('/open'))).toHaveLength(2);
    expect(fetch.mock.calls.filter(([path]) => path.endsWith('/launch-desktop'))).toHaveLength(1);
  });

  it('does not dispatch when desktop open was not confirmed', async () => {
    const { get, fetch } = await mount(() => Response.json(stopped));
    const row = { dataset: { id: 'manual' }, classList: get('agent-list').classList };
    fetch.mockImplementation(async () => Response.json({ installed: true }));
    await get('agent-list').addEventListener.mock.calls[0][1]({ target: { closest: () => row } });
    await vi.advanceTimersByTimeAsync(0);
    expect(fetch.mock.calls.some(([path]) => path.endsWith('/launch-desktop'))).toBe(false);
    expect(get('desk-card').style.display).toBe('none');
  });

  it('confirms a shared desktop shutdown and keeps the frame until closure is verified', async () => {
    const { get, fetch } = await mount(() => Response.json(stopped));
    const close = Reflect.get(window, 'closeDesk');
    const confirm = vi.fn(() => false);
    Object.assign(window, { confirm });
    get('desk-card').style.display = '';
    fetch.mockImplementation(async () => Response.json({}));
    await close();
    expect(confirm).toHaveBeenCalledWith(expect.stringContaining('未保存'));
    expect(fetch.mock.calls.some(([path]) => path.endsWith('/close'))).toBe(false);
    confirm.mockReturnValue(true);
    await close();
    expect(get('desk-card').style.display).toBe('');
    expect(messages(get)).toContain('未确认关闭');
    fetch.mockImplementation(async () => Response.json({ ok: true }));
    await close();
    expect(get('desk-card').style.display).toBe('none');
  });

  it('clears a stale installed badge after a manual Agent disappears', async () => {
    const { get, fetch } = await mount(() => Response.json(stopped));
    const badge = get('ast-manual');
    badge.textContent = '已装';
    const row = { dataset: { id: 'manual' }, classList: get('agent-list').classList };
    fetch.mockImplementation(async () => Response.json({ installed: false }));
    await get('agent-list').addEventListener.mock.calls[0][1]({ target: { closest: () => row } });
    expect(messages(get)).toContain('手工安装');
    expect(messages(get)).not.toContain('重建');
    expect(badge.textContent).toBe('');
    expect(badge.classList.remove).toHaveBeenCalledWith('inst');
    expect(fetch.mock.calls.some(([path]) => path.endsWith('/install'))).toBe(false);
  });

  it('coalesces Agent clicks and never treats a missing confirmation as installed', async () => {
    const { get, fetch } = await mount(() => Response.json(stopped));
    const click = get('agent-list').addEventListener.mock.calls[0][1];
    const row = { dataset: { id: 'test' }, classList: get('ast-test').classList };
    const event = { target: { closest: () => row } };
    fetch.mockImplementation(async path => path.endsWith('/detect')
      ? Response.json({ installed: false }) : Response.json({}));
    await Promise.all([click(event), click(event)]);
    expect(fetch.mock.calls.filter(([path]) => path.endsWith('/detect'))).toHaveLength(1);
    expect(fetch.mock.calls.filter(([path]) => path.endsWith('/install'))).toHaveLength(1);
    expect(get('ast-test').textContent).not.toBe('已装');
    fetch.mockImplementation(async path => path.endsWith('/detect')
      ? Response.json({ installed: false }) : Response.json({ ok: true }));
    await click(event);
    expect(get('ast-test').textContent).toBe('已装');
  });

  it('uses the explicit update API without launching or installing an existing Agent', async () => {
    const {get, fetch} = await mount(() => Response.json(stopped));
    const row = {dataset: {id: 'test'}, classList: get('agent-list').classList};
    const click = get('agent-list').addEventListener.mock.calls[0][1];
    const event = {target: {closest: (selector: string) => selector === '[data-update]' ? {dataset: {update: '1'}} : row}};
    fetch.mockImplementation(async path => path.endsWith('/detect')
      ? Response.json({installed: true})
      : Response.json({ok: true, before: '1.0.0', after: '1.1.0', changed: true}));
    await Promise.all([click(event), click(event)]);
    expect(fetch.mock.calls.filter(([path]) => path.endsWith('/update'))).toHaveLength(1);
    expect(fetch.mock.calls.filter(([path]) => path.endsWith('/install'))).toHaveLength(0);
    expect(get('ast-test').textContent).toBe('已装');
  });

  it('does not install or launch from the update button when the Agent is absent', async () => {
    const {get, fetch} = await mount(() => Response.json(stopped));
    const row = {dataset: {id: 'test'}, classList: get('agent-list').classList};
    const click = get('agent-list').addEventListener.mock.calls[0][1];
    get('ast-test').textContent = '已装';
    fetch.mockImplementation(async () => Response.json({installed: false}));
    await click({target: {closest: (selector: string) => selector === '[data-update]' ? {dataset: {update: '1'}} : row}});
    expect(get('ast-test').textContent).toBe('');
    expect(get('ast-test').classList.remove).toHaveBeenCalledWith('inst');
    expect(fetch.mock.calls.filter(([path]) => path.endsWith('/update') || path.endsWith('/install'))).toHaveLength(0);
  });

  it('rechecks actual installation after an update error instead of restarting the Agent', async () => {
    const {get, fetch} = await mount(() => Response.json(stopped));
    const row = {dataset: {id: 'test'}, classList: get('agent-list').classList};
    const click = get('agent-list').addEventListener.mock.calls[0][1];
    fetch.mockImplementation(async path => path.endsWith('/detect')
      ? Response.json({installed: true}) : Response.json({error: 'download failed'}, {status: 409}));
    await click({target: {closest: (selector: string) => selector === '[data-update]' ? {dataset: {update: '1'}} : row}});
    expect(fetch.mock.calls.filter(([path]) => path.endsWith('/detect'))).toHaveLength(2);
    expect(fetch.mock.calls.filter(([path]) => path.endsWith('/install'))).toHaveLength(0);
    expect(get('ast-test').textContent).toBe('已装');
  });

  it('does not update an Agent with an active workbench terminal', async () => {
    vi.stubGlobal('WebSocket', StubSocket);
    vi.stubGlobal('location', {host: 'synthetic.invalid', protocol: 'https:'});
    const {get, fetch} = await mount(() => Response.json(stopped));
    const row = {dataset: {id: 'test'}, classList: get('agent-list').classList};
    const click = get('agent-list').addEventListener.mock.calls[0][1];
    await click({target: {closest: () => row}});
    StubSocket.opened[0].readyState = 1;
    await click({target: {closest: (selector: string) => selector === '[data-update]' ? {dataset: {update: '1'}} : row}});
    expect(fetch.mock.calls.filter(([path]) => path.endsWith('/update'))).toHaveLength(0);
  });

  it('never forwards input, output, acknowledgements, or close notices from a replaced terminal', async () => {
    vi.stubGlobal('WebSocket', StubSocket);
    vi.stubGlobal('location', { host: 'synthetic.invalid', protocol: 'https:' });
    const { get } = await mount(() => Response.json(stopped));
    const open = get('agent-list').addEventListener.mock.calls[0][1];
    const row = { dataset: { id: 'test' }, classList: get('ast-test').classList };
    const click = { target: { closest: () => row } };
    await open(click);
    const first = StubSocket.opened[0];
    const old = StubTerminal.opened[0];
    first.onmessage({ data: new ArrayBuffer(4) });
    const acknowledge = old.write.mock.calls[0][1];
    await open(click);
    const second = StubSocket.opened[1];
    const current = StubTerminal.opened[1];
    acknowledge();
    old.onData.mock.calls[0][0]('stale');
    first.onmessage({ data: 'old bytes' });
    first.onclose();
    expect(current.write).not.toHaveBeenCalled();
    expect(second.send).not.toHaveBeenCalled();
    second.onmessage({ data: new ArrayBuffer(8) });
    expect(second.send).not.toHaveBeenCalled();
    current.write.mock.calls[0][1]();
    expect(JSON.parse(second.send.mock.calls[0][0])).toEqual({ creance: 'output-ack', bytes: 8 });
    first.readyState = 1;
    old.onResize.mock.calls[0][0]({ cols: 90, rows: 28 });
    expect(first.send).not.toHaveBeenCalled();
    second.readyState = 0;
    current.cols = 100;
    current.onResize.mock.calls[0][0]({ cols: 100, rows: 24 });
    expect(second.send).toHaveBeenCalledTimes(1);
    second.readyState = 1;
    second.onopen();
    current.onResize.mock.calls[0][0]({ cols: 105, rows: 40 });
    expect(second.send.mock.calls.slice(1).map(([msg]) => JSON.parse(msg))).toEqual([
      { creance: 'resize', cols: 100, rows: 24 },
      { creance: 'resize', cols: 105, rows: 40 },
    ]);
  });

  it('imports the selected local configuration with its original path and edited name', async () => {
    const { get, fetch, inputs, actions } = await mount(() => Response.json(stopped));
    const path = "/fixture/My Profile/A's & B.yaml";
    fetch.mockResolvedValueOnce(Response.json({ found: [{ path: '/fixture/other.yaml' }, { path }] }));
    await (window as unknown as { scanLocal: (button: unknown) => Promise<void> }).scanLocal(get('btn-scan'));
    const buttons = actions().filter(b => b.textContent === '导入');
    expect(buttons).toHaveLength(2);
    inputs[1].value = '  指定配置  ';
    fetch.mockResolvedValueOnce(Response.json({ nodes: 2 }));
    buttons[1].onclick();
    await vi.advanceTimersByTimeAsync(0);
    const posts = fetch.mock.calls.filter(([p]) => p === '/api/proxy/import-local');
    expect(posts).toHaveLength(1);
    expect(JSON.parse(String(posts[0][1]?.body))).toEqual({ path, name: '指定配置' });
  });

  it('shows older, dated operations alongside the most recent record, without treating either as current', async () => {
    const { history, fetch, actions } = await mount(() => Response.json(stopped));
    expect(history.innerHTML).toContain('<summary');
    expect(history.innerHTML).toContain('仅供核对');
    expect(history.innerHTML).toContain('2023');
    expect(history.innerHTML).toContain('编号 91');
    expect(history.innerHTML).toContain('停止环境');
    expect(history.innerHTML).toContain('编号 87');
    expect(history.innerHTML).toContain('待核对');
    expect(actions().map(b => b.textContent)).toEqual(['启动环境']);
    expect(fetch.mock.calls.some(([, opts]) => opts?.method === 'POST')).toBe(false);
  });

  it('prompts page refresh rather than retrying a write after a stale-token 403', async () => {
    const { get, actions, fetch } = await mount(() => Response.json(stopped), () => new Response(null, { status: 403 }));
    actions()[0].onclick();
    await vi.advanceTimersByTimeAsync(0);
    expect(get('status-err').textContent).toContain('刷新页面');
    expect(fetch.mock.calls.filter(([, opts]) => opts?.method === 'POST')).toHaveLength(1);
  });
  it.each([{ action: 'up', run_id: 43 }, { action: 'up' }])('reopens a pending $action request without resending it', async saved => {
    const { get, fetch, actions } = await mount(() => Response.json(stopped), undefined, () =>
      Response.json({ ...summary, state: 'unknown', next_step: '请先核对已有环境。' }), saved);
    const path = saved.run_id ? '/api/operations/up/43' : '/api/operations';
    expect(fetch.mock.calls.filter(([p]) => p === path)).toHaveLength(1);
    expect(get('status-err').textContent).toContain(saved.run_id ? '请先核对已有环境。' : '未收到');
    expect(actions().map(b => b.textContent)).toEqual(['重新检查', '查看当前状态']);
    actions()[0].onclick();
    await vi.advanceTimersByTimeAsync(0);
    expect(fetch.mock.calls.filter(([p]) => p === path)).toHaveLength(2);
    actions()[1].onclick();
    await vi.advanceTimersByTimeAsync(0);
    expect(fetch.mock.calls.some(([, options]) => options?.method === 'POST')).toBe(false);
    expect(actions().map(b => b.textContent)).toEqual(['启动环境']);
    expect(sessionStorage.getItem('creance-operation')).toBeNull();
  });

  it('retires start immediately even when a background poll supersedes the post-failure refresh', async () => {
    const status = vi.fn().mockImplementationOnce(() => Response.json(stopped))
      .mockImplementation(() => new Promise<Response>(() => {}));
    const { actions, fetch } = await mount(status, undefined, () => Response.json({
      ...summary, state: 'failed',
    }));
    actions()[0].onclick();
    await vi.advanceTimersByTimeAsync(5100);
    expect(actions().map(b => b.textContent)).toEqual(['重新检查', '查看当前状态']);
    expect(fetch.mock.calls.filter(([, init]) => init?.method === 'POST')).toHaveLength(1);
  });

  it.each([202, 409])('keeps a safe startup failure and manual recheck across background polls (%i)', async status => {
    const failure = {
      stage: 'boot', category: 'busy', retryable: true,
      message: '环境正在切换。', next_step: '请等当前操作结束。',
    };
    const { get, actions, fetch } = await mount(
      () => Response.json(stopped),
      () => Response.json(status === 409
        ? { error: 'PRIVATE', failure } : { accepted: true, run_id: 43 }, { status }),
      () => Response.json({ ...summary, state: 'failed', failure }),
    );
    actions()[0].onclick();
    await vi.advanceTimersByTimeAsync(5200);
    const error = get('status-err').textContent;
    expect(error).toContain(failure.message);
    expect(error).toContain(failure.next_step);
    expect(error).not.toContain('PRIVATE');
    expect(actions().map(b => b.textContent)).toEqual(status === 202 ? ['重新检查', '查看当前状态'] : ['重新检查']);
    actions()[0].onclick();
    await vi.advanceTimersByTimeAsync(0);
    if (status === 202) {
      actions()[1].onclick();
      await vi.advanceTimersByTimeAsync(0);
    }
    expect(fetch.mock.calls.filter(([, init]) => init?.method === 'POST')).toHaveLength(1);
    expect(actions().map(b => b.textContent)).toEqual(['启动环境']);
  });

  it('offers one explicit start after onboarding and reads Rust readiness after the matching summary', async () => {
    const missing = {
      ...stopped, vm_state: 'running',
      readiness: { label: '需要补全工具', reason: '缺少必需工具', reminders: ['可选 Agent 未安装'], rows: [] },
    };
    const status = vi.fn().mockReturnValueOnce(Response.json(stopped))
      .mockImplementation(() => Response.json(missing));
    const { get, actions, fetch } = await mount(status);
    expect(get('wizard').style.display).not.toBe('flex');
    expect(actions().map(b => b.textContent)).toEqual(['启动环境']);
    const button = actions()[0];
    button.onclick();
    button.onclick();
    await vi.advanceTimersByTimeAsync(0);
    expect(button.disabled).toBe(true);
    expect(fetch.mock.calls.filter(([path]) => path === '/api/up')).toEqual([
      ['/api/up', expect.objectContaining({ method: 'POST', headers: expect.objectContaining({ 'x-creance-token': 'token' }) })],
    ]);
    await vi.advanceTimersByTimeAsync(2100);
    expect(get('readiness-label').textContent).toBe('需要补全工具');
    expect(get('readiness-reason').textContent).toContain('缺少必需工具');
    expect(get('readiness-rows').innerHTML).toContain('可选 Agent 未安装');
    expect(actions()).toEqual([]);
  });

  it('does not turn unknown evidence into an empty store, a stopped core, or a start command', async () => {
    const status = {
      ...stopped, store_state: 'unknown', vm_state: 'unknown',
      readiness: { label: '无法确认状态', reason: '读取失败', action: { id: 'refresh_status', label: '重新检查' } },
    };
    const { get, fetch, actions } = await mount(() => Response.json(status));
    expect(get('st-nodes').textContent).toBe('未知');
    expect(get('st-core').innerHTML).toContain('未知');
    expect(get('st-applied').innerHTML).toContain('未知');
    expect(actions().map(b => b.textContent)).toEqual(['重新检查']);
    actions()[0].onclick();
    await vi.advanceTimersByTimeAsync(0);
    expect(fetch.mock.calls.filter(([path]) => path === '/api/status')).toHaveLength(2);
    expect(fetch.mock.calls.some(([, options]) => options?.method === 'POST')).toBe(false);
  });

  it('retires the previous start action when the service stops returning status', async () => {
    const { get, actions } = await mount(vi.fn().mockReturnValueOnce(Response.json(stopped))
      .mockImplementation(() => new Response(null, { status: 503 })));
    await vi.advanceTimersByTimeAsync(5100);
    expect(get('readiness-label').textContent).toContain('未知');
    expect(actions().map(b => b.textContent)).toEqual(['重新检查']);
  });

  it('shows optional Agent reminders and only focuses the panel when requested', async () => {
    const status = {
      ...stopped, vm_state: 'running',
      readiness: {
        label: '可用，1 项提醒', reason: '可选 Agent 未安装', reminders: ['可选 Agent 未安装'],
        action: { id: 'open_agents', label: '打开 Agent 面板' },
      },
    };
    const { get, fetch, actions } = await mount(() => Response.json(status));
    expect(get('readiness-label').textContent).toBe('可用，1 项提醒');
    expect(get('readiness-reason').textContent).toBe('可选 Agent 未安装');
    expect(actions().map(b => b.textContent)).toEqual(['打开 Agent 面板']);
    actions()[0].onclick();
    expect(get('agent-list').focus).toHaveBeenCalledOnce();
    expect(fetch.mock.calls.some(([, options]) => options?.method === 'POST')).toBe(false);
  });
});
