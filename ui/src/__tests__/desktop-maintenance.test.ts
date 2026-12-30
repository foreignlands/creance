import { expect, it, vi } from 'vitest';
import { desktopComponents, sourceLabel } from '../workbench/launcher';
import { apiPost } from '../api/client';

vi.mock('../api/client', () => ({ apiPost: vi.fn() }));

it('distinguishes installer maintenance from updating an app without a receipt', async () => {
  const app = { id:'claude-desktop', installed:true, source:'managed' as const,
    version:null, updatable:false };
  vi.mocked(apiPost).mockResolvedValue({ display:'current', desktop_open:false, can_update:false,
    installer:'legacy', message:'', revision:'a'.repeat(64), apps:[app] });
  expect((await desktopComponents()).installer).toContain('离线');
  expect(sourceLabel(app)).toContain('版本未知');
  expect(sourceLabel({ ...app, version:'5.1.2' })).toContain('5.1.2');
  expect(sourceLabel({ ...app, source:'system' })).toBe('来宾系统');
  expect(apiPost).toHaveBeenCalledTimes(1);
});
