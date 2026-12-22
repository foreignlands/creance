import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { readOperationPoll, readRecentOperations } from '../operations';

const record = {
  action: 'up', run_id: 42, state: 'succeeded', phase: 'done',
  started_at: 1, finished_at: 2, next_step: '', retryable: false,
};
beforeEach(() => vi.stubGlobal('document', { querySelector: () => ({ getAttribute: () => 'local-test' }) }));
afterEach(() => vi.unstubAllGlobals());

describe('authoritative run lookup', () => {
  it('reads the exact accepted run even after 64 newer events have evicted it', async () => {
    const fetch = vi.fn(async (path: string) => {
      if (path === '/api/operations/up/42') return Response.json(record);
      if (path === '/api/status') return Response.json({ up_in_flight: false });
      return Response.json({ events: Array.from({ length: 64 }, (_, i) => ({ action: 'up', run_id: 43 + i, ok: false })) });
    });
    vi.stubGlobal('fetch', fetch);
    expect(await readOperationPoll('up', 42)).toEqual(record);
    expect(fetch).toHaveBeenCalledTimes(1);
    expect(fetch).toHaveBeenCalledWith('/api/operations/up/42', expect.objectContaining({
      cache: 'no-store', headers: { 'x-creance-token': 'local-test' },
    }));
  });

  it.each([
    { ...record, action: 'setup' }, { ...record, run_id: 41 }, null, {},
    { ...record, state: 'yes' }, { ...record, state: null }, { ...record, started_at: 'when' },
    { ...record, retryable: 'false' }, { ...record, phase: {} },
    { ...record, finished_at: undefined }, { ...record, finished_at: 0 },
    { ...record, started_at: 3, finished_at: 2 }, { ...record, failure: {} },
  ])('discards a malformed or mismatched record (%j)', async body => {
    vi.stubGlobal('fetch', vi.fn(async () => Response.json(body)));
    expect(await readOperationPoll('up', 42)).toBeNull();
  });

  it.each([202, 404, 503])('does not infer success from stale events or an idle service after HTTP %i', async status => {
    const fetch = vi.fn(async path => {
      if (path === '/api/status') return Response.json({ up_in_flight: false });
      if (path === '/api/events') return Response.json({ events: [{ action: 'up', run_id: 42, ok: true }] });
      return Response.json(record, { status });
    });
    vi.stubGlobal('fetch', fetch);
    expect(await readOperationPoll('up', 42)).toBeNull();
    expect(fetch).toHaveBeenCalledTimes(1);
  });

  it('sends the same private no-store headers to recent history, preserving newest first', async () => {
    const older = { ...record, action: 'security-check', run_id: 24 };
    const fetch = vi.fn(async () => Response.json({ operations: [record, older] }));
    vi.stubGlobal('fetch', fetch);
    expect(await readRecentOperations()).toEqual([record, older]);
    expect(fetch).toHaveBeenCalledTimes(1);
    expect(fetch).toHaveBeenCalledWith('/api/operations', expect.objectContaining({
      cache: 'no-store', headers: { 'x-creance-token': 'local-test' },
    }));
  });
});
