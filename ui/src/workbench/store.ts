// 工作台的数据来源：/api/status 每两秒问一次（上一次回来了才排下一次，不叠
// 请求），Agent 列表一次；操作日志和提示也在这里。手写的最小 store（ADR：状态
// 管理不引依赖），组件用 useSyncExternalStore 订阅。
import { useSyncExternalStore } from 'react';
import { apiGet } from '../api/client';
import type { AgentInfo, StatusResponse } from '../api/types.gen';
import type { Status } from './model';

type Listener = () => void;
function makeStore<T>(initial: T) {
  let current = initial;
  const listeners = new Set<Listener>();
  return {
    get: () => current,
    set(next: T) {
      current = next;
      listeners.forEach((f) => f());
    },
    subscribe(fn: Listener) {
      listeners.add(fn);
      return () => { listeners.delete(fn); };
    },
  };
}

export const statusStore = makeStore<Status | null>(null);
export const agentsStore = makeStore<AgentInfo[]>([]);
export interface LogLine { at: number; text: string; error?: boolean }
export const logStore = makeStore<LogLine[]>([]);
export interface ToastView { id: number; tone: 'ok' | 'warn' | 'bad' | 'info'; text: string }
export const toastStore = makeStore<ToastView[]>([]);
/** 正在跑的命令和它开始的时间（毫秒）；界面据此显示忙碌、算已用时、挡住重复点击。 */
export const busyStore = makeStore<ReadonlyMap<string, number>>(new Map());
export type DrawerTab = 'tasks' | 'approvals' | 'logs';
export const drawerStore = makeStore<{ expanded: boolean; tab: DrawerTab }>({ expanded: false, tab: 'tasks' });

export function useStore<T>(store: { get: () => T; subscribe: (fn: Listener) => () => void }): T {
  return useSyncExternalStore(store.subscribe, store.get, store.get);
}

export const POLL_MS = 2000;
let started = false;
export function startPolling(): void {
  if (started) return;
  started = true;
  const poll = async () => {
    try {
      statusStore.set(await apiGet<StatusResponse>('/api/status'));
    } catch {
      // serve 没应答：盾牌变灰说「状态未知」，不装绿。
      statusStore.set(null);
    }
    setTimeout(poll, POLL_MS);
  };
  void poll();
  void apiGet<AgentInfo[]>('/api/agents').then(agentsStore.set, () => agentsStore.set([]));
}

export function log(text: string, error = false): void {
  logStore.set([{ at: Date.now(), text, error }, ...logStore.get()].slice(0, 200));
}

let toastId = 1;
export function toast(tone: ToastView['tone'], text: string): void {
  const item: ToastView = { id: toastId++, tone, text };
  toastStore.set([...toastStore.get(), item]);
  setTimeout(() => toastStore.set(toastStore.get().filter((t) => t !== item)), 4000);
}

export function busy(id: string, on: boolean): void {
  const next = new Map(busyStore.get());
  if (on) next.set(id, Date.now());
  else next.delete(id);
  busyStore.set(next);
}
