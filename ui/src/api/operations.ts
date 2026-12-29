import { apiGet, PageExpired, postJson, privateGet } from './client';
import type {
  AcceptedResponse, OperationAction, OperationError, OperationFailure, OperationState,
  OperationSummary, RecentOperations, SetupRequest, StopResponse,
} from './types.gen';

/** An acknowledgement identifies the run; only its matching summary can mark success. */
export function requireAcceptedRunId(response: AcceptedResponse): number {
  const id = response?.run_id;
  if (response?.accepted !== true || typeof id !== 'number' || !Number.isSafeInteger(id) || id <= 0) {
    throw new Error('本地服务未返回有效的运行编号，无法确认结果。请先查看环境状态，不要重复操作。');
  }
  return id;
}

const ACK_TIMEOUT_MS = 10_000;
const EXPIRED_PAGE = '当前页面授权已失效，请刷新页面后重新检查。';
const READ_TIMEOUT_MS = 4_000;

function timedScope(parent: AbortSignal | undefined, ms: number) {
  const controller = new AbortController();
  const abort = () => controller.abort();
  if (parent?.aborted) abort();
  else parent?.addEventListener('abort', abort, { once: true });
  const timer = setTimeout(abort, ms);
  return {
    signal: controller.signal,
    dispose() {
      clearTimeout(timer);
      parent?.removeEventListener('abort', abort);
      abort();
    },
  };
}

