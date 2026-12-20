import { afterEach, describe, expect, it, vi } from 'vitest';
import { readOperationPoll } from '../operations';

const event = (action: 'setup' | 'up', run_id: number, ok: boolean) =>
  ({ action, run_id, ok, at: 1, error: null });
const json = (payload: object) => Response.json(payload);

afterEach(() => vi.unstubAllGlobals());

describe.each(['setup', 'up'] as const)('%s operation polling', (action) => {
  it('samples events after status, allowing a completion between reads', async () => {
    let completed = false;
    const matching = event(action, 2, true);
    const fetch = vi.fn(async (path: string) => {
      if (path === '/api/status') {
        completed = true;
        return json({ [`${action}_in_flight`]: false });
      }
      return json({ events: completed ? [matching] : [] });
    });
    vi.stubGlobal('fetch', fetch);

    expect(await readOperationPoll(action, 2)).toEqual({
      events: [matching], done: matching, inactiveWithoutResult: false,
    });
    expect(fetch.mock.calls.map(([path]) => path)).toEqual(['/api/status', '/api/events']);
  });

  it('does not treat an unavailable event response as empty and recovers on the next poll', async () => {
    const matching = event(action, 2, true);
    const fetch = vi.fn()
      .mockResolvedValueOnce(json({ [`${action}_in_flight`]: false }))
      .mockResolvedValueOnce(new Response(null, { status: 503 }))
      .mockResolvedValueOnce(json({ [`${action}_in_flight`]: false }))
      .mockResolvedValueOnce(json({ events: [matching] }));
    vi.stubGlobal('fetch', fetch);

    expect(await readOperationPoll(action, 2)).toEqual({
      events: null, done: undefined, inactiveWithoutResult: false,
    });
    expect((await readOperationPoll(action, 2)).done).toEqual(matching);
  });

  it('reports a missing result only for a readable history and known inactive status', async () => {
    vi.stubGlobal('fetch', vi.fn()
      .mockResolvedValueOnce(json({ [`${action}_in_flight`]: false }))
      .mockResolvedValueOnce(json({ events: [event(action, 1, true)] }))
      .mockRejectedValueOnce(new Error('offline'))
      .mockResolvedValueOnce(json({ events: [] })));

    expect(await readOperationPoll(action, 2)).toMatchObject({
      done: undefined, inactiveWithoutResult: true,
    });
    expect(await readOperationPoll(action, 2)).toMatchObject({
      done: undefined, inactiveWithoutResult: false,
    });
  });

  it('returns the matching failure instead of a success for another run', async () => {
    const failure = event(action, 2, false);
    vi.stubGlobal('fetch', vi.fn()
      .mockResolvedValueOnce(json({ [`${action}_in_flight`]: false }))
      .mockResolvedValueOnce(json({ events: [failure, event(action, 3, true)] })));

    expect(await readOperationPoll(action, 2)).toMatchObject({
      done: failure, inactiveWithoutResult: false,
    });
  });
});
