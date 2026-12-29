import type { ReactNode } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';

const render = vi.hoisted(() => vi.fn());
vi.mock('react-dom/client', () => ({ createRoot: () => ({ render }) }));
const run = { action: 'setup', run_id: 56, state: 'running', started_at: 19, phase: 'creating', retryable: false, next_step: '' };
const html = () => renderToStaticMarkup(render.mock.calls.at(-1)?.[0] as ReactNode);

beforeEach(() => {
  vi.useFakeTimers();
  vi.resetModules();
  render.mockClear();
  vi.stubGlobal('matchMedia', () => Object.assign(new EventTarget(), {matches: false}));
  vi.stubGlobal('document', { documentElement: {dataset: {}}, getElementById: () => ({}), querySelector: () => ({ getAttribute: () => 'local' }) });
  vi.stubGlobal('window', { location: { reload: vi.fn(), replace: vi.fn() } });
});
afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

it.each(['running', 'failed', 'unknown', 'succeeded', 'unavailable'])('reopens the exact accepted run after refresh (%s)', async state => {
  vi.stubGlobal('sessionStorage', { getItem: () => JSON.stringify({ action: 'setup', run_id: 56 }) });
  const fetch = vi.fn(async (path: string, _init?: RequestInit) => {
    if (path === '/api/operations/setup/56') return state === 'unavailable' ? new Response(null, { status: 503 })
      : Response.json({ ...run, state, finished_at: state === 'succeeded' || state === 'failed' ? 20 : undefined, next_step: '请先核对已有环境。' });
    if (path === '/api/operations') return Response.json({ operations: [{ ...run, run_id: 58, state: 'succeeded' }] });
    return Response.json({ onboarding_complete: false, first_run: { resume_step: 'welcome', after_proxy_step: 'setup' } });
  });
  vi.stubGlobal('fetch', fetch);
  await import('../boot');
  await vi.advanceTimersByTimeAsync(0);
  expect(fetch.mock.calls.map(([path]) => path)).toContain('/api/operations/setup/56');
  expect(html()).toContain('56');
  expect(html()).not.toContain('58');
  expect(html()).toContain('重新检查');
  expect(html()).toContain('查看当前状态');
  expect(html()).not.toContain('开始设置');
  expect(fetch.mock.calls.some(([, options]) => options?.method === 'POST')).toBe(false);
});

it('shows recent history as a hint only on a new origin without an accepted ID', async () => {
  vi.stubGlobal('sessionStorage', { getItem: () => null });
  const fetch = vi.fn(async (path: string, _init?: RequestInit) => path === '/api/operations'
    ? Response.json({ operations: [
      { ...run, action: 'up', run_id: 99, state: 'succeeded', started_at: 1700000100, finished_at: 1700000102 },
      { ...run, action: 'stop', run_id: 75, state: 'unknown', started_at: 1700000000 },
    ] })
    : Response.json({ onboarding_complete: false, first_run: { resume_step: 'welcome', after_proxy_step: 'setup' } }));
  vi.stubGlobal('fetch', fetch);
  await import('../boot');
  await vi.advanceTimersByTimeAsync(0);
  expect(html()).toContain('近期');
  expect(html()).toContain('<details');
  expect(html()).toContain('<summary');
  expect(html()).not.toContain('details open');
  expect(html()).toContain('2023');
  expect(html()).toContain('停止环境');
  expect(html()).toContain('75');
  expect(html()).toContain('待核对');
  expect(html()).toContain('99');
  expect(html()).toContain('仅供核对');
  expect(html()).toContain('开始设置');
  expect(html()).not.toContain('进入工作台');
  expect(fetch.mock.calls.some(([, opts]) => opts?.method === 'POST')).toBe(false);
});

it.each([null, { action: 'up', run_id: 56 }])('explains how to refresh an expired page for record %j', async stored => {
  vi.stubGlobal('sessionStorage', { getItem: () => stored && JSON.stringify(stored) });
  vi.stubGlobal('fetch', vi.fn(async path => path === '/api/status'
    ? Response.json({ onboarding_complete: false, first_run: { resume_step: 'welcome', after_proxy_step: 'setup' } })
    : Response.json({ error: 'PRIVATE' }, { status: 403 })));
  await import('../boot');
  await vi.advanceTimersByTimeAsync(0);
  expect(html()).toContain('刷新页面');
  expect(html()).not.toContain('PRIVATE');
});

it('does not treat a previous success as the result of a POST without an acknowledgement', async () => {
  vi.stubGlobal('sessionStorage', { getItem: () => JSON.stringify({ action: 'up' }) });
  const fetch = vi.fn(async (path: string, _init?: RequestInit) => path === '/api/operations'
    ? Response.json({ operations: [{ ...run, action: 'up', run_id: 99, state: 'succeeded', finished_at: 20 }] })
    : Response.json({ onboarding_complete: true }));
  vi.stubGlobal('fetch', fetch);
  await import('../boot');
  await vi.advanceTimersByTimeAsync(0);
  expect(html()).toContain('未收到');
  expect(html()).toContain('仅供核对');
  expect(html()).toContain('重新检查');
  expect(html()).toContain('查看当前状态');
  expect(window.location.replace).not.toHaveBeenCalled();
  expect(fetch.mock.calls.some(([, opts]) => opts?.method === 'POST')).toBe(false);
});

it('keeps a stop record that cannot be read after restart pending for review', async () => {
  vi.stubGlobal('sessionStorage', { getItem: () => JSON.stringify({ action: 'stop', run_id: 47 }) });
  const fetch = vi.fn(async () => new Response(null, { status: 503 }));
  vi.stubGlobal('fetch', fetch);
  await import('../boot');
  await vi.advanceTimersByTimeAsync(0);
  expect(fetch).toHaveBeenCalledWith('/api/operations/stop/47', expect.objectContaining({ cache: 'no-store' }));
  expect(html()).toContain('停止环境');
  expect(html()).toContain('待核对');
  expect(html()).toContain('查看当前状态');
});
