import { readWithTimeout } from './operations';
import type { NodeInfo, ReadinessActionId, ReadinessResponse, StatusResponse } from './types.gen';

export async function readStatus(signal?: AbortSignal) {
  const status = await readWithTimeout<StatusResponse>('/api/status', signal);
  if (typeof status?.applied !== 'boolean' || typeof status.core_running !== 'boolean') return null;
  return status;
}

export async function readNodes(signal?: AbortSignal) {
  const nodes = await readWithTimeout<NodeInfo[]>('/api/nodes', signal);
  return Array.isArray(nodes) ? nodes : null;
}

/** Project Rust's verdict verbatim. A failed read can only offer another read. */
export function readinessText(verdict?: ReadinessResponse | null) {
  if (typeof verdict?.label !== 'string' || !verdict.label || typeof verdict.reason !== 'string') {
    return {
      title: '环境就绪状态未知', desc: '暂无法读取环境状态。', reminders: [],
      action: { id: 'refresh_status', label: '重新检查' } as const,
    };
  }
  return {
    title: verdict.label, desc: verdict.reason, action: verdict.action,
    reminders: Array.isArray(verdict.reminders)
      ? verdict.reminders.filter(text => typeof text === 'string' && text !== verdict.reason)
      : [],
  };
}

// Only render operations with an explicit handler in the workbench.
export function workbenchCommand(id?: ReadinessActionId) {
  switch (id) {
    case 'connect':
    case 'reconnect':
    case 'reauthorize': return 'check';
    case 'run_security_check': return 'security-check';
    case 'start_environment': return 'up';
    case 'refresh_status': return 'refresh';
    default: return null;
  }
}
