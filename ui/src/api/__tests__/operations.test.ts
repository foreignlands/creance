import { describe, expect, it } from 'vitest';
import { requireAcceptedRunId } from '../operations';
import type { AcceptedResponse } from '../types.gen';

describe('lifecycle acknowledgement', () => {
  it('uses the same run ID for newly accepted and reattached operations', () => {
    const run_id = 2 ** 52 - 1;
    expect(requireAcceptedRunId({ accepted: true, run_id })).toBe(run_id);
    expect(requireAcceptedRunId({ accepted: true, already_running: true, run_id })).toBe(run_id);
  });

  it('rejects incomplete or malformed acknowledgements before matching any event', () => {
    for (const input of [
      null, {}, { accepted: true }, { accepted: false, run_id: 1 },
      ...[0, -1, '1', 1.5, Number.NaN, 2 ** 53].map((run_id) => ({ accepted: true, run_id })),
    ]) {
      expect(() => requireAcceptedRunId(input as AcceptedResponse)).toThrow('无法确认结果');
    }
  });
});
