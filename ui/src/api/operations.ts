import { apiGet } from './client';
import type { AcceptedResponse, Event, EventsResponse, SetupProgressResponse, StatusResponse } from './types.gen';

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
export async function readOperationPoll(action: OperationAction, runId: number, signal?: AbortSignal) {
  const status = await readOperation<StatusResponse>('/api/status', signal);
  const response = await readOperation<EventsResponse>('/api/events', signal);
  const events = Array.isArray(response?.events) ? response.events : null;
  const done = events?.filter((event) => event.action === action && event.run_id === runId).pop();
  const inFlight = action === 'setup' ? status?.setup_in_flight : status?.up_in_flight;
  return { events, done, inactiveWithoutResult: events !== null && !done && inFlight === false };
}

type OperationAction = 'setup' | 'up';

const MAX_WAIT_MS = 20 * 60_000;
const POLL_INTERVAL_MS = 2_000;
const READ_TIMEOUT_MS = 4_000;

function timedScope(parent: AbortSignal, ms: number) {
  const controller = new AbortController();
  const abort = () => controller.abort();
  if (parent.aborted) abort();
  else parent.addEventListener('abort', abort, { once: true });
  const timer = setTimeout(abort, ms);
  return {
    signal: controller.signal,
    dispose() {
      clearTimeout(timer);
      parent.removeEventListener('abort', abort);
      abort();
    },
  };
}

async function readOperation<T>(path: string, signal?: AbortSignal): Promise<T | null> {
  if (!signal) return apiGet<T>(path).catch(() => null);
  if (signal.aborted) return null;
  const request = timedScope(signal, READ_TIMEOUT_MS);
  try {
    return await apiGet<T>(path, request.signal);
  } catch {
    return null;
  } finally {
    request.dispose();
  }
}

function delay(ms: number, signal: AbortSignal): Promise<void> {
  return new Promise((resolve) => {
    if (signal.aborted) { resolve(); return; }
    const timer = setTimeout(finish, ms);
    signal.addEventListener('abort', finish, { once: true });
    function finish() {
      clearTimeout(timer);
      signal.removeEventListener('abort', finish);
      resolve();
    }
  });
}

type WaitOutcome = { kind: 'terminal'; event: Event } | { kind: 'unknown' | 'timeout' | 'disposed' };
type WaitOptions = {
  signal: AbortSignal;
  onEvents: (events: Event[]) => void;
  onSetupPhase?: (phase: string) => void;
};

/** Observe a previously accepted run. This never submits or cancels a backend operation. */
export async function waitForAcceptedOperation(
  action: OperationAction, runId: number, { signal, onEvents, onSetupPhase }: WaitOptions,
): Promise<WaitOutcome> {
  const scope = timedScope(signal, MAX_WAIT_MS);
  const deadline = performance.now() + MAX_WAIT_MS;
  const remaining = () => deadline - performance.now();
  const isWaiting = () => !scope.signal.aborted && remaining() > 0;
  let progressInFlight = false;

  try {
    while (isWaiting()) {
      await delay(Math.min(POLL_INTERVAL_MS, remaining()), scope.signal);
      if (!isWaiting()) break;

      // Progress is advisory. A slow phase read must not hold up a terminal
      // event or start multiple concurrent progress requests.
      if (action === 'setup' && onSetupPhase && !progressInFlight) {
        progressInFlight = true;
        void readOperation<SetupProgressResponse>('/api/setup-progress', scope.signal)
          .then((progress) => {
            if (isWaiting() && progress?.phase) onSetupPhase(progress.phase);
          })
          .finally(() => { progressInFlight = false; });
      }

      const { events, done, inactiveWithoutResult } = await readOperationPoll(action, runId, scope.signal);
      if (!isWaiting()) break;
      if (events !== null) onEvents(events);
      if (done) return { kind: 'terminal', event: done };
      if (inactiveWithoutResult) return { kind: 'unknown' };
    }
    return { kind: signal.aborted ? 'disposed' : 'timeout' };
  } finally {
    scope.dispose();
  }
}
