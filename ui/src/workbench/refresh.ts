import { readStatus, readNodes } from '../api/status';
import type { NodeInfo, StatusResponse } from '../api/types.gen';

type RefreshView = {
  status: (status: StatusResponse | null) => void;
  wantsNodes?: () => boolean;
  nodes: (status: StatusResponse, nodes: NodeInfo[] | null) => void;
};

/** Keep service status independent from the optional node list. */
export function createWorkbenchRefresh(view: RefreshView) {
  let requested = 0;
  return async function refresh() {
    const turn = ++requested;
    const status = await readStatus();
    if (turn !== requested) return;
    view.status(status);
    if (!status || view.wantsNodes?.() === false) return;
    const nodes = await readNodes();
    if (turn === requested) view.nodes(status, nodes);
  };
}
