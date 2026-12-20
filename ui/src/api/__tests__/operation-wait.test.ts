import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { waitForAcceptedOperation } from '../operations';

const TIME_LIMIT = 20 * 60_000;
const match = (action: 'up' | 'setup', ok = true) => ({ action, run_id: 18, ok, at: 1, error: null });

function hang(signal: AbortSignal | null | undefined): Promise<Response> {
  if (!signal) throw new Error('Expected an abortable observation request');
  return new Promise((_, reject) => {
    if (signal.aborted) reject(signal.reason);
    else signal.addEventListener('abort', () => reject(signal.reason), { once: true });
  });
}

function listener() {
  const controller = new AbortController();
  return { controller, signal: controller.signal, onEvents: vi.fn(), onSetupPhase: vi.fn() };
}

beforeEach(() => vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'performance'] }));
afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

describe('waiting on an acknowledged first-run operation', () => {
  it('ends at 20 elapsed minutes even when the status and event reads keep stalling', async () => {
    const options = listener();
    const calls: Array<{ path: string; started: number; signal: AbortSignal }> = [];
    vi.stubGlobal('fetch', vi.fn((path: string, init: RequestInit) => {
      calls.push({ path, started: performance.now(), signal: init.signal! });
      return hang(init.signal);
    }));
    const result = waitForAcceptedOperation('up', 18, options);
    let settled = false;
    void result.then(() => { settled = true; });

    await vi.advanceTimersByTimeAsync(TIME_LIMIT - 1);
    expect(settled).toBe(false);
    await vi.advanceTimersByTimeAsync(1);
    expect(await result).toEqual({ kind: 'timeout' });
    expect(calls.length).toBeGreaterThan(1);
    expect(calls.every(({ path, started, signal }) =>
      ['/api/status', '/api/events'].includes(path) && started < TIME_LIMIT && signal.aborted)).toBe(true);
    expect(options.onEvents).not.toHaveBeenCalled();
    expect(vi.getTimerCount()).toBe(0);
    const count = calls.length;
    await vi.advanceTimersByTimeAsync(10_000);
    expect(calls).toHaveLength(count);
  });

  it('accepts the right terminal event without waiting for advisory setup progress', async () => {
    const options = listener();
    const outcome = match('setup');
    let progressSignal: AbortSignal | null | undefined;
    vi.stubGlobal('fetch', vi.fn(async (path: string, request: RequestInit) => {
      if (path === '/api/setup-progress') {
        progressSignal = request.signal;
        return hang(request.signal);
      }
      if (path === '/api/status') return Response.json({ setup_in_flight: false });
      return Response.json({ events: [match('up'), outcome] });
    }));
    const result = waitForAcceptedOperation('setup', 18, options);

    await vi.advanceTimersByTimeAsync(2_000);
    expect(await result).toEqual({ kind: 'terminal', event: outcome });
    expect(progressSignal?.aborted).toBe(true);
    expect(options.onSetupPhase).not.toHaveBeenCalled();
    expect(options.onEvents).toHaveBeenCalledWith([match('up'), outcome]);
    expect(vi.getTimerCount()).toBe(0);
  });

  it('recovers after a timed-out status read and a temporarily unavailable event feed', async () => {
    const options = listener();
    const failure = match('up', false);
    const fetch = vi.fn()
      .mockImplementationOnce((_path: string, init: RequestInit) => hang(init.signal))
      .mockResolvedValueOnce(new Response(null, { status: 503 }))
      .mockResolvedValueOnce(Response.json({ up_in_flight: false }))
      .mockResolvedValueOnce(Response.json({ events: [failure] }));
    vi.stubGlobal('fetch', fetch);
    const result = waitForAcceptedOperation('up', 18, options);

    await vi.advanceTimersByTimeAsync(8_000);
    expect(await result).toEqual({ kind: 'terminal', event: failure });
    expect(fetch.mock.calls.map(([path]) => path)).toEqual(['/api/status', '/api/events', '/api/status', '/api/events']);
    expect(options.onEvents).toHaveBeenCalledTimes(1);
    expect(options.onEvents).toHaveBeenCalledWith([failure]);
  });

  it('treats a known stopped run without its result as unknown, not as success or timeout', async () => {
    const options = listener();
    vi.stubGlobal('fetch', vi.fn()
      .mockResolvedValueOnce(Response.json({ up_in_flight: false }))
      .mockResolvedValueOnce(Response.json({ events: [match('setup')] })));
    const result = waitForAcceptedOperation('up', 18, options);

    await vi.advanceTimersByTimeAsync(2_000);
    expect(await result).toEqual({ kind: 'unknown' });
    expect(vi.getTimerCount()).toBe(0);
  });

  it.each([1_000, 2_500])('stops without late reads or callbacks when the view leaves at %d ms', async (leaveAt) => {
    const options = listener();
    const fetch = vi.fn((_path: string, init: RequestInit) => hang(init.signal));
    vi.stubGlobal('fetch', fetch);
    const result = waitForAcceptedOperation('up', 18, options);

    await vi.advanceTimersByTimeAsync(leaveAt);
    options.controller.abort();
    expect(await result).toEqual({ kind: 'disposed' });
    await vi.advanceTimersByTimeAsync(TIME_LIMIT);
    expect(fetch.mock.calls.map(([path]) => path)).toEqual(leaveAt < 2_000 ? [] : ['/api/status']);
    expect(options.onEvents).not.toHaveBeenCalled();
    expect(vi.getTimerCount()).toBe(0);
  });
});
