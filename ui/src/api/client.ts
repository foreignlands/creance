// 统一本地 serve 客户端：GET/POST 的 JSON、错误展开与 mutation token 都在这里，
// 页面只消费 Rust 生成的类型，不各自拼 fetch。
export function mutationToken(): string {
  return document.querySelector('meta[name="creance-token"]')?.getAttribute('content') ?? '';
}

async function parse<T>(res: Response): Promise<T> {
  if (!res.ok) {
    const body: unknown = await res.json().catch(() => null);
    const message = body && typeof body === 'object' && 'error' in body ? body.error : null;
    throw new Error(typeof message === 'string' && message ? message : `HTTP ${res.status}`);
  }
  try {
    return (await res.json()) as T;
  } catch {
    throw new Error('API 返回了无法读取的 JSON');
  }
}

export async function apiGet<T>(path: string, signal?: AbortSignal): Promise<T> {
  return parse<T>(await (signal ? fetch(path, { signal }) : fetch(path)));
}

export async function apiPost<T, B = unknown>(path: string, body: B): Promise<T> {
  return parse<T>(await fetch(path, {
    method: 'POST',
    headers: { 'content-type': 'application/json', 'x-creance-token': mutationToken() },
    body: JSON.stringify(body),
  }));
}
