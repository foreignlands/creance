import type { StatusResponse } from '../api/types.gen';

export function resumeFirstRun(
  status: Pick<StatusResponse, 'selected' | 'setup_completed'>,
): 'welcome' | 'proxy' {
  // The selected node is persisted before network verification finishes.
  // A reload must not treat that selection as a successful check.
  return status.setup_completed || status.selected ? 'proxy' : 'welcome';
}

export function stepAfterProxy(setupCompleted: boolean): 'up' | 'setup' {
  // Resuming proxy configuration must not send an existing disk to creation.
  return setupCompleted ? 'up' : 'setup';
}
