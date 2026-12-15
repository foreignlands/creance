// 统一本地 serve 客户端：GET/POST 的 JSON、错误展开与 mutation token 都在这里，
// 页面只消费 Rust 生成的类型，不各自拼 fetch。
export function mutationToken(): string {
  return document.querySelector('meta[name="creance-token"]')?.getAttribute('content') ?? '';
}

async function parse<T>(res: Response): Promise<T> {
  const json = (await res.json().catch(() => ({}))) as T & { error?: string };
  if (!res.ok) throw new Error(json.error ?? `HTTP ${res.status}`);
  return json;
}

/** `token: true` 用在也要令牌的 GET 上（安全检查的报告，F-181）。 */
export async function apiGet<T>(path: string, opts: { token?: boolean } = {}): Promise<T> {
  return parse<T>(
    await fetch(path, opts.token ? { headers: { 'x-creance-token': mutationToken() } } : undefined),
  );
}

export async function apiPost<T, B = unknown>(path: string, body: B): Promise<T> {
  return parse<T>(await fetch(path, {
    method: 'POST',
    headers: { 'content-type': 'application/json', 'x-creance-token': mutationToken() },
    body: JSON.stringify(body),
  }));
}
