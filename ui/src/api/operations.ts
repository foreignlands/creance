import { apiGet } from './client';
import type { AcceptedResponse, EventsResponse, StatusResponse } from './types.gen';

/** An acknowledgement identifies the run; only its terminal event can mark success. */
export function requireAcceptedRunId(response: AcceptedResponse): number {
  const id = response?.run_id;
  if (response?.accepted !== true || typeof id !== 'number' || !Number.isSafeInteger(id) || id <= 0) {
    throw new Error('本地服务未返回有效的运行编号，无法确认结果。请先查看环境状态，不要重复操作。');
  }
  return id;
}

// Read status first: Rust publishes the terminal event before clearing the
// in-flight flag, so an older event snapshot cannot contradict newer status.
export async function readOperationPoll(action: 'setup' | 'up', runId: number) {
  const status = await apiGet<StatusResponse>('/api/status').catch(() => null);
  const response = await apiGet<EventsResponse>('/api/events').catch(() => null);
  const events = Array.isArray(response?.events) ? response.events : null;
  const done = events?.filter((event) => event.action === action && event.run_id === runId).pop();
  const inFlight = action === 'setup' ? status?.setup_in_flight : status?.up_in_flight;
  return { events, done, inactiveWithoutResult: events !== null && !done && inFlight === false };
}
