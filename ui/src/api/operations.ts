import type { AcceptedResponse } from './types.gen';

/** An acknowledgement identifies the run; only its terminal event can mark success. */
export function requireAcceptedRunId(response: AcceptedResponse): number {
  const id = response?.run_id;
  if (response?.accepted !== true || typeof id !== 'number' || !Number.isSafeInteger(id) || id <= 0) {
    throw new Error('本地服务未返回有效的运行编号，无法确认结果。请先查看环境状态，不要重复操作。');
  }
  return id;
}
