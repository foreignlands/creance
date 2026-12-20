import { afterEach, describe, expect, it, vi } from 'vitest';
import { createWorkbenchRefresh } from '../refresh';

const fresh = {
  applied: true,
  core_running: true,
  readiness: {
    shield: 'attention',
    label: '仍需补全工具链',
    reason: '环境已运行，但缺少必需工具',
    rows: [{ id: 'environment', state: 'attention', evidence: '缺少必需工具' }],
  },
};
const view = () => ({ status: vi.fn(), nodes: vi.fn() });
const unavailable = () => new Response(null, { status: 503 });

afterEach(() => vi.unstubAllGlobals());

describe('read-only workbench refresh', () => {
  it('keeps fresh Rust readiness when only the node list returns 503', async () => {
    const v = view();
    vi.stubGlobal('fetch', vi.fn().mockResolvedValueOnce(Response.json(fresh)).mockResolvedValueOnce(unavailable()));
    await createWorkbenchRefresh(v)();
    expect(v.status.mock.calls).toEqual([[fresh]]);
    expect(v.nodes.mock.calls).toEqual([[fresh, null]]);
  });

  it('replaces a previous readiness result with unknown when status returns 503', async () => {
    const v = view();
    const fetch = vi.fn().mockResolvedValueOnce(Response.json(fresh))
      .mockResolvedValueOnce(Response.json([])).mockResolvedValueOnce(unavailable());
    vi.stubGlobal('fetch', fetch);
    const refresh = createWorkbenchRefresh(v);
    await refresh();
    await refresh();
    expect(v.status.mock.calls).toEqual([[fresh], [null]]);
    expect(v.nodes.mock.calls).toEqual([[fresh, []]]);
    expect(fetch.mock.calls.map(([path]) => path)).toEqual(['/api/status', '/api/nodes', '/api/status']);
  });

  it('ignores obsolete nodes that arrive after a newer status failure', async () => {
    const v = view();
    let finishNodes!: (response: Response) => void;
    let startedNodes!: () => void;
    const pendingNodes = new Promise<Response>(resolve => { finishNodes = resolve; });
    const nodesStarted = new Promise<void>(resolve => { startedNodes = resolve; });
    vi.stubGlobal('fetch', vi.fn().mockResolvedValueOnce(Response.json(fresh))
      .mockImplementationOnce(() => { startedNodes(); return pendingNodes; })
      .mockResolvedValueOnce(unavailable()));
    const refresh = createWorkbenchRefresh(v);
    const before = refresh();
    await nodesStarted;
    await refresh();
    finishNodes(Response.json([{ id: 'old' }]));
    await before;
    expect(v.status.mock.calls).toEqual([[fresh], [null]]);
    expect(v.nodes).not.toHaveBeenCalled();
  });

  it('does not interpret malformed status or a malformed list as valid empty data', async () => {
    const v = view();
    vi.stubGlobal('fetch', vi.fn().mockResolvedValueOnce(Response.json({}))
      .mockResolvedValueOnce(Response.json(fresh)).mockResolvedValueOnce(Response.json({ nodes: [] })));
    const refresh = createWorkbenchRefresh(v);
    await refresh();
    await refresh();
    expect(v.status.mock.calls).toEqual([[null], [fresh]]);
    expect(v.nodes.mock.calls).toEqual([[fresh, null]]);
  });
});
