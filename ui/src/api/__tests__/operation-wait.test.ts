import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { dismissOperation, pendingOperation, submitOperation, waitForAcceptedOperation } from '../operations';

const TIME_LIMIT = 20 * 60_000;
const run = {
  action: 'setup', run_id: 18, state: 'running', phase: 'creating-disk',
  started_at: 1, next_step: '', retryable: false,
};
function hang(signal: AbortSignal): Promise<Response> {
  return new Promise((_, reject) => {
    if (signal.aborted) reject(signal.reason);
    else signal.addEventListener('abort', () => reject(signal.reason), { once: true });
  });
}
function listener() {
  const controller = new AbortController();
  return { controller, signal: controller.signal, onSetupPhase: vi.fn() };
}

beforeEach(() => {
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'performance'] });
  vi.stubGlobal('document', { querySelector: () => ({ getAttribute: () => 'test' }) });
  vi.stubGlobal('sessionStorage', { getItem: vi.fn(), setItem: vi.fn(), removeItem: vi.fn() });
});
afterEach(() => {
  dismissOperation();
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

describe('observing an accepted operation', () => {
  it.each([409, 503])('keeps a numbered HTTP %i for read-only review, including when tab storage is full', async status => {
    vi.mocked(sessionStorage.setItem).mockImplementation(() => { throw Error('full'); });
    const failure = { stage: 'boot', category: 'internal', retryable: false, message: '启动失败。', next_step: '请检查。' };
    const fetch = vi.fn(async () => Response.json({ error: 'PRIVATE', run_id: 25, failure }, { status }));
    vi.stubGlobal('fetch', fetch);
    const notice = await submitOperation('up', listener());
    expect(notice).toContain(status === 409 ? '启动失败' : '待核对');
    expect(notice).not.toContain('PRIVATE');
    expect(pendingOperation()).toEqual({ action: 'up', run_id: 25 });
    await submitOperation('up', listener());
    expect(fetch).toHaveBeenCalledTimes(1);
  });

  it('observes the same first boot past 20 minutes and accepts only its final result', async () => {
    const state = { ...run, action: 'up', phase: 'boot' };
    const fetch = vi.fn(async (_path: string) => Response.json(
      performance.now() < TIME_LIMIT + 2_000 ? state : { ...state, state: 'succeeded', finished_at: 2 },
    ));
    vi.stubGlobal('fetch', fetch);
    const result = waitForAcceptedOperation('up', 18, listener());
    await vi.advanceTimersByTimeAsync(TIME_LIMIT + 12_000);
    expect(await result).toMatchObject({ kind: 'terminal', summary: { state: 'succeeded' } });
    expect(fetch.mock.calls.length).toBeLessThan(160);
    expect(fetch.mock.calls.every(([path]) => path === '/api/operations/up/18')).toBe(true);
    expect(vi.getTimerCount()).toBe(0);
  });

  it.each([['setup', 135], ['up', 90], ['security-check', 20]] as const)(
    'bounds %s observation at %i minutes without cancelling or resubmitting', async (action, minutes) => {
      const fetch = vi.fn(async (_path: string) => Response.json({ ...run, action }));
      vi.stubGlobal('fetch', fetch);
      const result = waitForAcceptedOperation(action, 18, listener());
      let settled = false;
      void result.then(() => { settled = true; });
      await vi.advanceTimersByTimeAsync(minutes * 60_000 - 1);
      expect(settled).toBe(false);
      await vi.advanceTimersByTimeAsync(1);
      expect(await result).toEqual({ kind: 'timeout' });
      expect(fetch.mock.calls.length).toBeGreaterThan(1);
      expect(fetch.mock.calls.every(([path]) => path === '/api/operations/' + action + '/18')).toBe(true);
      expect(vi.getTimerCount()).toBe(0);
      const count = fetch.mock.calls.length;
      await vi.advanceTimersByTimeAsync(10_000);
      expect(fetch.mock.calls).toHaveLength(count);
    },
  );

  it.each(['failed', 'succeeded'])('takes progress and the %s outcome only from this run', async state => {
    const options = listener();
    const terminal = { ...run, state, finished_at: 2 };
    const fetch = vi.fn().mockResolvedValueOnce(Response.json(run)).mockResolvedValueOnce(Response.json(terminal));
    vi.stubGlobal('fetch', fetch);
    const result = waitForAcceptedOperation('setup', 18, options);
    await vi.advanceTimersByTimeAsync(4_000);
    expect(options.onSetupPhase).toHaveBeenCalledWith('creating-disk');
    expect(await result).toEqual({ kind: 'terminal', summary: terminal });
    expect(fetch.mock.calls.map(([path]) => path)).toEqual(['/api/operations/setup/18', '/api/operations/setup/18']);
  });

  it('stops watching a run marked unknown after restart without searching the event ring', async () => {
    const fetch = vi.fn(async () => Response.json({ ...run, state: 'unknown', next_step: '请核对原盘。' }));
    vi.stubGlobal('fetch', fetch);
    const report = vi.fn();
    void waitForAcceptedOperation('setup', 18, listener()).then(report);
    await vi.advanceTimersByTimeAsync(2_100);
    expect(report).toHaveBeenCalledWith(expect.objectContaining({ kind: 'unknown' }));
    expect(fetch).toHaveBeenCalledTimes(1);
  });

  it.each([1_000, 2_500])('aborts observation and ignores late reads on unmount at %d ms', async leaveAt => {
    const options = listener();
    const fetch = vi.fn((_path: string, init: RequestInit) => hang(init.signal!));
    vi.stubGlobal('fetch', fetch);
    const result = waitForAcceptedOperation('up', 18, options);
    await vi.advanceTimersByTimeAsync(leaveAt);
    options.controller.abort();
    await vi.advanceTimersByTimeAsync(TIME_LIMIT);
    expect(await result).toEqual({ kind: 'disposed' });
    expect(fetch.mock.calls.map(([path]) => path)).toEqual(leaveAt < 2_000 ? [] : ['/api/operations/up/18']);
    expect(options.onSetupPhase).not.toHaveBeenCalled();
    expect(vi.getTimerCount()).toBe(0);
  });

  it('times out a POST with no acknowledgement and keeps no guessed run or credentials', async () => {
    const fetch = vi.fn((_path: string, init: RequestInit) => hang(init.signal!));
    vi.stubGlobal('fetch', fetch);
    const report = vi.fn();
    void submitOperation('up', listener()).then(report);
    await vi.advanceTimersByTimeAsync(10_100);
    expect(report).toHaveBeenCalledWith(expect.stringContaining('重新检查'));
    expect(fetch).toHaveBeenCalledTimes(1);
    expect(fetch.mock.calls[0][1].signal?.aborted).toBe(true);
    expect(sessionStorage.setItem).toHaveBeenCalledTimes(1);
    expect(JSON.parse(vi.mocked(sessionStorage.setItem).mock.calls[0][1])).toEqual({ action: 'up' });
    expect(sessionStorage.removeItem).not.toHaveBeenCalled();
  });

  it('persists only the acknowledged action and ID before a GET timeout, then offers recheck', async () => {
    const fetch = vi.fn((path: string, init: RequestInit) => path === '/api/setup'
      ? Promise.resolve(Response.json({ accepted: true, run_id: 18 }, { status: 202 }))
      : hang(init.signal!));
    vi.stubGlobal('fetch', fetch);
    const report = vi.fn();
    void submitOperation({ cpus: 4, memory: 8 }, listener()).then(report);
    await vi.advanceTimersByTimeAsync(6_100);
    expect(sessionStorage.setItem).toHaveBeenCalledTimes(2);
    expect(JSON.parse(vi.mocked(sessionStorage.setItem).mock.calls[1][1])).toEqual({ action: 'setup', run_id: 18 });
    expect(sessionStorage.removeItem).not.toHaveBeenCalled();
    expect(report).toHaveBeenCalledWith(expect.stringContaining('重新检查'));
    expect(fetch.mock.calls.map(([path]) => path)).toEqual(['/api/setup', '/api/operations/setup/18']);
  });
});
