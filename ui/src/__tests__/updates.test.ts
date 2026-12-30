import { expect, it, vi, afterEach } from 'vitest';
import { readFileSync } from 'node:fs';
import { apiPost } from '../api/client';
import { hostPreview, verifyInstaller } from '../workbench/updates';

vi.mock('../api/client', () => ({ apiPost: vi.fn() }));
const post=vi.mocked(apiPost);
afterEach(() => post.mockReset());

it('never claims the machine is up to date from cached, missing or contradictory replies', async () => {
  post.mockResolvedValueOnce({ version:'0.10.1', plan:{ state:'unchanged' } });
  const cached=await hostPreview();
  expect(cached.detail).toContain('本地');
  expect(cached.detail).not.toContain('已是最新');
  expect(post).toHaveBeenCalledWith('/api/updates/preview',{});
  for(const plan of [{state:'upgrade'}, {state:'restart'}, {state:'unknown'}, null]){
    post.mockResolvedValueOnce({version:'0.10.1',plan});
    await expect(hostPreview()).rejects.toThrow();
  }
});

it('separates a running copy, cached candidate, installed version and manual channel', async () => {
  for(const [plan,text] of [
    [{state:'manual'},'原安装渠道'], [{state:'unconfirmed'},'未确认'],
    [{state:'upgrade',candidate:'0.11.0'},'0.11.0'], [{state:'restart',installed:'0.12.1'},'0.12.1'],
  ] as const) {
    post.mockResolvedValueOnce({version:'0.10.1',plan});
    const info=await hostPreview();
    expect(info.version).toBe('0.10.1');
    expect(info.detail).toContain(text);
  }
});

it('verifies the selected instance only on demand and rejects ambiguous replies',async()=>{
  await expect(verifyInstaller('')).rejects.toThrow();
  expect(post).not.toHaveBeenCalled();
  for(const state of ['legacy','current']){
    post.mockResolvedValueOnce(state);
    expect(await verifyInstaller('lab')).toBe(state);
    expect(post).toHaveBeenLastCalledWith('/api/desktop/verify-installer',{instance:'lab'});
  }
  post.mockResolvedValueOnce('unavailable');
  await expect(verifyInstaller('lab')).rejects.toThrow();
});

it('links the workbench and the offline guide, with no API for guest disk changes',()=>{
  const html=readFileSync(new URL('../../index.html',import.meta.url),'utf8');
  for(const id of ['nav-updates','updates-page','service-guide']) expect(html).toContain('id="'+id+'"');
  const guide=readFileSync(new URL('../workbench/updates.html',import.meta.url),'utf8');
  for(const step of ['关机副本','kit.py check','kit.py upgrade','kit.py rollback','核验服务']) expect(guide).toContain(step);
  expect(guide).not.toMatch(/sudo|https?:|on(click|load)=/);
});

it('allows version checks before any VM is created',()=>{
  const setup=readFileSync(new URL('../next/FirstRun.tsx',import.meta.url),'utf8');
  expect(setup).toContain('id="setup-updates"');
  expect(setup).toContain('hostPreview()');
});
