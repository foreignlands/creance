import { afterEach, expect, test, vi } from 'vitest';
import { apiGet } from '../client';

afterEach(() => vi.unstubAllGlobals());

test('reads a valid JSON response', async () => {
  vi.stubGlobal('fetch', vi.fn().mockResolvedValue(Response.json({ ok: true })));
  await expect(apiGet('/api/status')).resolves.toEqual({ ok: true });
});

test('rejects a successful response that is not JSON', async () => {
  vi.stubGlobal('fetch', vi.fn().mockResolvedValue(new Response('<html>')));
  await expect(apiGet('/api/status')).rejects.toThrow('无法读取的 JSON');
});

test('uses the backend error message when present', async () => {
  vi.stubGlobal('fetch', vi.fn().mockResolvedValue(Response.json({ error: 'not ready' }, { status: 503 })));
  await expect(apiGet('/api/status')).rejects.toThrow('not ready');
});

test('uses the HTTP status when the error is not JSON or has no message', async () => {
  vi.stubGlobal('fetch', vi.fn()
    .mockResolvedValueOnce(new Response('<html>', { status: 503 }))
    .mockResolvedValueOnce(Response.json(null, { status: 502 })));
  await expect(apiGet('/api/status')).rejects.toThrow('HTTP 503');
  await expect(apiGet('/api/status')).rejects.toThrow('HTTP 502');
});
