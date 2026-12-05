// 轮询 /api/status 的最小手写 store（ADR：状态管理不引依赖）。
import type { StatusResponse } from '../api/types.gen';
import { apiGet } from '../api/client';
export type Status = Partial<StatusResponse>;

let current: Status | null = null;
const listeners = new Set<() => void>();

async function poll() {
  try {
    current = await apiGet<StatusResponse>('/api/status');
  } catch {
    current = null;
  }
  listeners.forEach((f) => f());
}
setInterval(poll, 5000);
void poll();

export const statusStore = {
  subscribe(fn: () => void) {
    listeners.add(fn);
    return () => listeners.delete(fn);
  },
  snapshot() {
    return current;
  },
};
