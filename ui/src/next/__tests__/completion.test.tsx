import { Children, isValidElement, type ReactNode } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { afterEach, expect, it, vi } from 'vitest';
import { FirstRun } from '../FirstRun';
import { dismissOperation } from '../../api/operations';

// Preserve hook state between clicks without a browser or any real services.
const state: unknown[] = [];
const effects: Array<() => void | (() => void)> = [];
let index = 0;
vi.mock('react', async (load) => ({
  ...await load<typeof import('react')>(),
  useEffect: (effect: typeof effects[number]) => { effects.push(effect); },
  useId: () => 'test',
  useRef: (current: unknown) => ({ current }),
  useState(initial: unknown) {
    const i = index++;
    if (!(i in state)) state[i] = initial;
    return [state[i], (value: unknown) => { state[i] = typeof value === 'function' ? value(state[i]) : value; }];
  },
}));

function render() {
  index = 0;
  effects.length = 0;
  return FirstRun({ view: { resume_step: 'proxy', after_proxy_step: 'up' } });
}

function click(label: string) {
  const handler = vi.fn();
  function visit(tree: ReactNode) {
    Children.forEach(tree, child => {
      if (!isValidElement<{ children: ReactNode; onClick: () => void }>(child)) return;
      if (child.type === 'button' && child.props.children === label) {
        handler();
        child.props.onClick();
      } else visit(child.props.children);
    });
  }
  visit(render());
  expect(handler).toHaveBeenCalledOnce();
}

