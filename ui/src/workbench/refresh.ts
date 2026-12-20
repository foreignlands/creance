import { apiGet } from '../api/client';
import type { NodeInfo, StatusResponse } from '../api/types.gen';

type RefreshView = {
  status: (status: StatusResponse | null) => void;
  nodes: (status: StatusResponse, nodes: NodeInfo[] | null) => void;
};

/** Keep service status independent from the optional node list. */
export function createWorkbenchRefresh(view: RefreshView) {
  let requested = 0;
  let displayed = 0;
  return async function refresh() {
    const turn = ++requested;
    const status = await apiGet<StatusResponse>('/api/status').catch(() => null);
    if (turn < displayed) return;
    displayed = turn;
    if (!status || typeof status.applied !== 'boolean' || typeof status.core_running !== 'boolean') {
      view.status(null);
      return;
    }
    view.status(status);
    const nodes = await apiGet<NodeInfo[]>('/api/nodes').catch(() => null);
    if (turn === displayed) view.nodes(status, Array.isArray(nodes) ? nodes : null);
  };
}
