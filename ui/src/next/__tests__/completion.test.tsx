import { Children, isValidElement, type ReactNode } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { afterEach, expect, it, vi } from 'vitest';
import { FirstRun } from '../FirstRun';
import { dismissOperation } from '../../api/operations';

// Preserve hook state between clicks without a browser or any real services.
const state: unknown[] = [];
let index = 0;
vi.mock('react', async (load) => ({
  ...await load<typeof import('react')>(),
  useEffect: () => {},
  useId: () => 'test',
  useRef: (current: unknown) => ({ current }),
  useState(initial: unknown) {
    const i = index++;
    if (!(i in state)) state[i] = initial;
    return [state[i], (value: unknown) => { state[i] = value; }];
  },
}));

function render() {
  index = 0;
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

it.each([
  { label: '需要补全工具', reason: '请先备份原盘', reminders: ['可选 Agent 未安装'] },
  { label: '可用，1 项提醒', reason: '可选 Agent 未安装', reminders: ['可选 Agent 未安装'] },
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
    if (++reads === 1) return Response.json({ first_run: { after_proxy_step: 'up' }, up_in_flight: false });
    if (reads === 3) return Response.json({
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
  if (!readiness || readiness.action) {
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
      first_run: { after_proxy_step: action }, setup_in_flight: false, up_in_flight: false,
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