afterEach(() => {
  dismissOperation();
  state.length = 0;
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

it('does not report the proxy store as empty before a successful read', () => {
  expect(renderToStaticMarkup(render())).not.toContain('还没有节点');
});

it.each(['timer', 'focus', 'verify', 'edited', 'pending', 'cancelled', 'invalid'])('hands off a stale proxy wizard after CLI setup and up (%s)', async scenario => {
  vi.useFakeTimers();
  const replace = vi.fn();
  const doc = Object.assign(new EventTarget(), { hidden: false, querySelector: () => null });
  vi.stubGlobal('document', doc);
  vi.stubGlobal('window', Object.assign(new EventTarget(), { location: { replace } }));
  let pending = false;
  vi.stubGlobal('sessionStorage', { getItem: () => pending ? '{"action":"up"}' : null, removeItem: vi.fn() });
  dismissOperation();
  let complete = false;
  const fetch = vi.fn(async (path: string, _options?: RequestInit) => Response.json(path === '/api/nodes'
    ? [{ id: 'qa', name: 'QA' }]
    : path === '/api/proxy/scan-local' ? { found: [{ path: 'qa.yaml', size: 1024 }] }
    : { applied: true, core_running: true, selected: 'qa', configured: true, onboarding_complete: complete,
        config_error: complete && scenario === 'invalid' ? 'invalid config' : undefined,
        first_run: { resume_step: 'proxy', after_proxy_step: 'up' } }));
  vi.stubGlobal('fetch', fetch);
  const page = render();
  const cleanup = effects.map(effect => effect());
  await vi.advanceTimersByTimeAsync(8000);
  expect(replace).not.toHaveBeenCalled();
  if (scenario === 'edited') {
    click('扫描本机配置');
    await vi.advanceTimersByTimeAsync(0);
    function edit(tree: ReactNode) {
      Children.forEach(tree, child => {
        if (!isValidElement<{ children: ReactNode; type?: string; onChange: (e: { target: { value: string } }) => void }>(child)) return;
        if (child.props.type === 'url') child.props.onChange({ target: { value: 'https://example.invalid/qa' } });
        else if (child.type === 'textarea') child.props.onChange({ target: { value: 'draft' } });
        else edit(child.props.children);
      });
    }
    page.props.onChangeCapture();
    edit(page);
    const before = renderToStaticMarkup(render());
    expect(before).toContain('qa.yaml');
    expect(before).not.toContain('disabled=""');
  }
  complete = true;
  fetch.mockClear();
  doc.hidden = true;
  await vi.advanceTimersByTimeAsync(8000);
  expect(fetch).not.toHaveBeenCalled();
  doc.hidden = false;
  if (scenario === 'pending') pending = true;
  if (scenario === 'verify') click('选择并验证');
  else if (scenario === 'timer') await vi.advanceTimersByTimeAsync(8000);
  else {
    doc.dispatchEvent(new Event('visibilitychange'));
    window.dispatchEvent(new Event('focus'));
  }
  if (scenario !== 'cancelled') await vi.advanceTimersByTimeAsync(0);
  cleanup.forEach(stop => stop?.());
  await vi.advanceTimersByTimeAsync(0);
  expect(fetch.mock.calls.some(([, init]) => init?.method === 'POST')).toBe(false);
  if (['pending', 'edited', 'cancelled', 'invalid'].includes(scenario)) {
    expect(replace).not.toHaveBeenCalled();
    if (scenario === 'edited') {
      const after = renderToStaticMarkup(render());
      expect(after).toContain('qa.yaml');
      expect(after).toMatch(/<input[^>]+readonly=""[^>]+value="https:\/\/example.invalid\/qa"/);
      expect(after).toMatch(/<textarea[^>]+readonly=""[^>]*>draft<\/textarea>/);
      expect(after.match(/<button(?![^>]*disabled)[^>]*>[^<]*/g)).toEqual([expect.stringContaining('进入工作台')]);
      expect(after).toMatch(/type="checkbox"[^>]+disabled=""/);
      expect(after).toMatch(/type="radio"[^>]+disabled=""/);
    }
  } else {
    expect(replace).toHaveBeenCalledWith('/');
    expect(fetch).toHaveBeenCalledTimes(1);
  }
});

it.each(['setup', 'up'])('does not repeat %s if CLI finished after leaving proxy', async action => {
  vi.useFakeTimers();
  const replace = vi.fn();
  vi.stubGlobal('window', { location: { replace } });
  vi.stubGlobal('document', { querySelector: () => null });
  let complete = false;
  const fetch = vi.fn(async (_path: string, _options?: RequestInit) => Response.json({
    onboarding_complete: complete, first_run: { after_proxy_step: action },
  }));
  vi.stubGlobal('fetch', fetch);
  click('稍后配置');
  await vi.advanceTimersByTimeAsync(0);
  complete = true;
  click(action === 'setup' ? '创建' : '启动');
  await vi.advanceTimersByTimeAsync(0);
  expect(replace).toHaveBeenCalledWith('/');
  expect(fetch.mock.calls.some(([, init]) => init?.method === 'POST')).toBe(false);
});

it.each([
  { label: '未联网', reason: '网络未连接', reminders: [], action: { id: 'connect', label: '连接网络' } },
  { label: '需要补全工具', reason: '请先备份原盘', reminders: ['还没有运行过安全检查。'] },
  { label: '可用，1 项提醒', reason: '授权即将到期', reminders: ['网络授权即将到期。'] },
  { label: '环境状态未知', reason: '探测失败', reminders: [], action: { id: 'refresh_status', label: '重新检查' } },
  null,
])('uses the latest Rust verdict after up succeeds, including an unavailable status (%j)', async readiness => {
  vi.useFakeTimers();
  vi.stubGlobal('document', { querySelector: () => null });
  let reads = 0;
  const fetch = vi.fn(async path => {
    if (path === '/api/up') return Response.json({ accepted: true, run_id: 5 }, { status: 202 });
    if (path === '/api/operations/up/5') return Response.json({
      action: 'up', run_id: 5, state: 'succeeded', started_at: 1, finished_at: 2,
      phase: 'done', next_step: '', retryable: false,
    });
    if (path === '/api/events') return Response.json({ events: [] });
    if (path !== '/api/status') throw Error(path);
    if (++reads <= 2) return Response.json({ onboarding_complete: false, first_run: { after_proxy_step: 'up' }, up_in_flight: false });
    if (reads === 4) return Response.json({
      applied: true, core_running: true, readiness: { label: '最新结论', reason: '已重新检查' },
    });
    if (!readiness) return new Response(null, { status: 503 });
    return Response.json({ applied: false, core_running: false, readiness: { ...readiness, rows: [] } });
  });
  vi.stubGlobal('fetch', fetch);
  click('稍后配置');
  await vi.advanceTimersByTimeAsync(0);
  click('启动');
  await vi.advanceTimersByTimeAsync(2100);
  const html = renderToStaticMarkup(render());
  expect(html).not.toContain('环境已就绪');
  expect(html).toContain(readiness?.label ?? '未知');
  expect(html).toContain(readiness?.reason ?? '重新检查');
  for (const reminder of readiness?.reminders ?? []) expect(html).toContain(reminder);
  if (readiness?.action?.id === 'connect') {
    expect(html).toContain('进入工作台后，点击「连接网络」');
    expect(fetch.mock.calls.some(([path]) => path === '/api/check')).toBe(false);
  } else if (!readiness || readiness.action) {
    expect(html).toContain('>进入工作台</button>');
    click('重新检查');
    await vi.advanceTimersByTimeAsync(0);
    expect(renderToStaticMarkup(render())).toContain('最新结论');
    expect(fetch.mock.calls.filter(([path]) => path === '/api/up')).toHaveLength(1);
  }
});

const disk = {
  stage: 'create_disk', category: 'backend', retryable: false,
  message: '没有创建虚拟磁盘。', next_step: '请先核对剩余磁盘空间。',
};
const boot = {
  stage: 'boot', category: 'internal', retryable: true,
  message: '启动任务异常退出。', next_step: '请先检查环境运行状态。',
};

it.each([
  { action: 'setup', status: 202, failure: disk },
  { action: 'up', status: 202, failure: boot },
  { action: 'setup', status: 400, failure: { ...disk, stage: 'validate', category: 'invalid_request', message: '请求参数无效。', next_step: '请检查输入内容和参数格式。' } },
  { action: 'setup', status: 409, failure: disk },
  { action: 'up', status: 409, failure: boot },
  { action: 'up', status: 409, failure: undefined },
  { action: 'setup', status: 202, failure: undefined },
  { action: 'up', status: 202, failure: { ...boot, message: 'PRIVATE', retryable: 'yes' } },
  { action: 'up', status: 200, failure: undefined },
])('shows only safe, matched $action failure guidance and rechecks without resubmitting ($status, $failure)', async ({ action, status, failure }) => {
  vi.useFakeTimers();
  vi.stubGlobal('document', { querySelector: () => null });
  const reload = vi.fn();
  vi.stubGlobal('window', { location: { reload } });
  const fetch = vi.fn(async (path: string, _options?: RequestInit) => {
    if (path === '/api/status') return Response.json({
      onboarding_complete: false, first_run: { after_proxy_step: action }, setup_in_flight: false, up_in_flight: false,
    });
    if (path === '/api/' + action) return Response.json(status === 409 || status === 400
      ? { error: 'PRIVATE', failure } : { accepted: true, run_id: 15 }, { status });
    if (path === '/api/operations/' + action + '/15') return Response.json({
      action, run_id: 15, state: 'failed', started_at: 1, finished_at: 2,
      phase: 'done', next_step: '', retryable: false, failure,
    });
    if (path === '/api/events') return Response.json({ events: [
      { action, run_id: 15, ok: false, error: 'PRIVATE', failure },
      { action, run_id: 14, ok: false, failure: { ...disk, message: 'PRIVATE' } },
      { action: 'PRIVATE', run_id: 15, ok: true },
    ] });
    throw Error(path);
  });
  vi.stubGlobal('fetch', fetch);
  click('稍后配置');
  await vi.advanceTimersByTimeAsync(0);
  const label = action === 'setup' ? '创建' : '启动';
  click(label);
  await vi.advanceTimersByTimeAsync(2100);
  const html = renderToStaticMarkup(render());
  if (failure && typeof failure.retryable === 'boolean') {
    expect(html).toContain(failure.message);
    expect(html).toContain(failure.next_step);
  }
  expect(html).not.toContain('PRIVATE');
  expect(html).not.toContain('workbench');
  expect(html).not.toContain('>' + label + '</button>');
  expect(html).toContain('role="alert"');
  click('重新检查');
  expect(reload).toHaveBeenCalledOnce();
  expect(fetch.mock.calls.filter(([, init]) => init?.method === 'POST')).toHaveLength(1);
  expect(fetch.mock.calls.filter(([path]) => path.startsWith('/api/operations/'))).toHaveLength(status === 202 ? 1 : 0);
  expect(fetch.mock.calls.filter(([path]) => path === '/api/events')).toHaveLength(0);
});