export async function readWithTimeout<T>(path: string, signal?: AbortSignal): Promise<T | null> {
  if (signal?.aborted) return null;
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

type WaitOutcome =
  | { kind: 'terminal'; summary: OperationSummary }
  | { kind: 'unknown'; summary?: OperationSummary }
  | { kind: 'timeout' | 'disposed' | 'expired' };
type WaitOptions = { signal: AbortSignal; onSetupPhase?: (phase: string) => void };

const actionLabels: Record<OperationAction, string> = {
  setup: '创建环境', up: '启动环境', stop: '停止环境', 'security-check': '安全检查',
};
const stateLabels: Record<OperationState, string> = {
  running: '执行中', succeeded: '已完成', failed: '失败', unknown: '待核对',
};

function knownAction(action: unknown): action is OperationAction {
  return typeof action === 'string' && Object.hasOwn(actionLabels, action);
}

// This is a tab-local reference, never a record of the outcome. No profile,
// settings, credentials, or response text are retained.
const STORAGE_KEY = 'creance-operation';
type Pending = Pick<OperationSummary, 'action'> & Partial<Pick<OperationSummary, 'run_id'>>;
let memory: Pending | null = null;
let storageWriteFailed = false;

function remember(pending: Pending | null) {
  memory = pending;
  try {
    if (pending) sessionStorage.setItem(STORAGE_KEY, JSON.stringify(pending));
    else sessionStorage.removeItem(STORAGE_KEY);
    storageWriteFailed = false;
  } catch {
    // Quota exhaustion can leave getItem working but stale.
    storageWriteFailed = true;
  }
}

export function pendingOperation(): Pending | null {
  if (storageWriteFailed) return memory;
  let saved;
  try { saved = sessionStorage.getItem(STORAGE_KEY); } catch { return memory; }
  if (!saved) return null;
  try {
    const { action, run_id } = JSON.parse(saved);
    if (!knownAction(action)) return null;
    if (run_id === undefined) return { action };
    return Number.isSafeInteger(run_id) && run_id > 0 ? { action, run_id } : null;
  } catch { return null; }
}

export function dismissOperation() {
  remember(null);
}

function validSummary(value: OperationSummary) {
  if (!value || (value.state === 'succeeded' && value.failure !== undefined)) return false;
  if ((value.state === 'succeeded' || value.state === 'failed') && value.finished_at === undefined) return false;
  return knownAction(value.action)
    && Number.isSafeInteger(value.run_id) && value.run_id > 0
    && typeof value.state === 'string' && Object.hasOwn(stateLabels, value.state)
    && Number.isSafeInteger(value.started_at) && value.started_at > 0
    && (value.finished_at === undefined || (Number.isSafeInteger(value.finished_at) && value.finished_at >= value.started_at))
    && typeof value.phase === 'string' && typeof value.retryable === 'boolean'
    && typeof value.next_step === 'string';
}

async function readPrivate<T>(path: string, signal?: AbortSignal) {
  const scope = timedScope(signal, READ_TIMEOUT_MS);
  try {
    return await privateGet<T>(path, scope.signal);
  } catch (e) {
    return e instanceof PageExpired ? 'expired' as const : null;
  } finally {
    scope.dispose();
  }
}

export async function readOperationPoll(action: OperationAction, runId: number, signal?: AbortSignal) {
  const summary = await readPrivate<OperationSummary>(`/api/operations/${action}/${runId}`, signal);
  if (summary === 'expired') return 'expired' as const;
  return summary && validSummary(summary) && summary.action === action && summary.run_id === runId ? summary : null;
}

export async function readRecentOperations(signal?: AbortSignal) {
  const recent = await readPrivate<RecentOperations>('/api/operations', signal);
  if (recent === 'expired') return 'expired' as const;
  return Array.isArray(recent?.operations) ? recent.operations.filter(validSummary) : null;
}

function singleLine(v: unknown) {
  return typeof v === 'string' && v.trim() && v.length <= 512 && !/[\x00-\x1f\x7f]/.test(v);
}

// Only Rust's structured summary is displayable. Legacy error and stderr
// fields may contain details that do not belong in the interface.
function failureText(value: unknown, fallback: string): string {
  if (!value || typeof value !== 'object') return fallback;
  const { stage, category, retryable, message, next_step } = value as Partial<OperationFailure>;
  const code = (v: unknown) => typeof v === 'string' && /^[a-z][a-z0-9_]*$/.test(v);
  if (!code(stage) || !code(category) || typeof retryable !== 'boolean' || !singleLine(message) || !singleLine(next_step)) {
    return fallback;
  }
  return `${message} ${next_step}`;
}

function describeRecord(record: OperationSummary) {
  const label = `${actionLabels[record.action]}（编号 ${record.run_id}）${stateLabels[record.state]}。`;
  if (record.state === 'failed') return label + failureText(record.failure, '请先重新检查环境状态。');
  return label + (singleLine(record.next_step) ? record.next_step : '');
}

/** Recent history may belong to another request. It can never confirm this one. */
export async function recentHistory() {
  const recent = await readRecentOperations();
  if (recent === 'expired') return { heading: EXPIRED_PAGE, entries: [], expired: true };
  const heading = recent ? '近期操作记录（仅供核对）' : '暂时无法读取近期操作记录';
  const entries = (recent ?? []).map(record =>
    `${new Date(record.started_at * 1000).toLocaleString('zh-CN', { hour12: false })} · ${describeRecord(record)}`);
  return { heading, entries, expired: false };
}

export type HistoryView = Awaited<ReturnType<typeof recentHistory>>;

export async function reviewOperation(pending: Pending) {
  if (!pending.run_id) {
    return `未收到${actionLabels[pending.action]}的运行编号，无法确认本次请求结果。请勿重复提交。`;
  }
  const record = await readOperationPoll(pending.action, pending.run_id);
  if (record === 'expired') return EXPIRED_PAGE;
  if (!record) return `${actionLabels[pending.action]}（编号 ${pending.run_id}）待核对。暂时无法读取记录，请重新检查，不要重复提交。`;
  return '上次操作记录显示' + describeRecord(record);
}

/** Submit once. Losing the acknowledgement does not cancel a server-side operation. */
export async function submitOperation(request: 'up' | 'security-check' | 'stop' | SetupRequest, options: WaitOptions): Promise<string | null> {
  const action = typeof request === 'string' ? request : 'setup';
  const label = actionLabels[action];
  const unknown = `暂时无法确认${label}结果。该操作待核对，请先重新检查，不要重复提交。`;
  if (pendingOperation() || options.signal.aborted) return unknown;
  remember({ action });
  const ack = timedScope(options.signal, ACK_TIMEOUT_MS);
  let runId: number;
  try {
    const response = await postJson('/api/' + action, action === 'setup' ? request : {}, ack.signal);
    if (response.status === 403) {
      dismissOperation();
      return EXPIRED_PAGE;
    }
    if (response.status === 400 || response.status === 409 || response.status === 503) {
      const body: Partial<OperationError> | null = await response.json().catch(() => null);
      const id = body?.run_id;
      if (id !== undefined) {
        if (!Number.isSafeInteger(id) || id <= 0) return unknown;
        remember({ action, run_id: id });
        if (response.status === 503) return unknown;
        return failureText(body?.failure, `${label}（编号 ${id}）失败。请先重新检查环境状态。`);
      }
      if (response.status === 503) return unknown;
      dismissOperation();
      return failureText(body?.failure, `${label}请求未被接受。请先重新检查环境状态。`);
    }
    if (action === 'stop' && response.status === 200) {
      // The initial stop is synchronous. Its job record is the same as a
      // 202 attachment, so confirm the numbered outcome in either case.
      const receipt: StopResponse = await response.json();
      if (receipt.ok !== true || !Number.isSafeInteger(receipt.run_id) || receipt.run_id <= 0) return unknown;
      runId = receipt.run_id;
    } else {
      if (response.status !== 202) return unknown;
      runId = requireAcceptedRunId(await response.json());
    }
    remember({ action, run_id: runId });
  } catch {
    return unknown;
  } finally {
    ack.dispose();
  }

  const result = await waitForAcceptedOperation(action, runId, options);
  if (result.kind === 'expired') return EXPIRED_PAGE;
  if (result.kind === 'timeout') return '已停止等待，后台操作可能仍在进行。' + unknown;
  if (result.kind === 'unknown' && result.summary) return describeRecord(result.summary);
  if (result.kind !== 'terminal') return unknown;
  if (result.summary.state === 'failed') return describeRecord(result.summary);
  dismissOperation();
  return null;
}

/** Only the named run can establish a result. No event ring or idle-status fallback. */
export async function waitForAcceptedOperation(
  action: OperationAction, runId: number, { signal, onSetupPhase }: WaitOptions,
): Promise<WaitOutcome> {
  // Image download may retry a 30-minute transfer. Boot can wait 10 minutes
  // for SSH and 70 for cloud-init. These limits only bound the UI observer.
  const minutes = { setup: 135, up: 90, stop: 20, 'security-check': 20 };
  const waitMs = minutes[action] * 60_000;
  const scope = timedScope(signal, waitMs);
  const deadline = performance.now() + waitMs;
  const remaining = () => deadline - performance.now();
  const isWaiting = () => !scope.signal.aborted && remaining() > 0;
  try {
    while (isWaiting()) {
      const interval = waitMs - remaining() < 60_000 ? 2_000 : 10_000;
      await delay(Math.min(interval, remaining()), scope.signal);
      if (!isWaiting()) break;
      const summary = await readOperationPoll(action, runId, scope.signal);
      if (!isWaiting()) break;
      if (summary === 'expired') return { kind: 'expired' };
      if (!summary) return { kind: 'unknown' };
      if (summary.state === 'unknown') return { kind: 'unknown', summary };
      if (summary.state === 'succeeded' || summary.state === 'failed') return { kind: 'terminal', summary };
      if (action === 'setup' && summary.phase) onSetupPhase?.(summary.phase);
    }
    return { kind: signal.aborted ? 'disposed' : 'timeout' };
  } finally {
    scope.dispose();
  }
}
