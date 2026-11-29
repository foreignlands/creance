// 轮询 /api/status 的最小手写 store（ADR：状态管理不引依赖）。
export interface Status {
  instance?: string;
  sources?: number;
  nodes?: number;
  selected?: string;
  core_running?: boolean;
  applied?: boolean;
  [k: string]: unknown;
}

let current: Status | null = null;
const listeners = new Set<() => void>();

async function poll() {
  try {
    const r = await fetch('/api/status');
    current = (await r.json()) as Status;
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
