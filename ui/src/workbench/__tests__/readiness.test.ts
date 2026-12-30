import { afterEach, describe, expect, it, vi } from 'vitest';
import { readFileSync } from 'node:fs';

class StubTerminal {
  static opened: StubTerminal[] = [];
  constructor() { StubTerminal.opened.push(this); }
  loadAddon = vi.fn();
  open = vi.fn();
  focus = vi.fn();
  write = vi.fn();
  dispose = vi.fn();
  onData = vi.fn();
  onResize = vi.fn();
  cols = 80;
  rows = 24;
}
class StubFit {
  fit = vi.fn();
  proposeDimensions = () => ({ cols: 80, rows: 24 });
}
class StubSocket {
  static CONNECTING = 0;
  static OPEN = 1;
  static opened: StubSocket[] = [];
  constructor(public url: string) { StubSocket.opened.push(this); }
  readyState = 1;
  close() { this.readyState = 3; }
  send = vi.fn();
  onmessage!: (e: { data: ArrayBuffer | string }) => void;
  onclose!: () => void;
  onopen!: () => void;
}
vi.mock('@xterm/xterm', () => ({ Terminal: StubTerminal }));
vi.mock('@xterm/addon-fit', () => ({ FitAddon: StubFit }));
vi.mock('@xterm/addon-webgl', () => ({ WebglAddon: class {} }));

const stopped = {
  onboarding_complete: true, applied: false, core_running: false, core_state: 'unknown',
  store_state: 'empty', nodes: 0, vm_state: 'stopped', up_in_flight: false,
  readiness: {
    label: '环境已停止', reason: '已有环境可以启动', rows: [], reminders: [],
    action: { id: 'start_environment', label: '启动环境' },
  },
};

// Exercise the production entry point with only the DOM surface it uses.
const summary = {
  action: 'up', run_id: 43, state: 'succeeded', phase: 'done', started_at: 1, finished_at: 2,
  next_step: '', retryable: false,
};

async function mount(status: () => Response, start?: () => Response, lookup?: () => Response, stored?: object, inspect?: () => Response | Promise<Response>) {
  vi.useFakeTimers();
  vi.resetModules();
  StubSocket.opened = [];
  StubTerminal.opened = [];
  const element = () => ({
    textContent: '', innerHTML: '', src: '', style: { display: 'none' }, hidden: false,
    setAttribute: vi.fn(), removeAttribute: vi.fn(),
    disabled: false, onclick: () => {}, addEventListener: vi.fn(), after: vi.fn(),
    classList: { add: vi.fn(), remove: vi.fn(), toggle: vi.fn() },
    replaceChildren: vi.fn(), append: vi.fn(), prepend: vi.fn(), focus: vi.fn(), children: [],
    value: '',
  });
  const elements: Record<string, ReturnType<typeof element>> = {};
  const get = (id: string) => elements[id] ??= element();
  get('network-page').hidden = true;
  const buttons: ReturnType<typeof element>[] = [];
  const history = element();
  const inputs: ReturnType<typeof element>[] = [];
  vi.stubGlobal('getComputedStyle', () => ({getPropertyValue: () => ''}));
  vi.stubGlobal('window', { addEventListener: vi.fn(), confirm: vi.fn(() => true) });
  const saved = new Map<string, string>();
  if (stored) saved.set('creance-operation', JSON.stringify(stored));
  vi.stubGlobal('sessionStorage', {
    getItem: (k: string) => saved.get(k) ?? null,
    setItem: (k: string, value: string) => saved.set(k, value),
    removeItem: (k: string) => saved.delete(k),
  });
  vi.stubGlobal('document', {
    getElementById: get, addEventListener: vi.fn(),
    createElement: (tag: string) => {
      if (tag === 'details') return history;
      const item = element();
      if (tag === 'button') buttons.push(item);
      if (tag === 'input') inputs.push(item);
      return item;
    },
    querySelectorAll: () => buttons, querySelector: () => ({ getAttribute: () => 'token' }),
  });
  const fetch = vi.fn(async (path: string, _options?: RequestInit) => {
    switch (path) {
      case '/api/status': return status();
      case '/api/up': return start?.() ?? Response.json({ accepted: true, run_id: 43 }, { status: 202 });
      case '/api/events': return Response.json({ events: [{ action: 'up', run_id: 43, ok: true }] });
      case '/api/operations/up/43': return lookup?.() ?? Response.json(summary);
      case '/api/operations': return Response.json({ operations: [
        { ...summary, run_id: 91, started_at: 1700000100, finished_at: 1700000101 },
        { ...summary, action: 'stop', run_id: 87, state: 'unknown', started_at: 1700000000, finished_at: undefined },
      ] });
      case '/api/agents': return Response.json([{ id: 'test', kind: 'cli', name: 'Test', note: '', installable: true, updatable: true },
        { id: 'opencode', kind: 'cli', name: 'OpenCode CLI', note: '', installable: true, updatable: true },
        { id: 'opencode-desktop', kind: 'desktop', name: 'OpenCode Desktop', note: '', installable: true, updatable: false },
        { id: 'terminal', kind: 'cli', name: '终端', note: '', installable: false },
        { id: 'claude-code', name: 'Claude', kind: 'cli', installable:true },
        { id: 'codex', name: 'Codex', kind: 'cli', installable:true },
        { id: 'native', kind: 'desktop', name: 'Native', note: '', installable: true, updatable: false },
        { id: 'web', kind: 'web', name: 'Browser', note: '', installable: false },
        { id: 'manual', kind: 'desktop', name: 'Manual', note: '', installable: false }]);
      case '/api/agents/detect': return Response.json({ installed: true });
      case '/api/desktop/components': return inspect?.() ?? Response.json(inventory);
      case '/api/nodes': return Response.json([]);
      default: throw Error(path);
    }
  });
  vi.stubGlobal('fetch', fetch);
  await import('../../legacy/workbench-app.js');
  await vi.advanceTimersByTimeAsync(0);
  return { get, fetch, history, inputs, actions: () => buttons.filter(b => !b.hidden) };
}

afterEach(async () => {
  vi.useRealTimers();
  // openTerm lazy-loads its renderer. Keep the DOM until its handlers settle.
  if (StubTerminal.opened.length) await vi.dynamicImportSettled();
  vi.unstubAllGlobals();
});

const running = () => Response.json({...stopped, vm_state:'running', instance:'guest'});
const inventory = {
  revision:'checked', display:'outdated', desktop_open:false, installer:'current', can_update:true, message:'可以更新',
  apps:[{id:'native', source:'managed', installed:true, version:'1.2', updatable:true},
    {id:'manual',source:'system', installed:true, version:null, updatable:false}],
};
const componentsPath = '/api/desktop/components';

describe('OpenCode local models', () => {
  const catalog = {
    runtime: false, selected: '', runtime_cached_mib:0,
    models: [{id:'small', name:'Small <chat>', size:'约 1.9 GB', installed:false, acceleration:'未加载'}],
  };
  const installed = {
    ...catalog, runtime:true, models:[{...catalog.models[0], installed:true}],
  };
  const selected = {
    ...installed, selected:'small', models:[{...installed.models[0], acceleration:'GPU · 1.6 GiB 显存'}],
  };
  const action = (get:Awaited<ReturnType<typeof mount>>['get']) => () =>
    get('models-list').addEventListener.mock.calls[0][1]({target:{closest:()=>({dataset:{model:'small'}})}});

  const codePath = '/api/local-models/code';
  const adoptPath = '/api/local-models/adopt';
  const folder = '~/Creance/proposal-' + '9'.repeat(24);
  const first = {name:'solution.py', diff:'-return 0\n+return "<img src=x>"', sha256:'1'.repeat(64)};
  const second = {name:'tests.py', diff:'+assert total([]) == 0', sha256:'2'.repeat(64)};
  const receipt = {folder, changes:[first,second], edits:2, gpu_mib:5150};
  const host = {total_mib:12227, free_mib:9554, runtime:false, weight:false, cached_mib:0, busy:false, recommendation:'建议使用 Qwen2.5 7B'};
  const probe = '/api/local-models/host/status';
  const install = '/api/local-models/host/install';

  it('checks private bytes only on request, without a guest, install, or silent success', async () => {
    const {get,fetch} = await mount(() => Response.json(stopped));
    const verify = get('host-verify');
    const receipt = get('host-review');
    const requests = () => fetch.mock.calls.filter(([path]) => path === '/api/local-models/host/verify');
    fetch.mockResolvedValueOnce(Response.json({...host,weight:true,runtime:true}));
    await get('host-check').onclick();
    expect(get('host-weight').textContent).toContain('文件大小匹配');
    expect(requests()).toHaveLength(0);
    for (const [result, text] of [['missing','未找到'],['partial','缓存'],['verified','SHA-256 一致'],['mismatch','不符'],['unknown','无法确认']]) {
      fetch.mockResolvedValueOnce(Response.json(result));
      const pending = verify.onclick();
      expect(verify.disabled).toBe(true);
      expect(get('host-check').disabled).toBe(true);
      await verify.onclick();
      await pending;
      expect(receipt.textContent).toContain(text);
      expect(get('host-weight').textContent).not.toContain('未校验');
      expect(get('host-note').textContent).toContain(host.recommendation);
      expect(verify.disabled).toBe(false);
    }
    expect(requests()).toHaveLength(5);
    expect(requests()[0][1]).toEqual(expect.objectContaining({method:'POST',body:'{}',headers:expect.objectContaining({'x-creance-token':'token'})}));
    fetch.mockResolvedValueOnce(Response.json(host));
    await get('host-check').onclick();
    expect(receipt.textContent).toBe('');
    expect(fetch.mock.calls.some(([path]) => path === install)).toBe(false);
  });

  it('requires an explicit loopback port, never persists or silently falls back to direct', async () => {
    const {get,fetch} = await mount(() => Response.json(stopped));
    fetch.mockResolvedValueOnce(Response.json(host));
    await get('host-check').onclick();
    const requests = () => fetch.mock.calls.filter(([path]) => path === install);
    const proxy = get('host-loopback') as ReturnType<typeof get> & {checked:boolean};
    proxy.checked=true;
    const port=get('host-port');
    for (const invalid of ['', '0','65536','1e2', '7897.1','abcd', '127.0.0.1:8080']) {
      port.value=invalid;
      await get('host-install').onclick();
      expect(get('host-note').textContent).toContain(host.recommendation);
      expect(get('host-port-error').textContent).toContain('端口');
      expect(port.setAttribute).toHaveBeenLastCalledWith('aria-invalid','true');
    }
    expect(requests()).toHaveLength(0);
    port.value='18789';
    port.addEventListener.mock.calls.find(([name]) => name === 'input')![1]();
    expect(get('host-port-error').textContent).toBe('');
    expect(port.setAttribute).toHaveBeenLastCalledWith('aria-invalid','false');
    vi.mocked(window.confirm).mockReturnValueOnce(false);
    await get('host-install').onclick();
    expect(window.confirm).toHaveBeenCalledWith(expect.stringContaining('127.0.0.1:18789'));
    expect(get('host-note').textContent).toContain(host.recommendation);
    expect(get('host-port-error').textContent).toBe('');
    expect(requests()).toHaveLength(0);
    fetch.mockResolvedValueOnce(Response.json({error:'proxy unavailable'}, {status:409}));
    await get('host-install').onclick();
    expect(requests()).toHaveLength(1);
    expect(requests()[0][1]?.body).toBe(JSON.stringify({route:'loopback',port:18789}));
    expect(get('host-note').textContent).toContain('proxy unavailable');
    expect(get('host-install').hidden).toBe(true);
  });

  it('prepares the host without a guest and only after a separate explicit consent', async () => {
    const html = readFileSync(new URL('../../../index.html', import.meta.url), 'utf8');
    expect(html).toMatch(/<\/fieldset>\s*<details id="code-trial"[\s\S]*?id="host-check"[\s\S]*?id="host-install"[^>]*hidden/);
    const {get,fetch} = await mount(() => Response.json(stopped));
    expect(get('code-controls').hidden).toBe(true);
    expect(get('code-empty').hidden).toBe(false);
    const requests = () => fetch.mock.calls.filter(([path]) => path.startsWith('/api/local-models/host/'));
    await vi.advanceTimersByTimeAsync(60000);
    expect(requests()).toHaveLength(0);
    fetch.mockResolvedValueOnce(Response.json(host));
    await get('host-check').onclick();
    expect(requests()[0]).toEqual([probe,expect.objectContaining({method:'POST',body:'{}',headers:expect.objectContaining({'x-creance-token':'token'})})]);
    for (const text of ['9554','12227']) expect(get('host-memory').textContent).toContain(text);
    expect(get('host-note').textContent).toContain(host.recommendation);
    expect(get('host-install').hidden).toBe(false);
    vi.mocked(window.confirm).mockReturnValueOnce(false);
    await get('host-install').onclick();
    for (const part of ['主机网络','1.76 GB','4.68 GB','~/.local/share/creance/gpu']) {
      expect(window.confirm).toHaveBeenCalledWith(expect.stringContaining(part));
    }
    expect(requests()).toHaveLength(1);
    let finish!: (response:Response)=>void, finishRead!: (response:Response)=>void;
    fetch.mockImplementationOnce(() => new Promise(resolve => { finish=resolve; }));
    const pending = get('host-install').onclick();
    expect(get('host-install').disabled).toBe(true);
    await get('host-install').onclick();
    expect(requests()).toHaveLength(2);
    expect(requests()[1]).toEqual([install,expect.objectContaining({method:'POST',body:JSON.stringify({route:'direct'}),headers:expect.objectContaining({'x-creance-token':'token'})})]);
    fetch.mockResolvedValueOnce(Response.json({...host,busy:true,cached_mib:123}));
    await get('host-check').onclick();
    expect(get('host-note').textContent).toContain('123 MiB');
    fetch.mockImplementationOnce(() => new Promise(resolve => { finishRead=resolve; }));
    const late = get('host-check').onclick();
    finish(Response.json({...host,runtime:true,weight:true}));
    await pending;
    finishRead(Response.json({...host,busy:true,cached_mib:321}));
    await late;
    expect(get('host-note').textContent).not.toContain('321 MiB');
    expect(get('host-install').hidden).toBe(true);
    expect(get('host-runtime').textContent).toContain('已找到');
    expect(get('host-weight').textContent).toContain('已找到');
    expect(requests().map(([path]) => path)).toEqual([probe,install,probe,probe]);
  });

  it('never installs on unsupported or ambiguous status and requires explicit recheck after disconnect', async () => {
    const {get,fetch} = await mount(running);
    expect(get('code-controls').hidden).toBe(false);
    for (const status of [{...host,total_mib:0,free_mib:0},{...host,busy:true},{...host,free_mib:999999},{}]) {
      fetch.mockResolvedValueOnce(Response.json(status));
      await get('host-check').onclick();
      expect(get('host-install').hidden).toBe(true);
      await get('host-install').onclick();
    }
    expect(window.confirm).not.toHaveBeenCalled();
    fetch.mockResolvedValueOnce(Response.json({...host,runtime:true,cached_mib:30}));
    await get('host-check').onclick();
    fetch.mockRejectedValueOnce(new Error('network'));
    await get('host-install').onclick();
    expect(get('host-note').textContent).toContain('重新检查');
    expect(get('host-install').hidden).toBe(true);
    await vi.advanceTimersByTimeAsync(60000);
    expect(fetch.mock.calls.filter(([url]) => url === install)).toHaveLength(1);
  });

  it('requires a task and explicit host GPU consent, protects the source and leaves the chat selection alone', async () => {
    const html = readFileSync(new URL('../../../index.html', import.meta.url), 'utf8');
    const trial = html.match(/<details id="code-trial"[^>]*>[\s\S]*?<\/details>/)?.[0] ?? '';
    expect(trial).toContain('GPU 编程试用');
    expect(trial).not.toMatch(/<details[^>]*\sopen\b/);
    expect(trial).toMatch(/<textarea[^>]*id="code-task"[^>]*required/);
    for (const label of ['OpenCode CLI','~/Creance','Python','code-files','code-run','code-result']) {
      expect(trial).toContain(label);
    }
    const {get,fetch} = await mount(running);
    fetch.mockResolvedValueOnce(Response.json(selected));
    await get('models-toggle').onclick();
    const run = get('code-run').onclick;
    get('code-task').value = '   ';
    await run();
    expect(window.confirm).not.toHaveBeenCalled();
    expect(get('code-result').textContent).toContain('任务');
    const task = '修正函数处理重复项的方式';
    get('code-task').value = task;
    get('code-files').value = ' solution.py\n\n tests.py ';
    vi.mocked(window.confirm).mockReturnValueOnce(false);
    await run();
    for (const label of ['guest','Linux','NVIDIA','Ollama','Qwen2.5 7B','SSH','副本','solution.py','tests.py']) {
      expect(window.confirm).toHaveBeenCalledWith(expect.stringContaining(label));
    }
    expect(fetch.mock.calls.some(([url]) => url === codePath)).toBe(false);
    expect(get('code-task').value).toBe(task);
    let finish!: (response:Response) => void;
    fetch.mockImplementationOnce(() => new Promise(resolve => { finish=resolve; }));
    const pending = run();
    await run();
    await get('models-refresh').onclick();
    await action(get)();
    expect(get('models-controls').disabled).toBe(true);
    expect(fetch.mock.calls.filter(([u]) => u === codePath)).toEqual([[codePath,expect.objectContaining({
      method:'POST', headers:expect.objectContaining({'x-creance-token':'token'}), body:JSON.stringify({instance:'guest',files:['solution.py','tests.py'], task}),
    })]]);
    const logEntries = get('log').prepend.mock.calls.length;
    finish(Response.json(receipt));
    await pending;
    expect(get('code-task').value).toBe('');
    expect(get('models-controls').disabled).toBe(false);
    expect(get('models-current').textContent).toBe('Small <chat>');
    expect(fetch.mock.calls.some(([url]) => url.endsWith('/select'))).toBe(false);
    const result = get('code-result').textContent;
    for (const text of [receipt.folder,'5150 MiB','2 次','未运行测试']) expect(result).toContain(text);
    expect(get('log').prepend.mock.calls.length).toBe(logEntries);
  });

  it('renders untrusted diffs as text, verifies one selected file and never adopts twice', async () => {
    const {get,fetch,actions} = await mount(running);
    const created = vi.spyOn(document, 'createElement');
    get('code-files').value='solution.py\ntests.py';
    get('code-task').value='Fix the total';
    fetch.mockResolvedValueOnce(Response.json(receipt));
    await get('code-run').onclick();
    const previews = created.mock.calls.flatMap(([tag],i) => tag==='pre' ? [created.mock.results[i].value] : []);
    expect(previews.map(item=>item.textContent)).toEqual([first.diff,second.diff]);
    expect(previews.every(item=>!item.innerHTML)).toBe(true);
    const choices = actions().filter(item => item.textContent==='采纳为新副本');
    expect(choices).toHaveLength(2);
    const adopt = choices[1].onclick;
    vi.mocked(window.confirm).mockReturnValueOnce(false);
    await adopt();
    expect(fetch.mock.calls.some(([url])=>url===adoptPath)).toBe(false);
    for (const part of ['guest','tests.py','不覆盖']) {
      expect(window.confirm).toHaveBeenCalledWith(expect.stringContaining(part));
    }
    let finish!: (response:Response)=>void;
    fetch.mockImplementationOnce(() => new Promise(resolve => { finish=resolve; }));
    const pending = adopt();
    expect(choices[1].disabled).toBe(true);
    await adopt();
    const file = '~/Creance/accepted-'+'9'.repeat(24)+'-tests.py';
    finish(Response.json({file}));
    await pending;
    await adopt();
    expect(fetch.mock.calls.filter(([url])=>url===adoptPath)).toEqual([[adoptPath,expect.objectContaining({
      method:'POST',headers:expect.objectContaining({'x-creance-token':'token'}),
      body:JSON.stringify({instance:'guest',folder,name:second.name,sha256:second.sha256}),
    })]]);
    expect(choices[1].disabled).toBe(true);
    expect(choices[0].disabled).toBe(false);
    expect(created.mock.results.some(item=>item.value.textContent.includes(file))).toBe(true);
    const other = '~/Creance/accepted-'+'4'.repeat(24)+'-solution.py';
    fetch.mockResolvedValueOnce(Response.json({file:other}));
    await choices[0].onclick();
    expect(created.mock.results.some(item=>item.value.textContent.includes('未确认'))).toBe(true);
    expect(get('log').prepend).not.toHaveBeenCalled();
  });

  it('clears private previews when the guest changes and ignores delayed adoption receipts', async () => {
    let instance='A', finish!: (response:Response)=>void;
    const {get,fetch,actions} = await mount(() => Response.json({...stopped,vm_state:'running',instance}));
    get('code-task').value='Create from scratch';
    fetch.mockResolvedValueOnce(Response.json({...receipt,changes:[first]}));
    await get('code-run').onclick();
    const adopt = actions().find(item=>item.textContent==='采纳为新副本')!.onclick;
    fetch.mockImplementationOnce(() => new Promise(resolve => { finish=resolve; }));
    get('code-changes').replaceChildren.mockClear();
    const pending = adopt();
    instance='B';
    await vi.advanceTimersByTimeAsync(5000);
    expect(get('code-changes').replaceChildren).toHaveBeenCalledWith();
    finish(Response.json({file:'~/Creance/accepted-'+'4'.repeat(24)+'-solution.py'}));
    await pending;
    await adopt();
    expect(fetch.mock.calls.filter(([url])=>url===adoptPath)).toHaveLength(1);
    expect(get('code-result').textContent).toBe('');
    expect(get('code-controls').disabled).toBe(false);
  });

  it('accepts an empty source, rejects missing proof, and clears submitted tasks even after an error', async () => {
    const {get,fetch} = await mount(running);
    fetch.mockResolvedValueOnce(Response.json(catalog));
    await get('models-toggle').onclick();
    const invalid = [{...receipt,edits:0},{...receipt,gpu_mib:0},{...receipt,folder:'other.py'}, {},
      {...receipt,changes:[]}, {...receipt,changes:[first,first]}, {...receipt,changes:[second]},
      {...receipt,changes:[{...first,sha256:'x'}]}, {...receipt,changes:[{...first,diff:null}]}];
    for (const bad of invalid) {
      get('code-task').value = '写一个求和函数';
      fetch.mockResolvedValueOnce(Response.json(bad));
      await get('code-run').onclick();
      expect(JSON.parse(String(fetch.mock.calls.at(-1)?.[1]?.body))).toEqual({instance:'guest',files:[],task:'写一个求和函数'});
      expect(get('code-result').textContent).toContain('未确认');
      expect(get('code-task').value).toBe('');
    }
    get('code-task').value = '另一个任务';
    fetch.mockResolvedValueOnce(Response.json({error:'请安装 OpenCode CLI'},{status:409}));
    await get('code-run').onclick();
    expect(get('code-result').textContent).toContain('请安装 OpenCode CLI');
    expect(get('code-task').value).toBe('');
    expect(get('log').prepend).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(10000);
    expect(fetch.mock.calls.filter(([url]) => url === codePath)).toHaveLength(invalid.length + 1); // Invalid receipts and the explicit CLI failure.
  });

  it('requires a known instance and binds consent to the displayed guest even when the service changes during confirmation', async () => {
    let instance = '';
    const {get,fetch} = await mount(() => Response.json({...stopped,vm_state:'running',instance}));
    fetch.mockResolvedValueOnce(Response.json(catalog));
    await get('models-toggle').onclick();
    get('code-task').value = 'task';
    await get('code-run').onclick();
    expect(window.confirm).not.toHaveBeenCalled();
    expect(fetch.mock.calls.some(([url]) => url === codePath)).toBe(false);
    expect(get('code-result').textContent).toContain('实例');

    instance = 'guest-A';
    await vi.advanceTimersByTimeAsync(5000);
    fetch.mockResolvedValueOnce(Response.json(catalog));
    await get('models-toggle').onclick();
    get('code-task').value = 'new task';
    vi.mocked(window.confirm).mockImplementationOnce(() => { instance = 'guest-B'; return true; });
    fetch.mockResolvedValueOnce(Response.json({error:'实例已切换'}, {status:409}));
    await get('code-run').onclick();
    expect(window.confirm).toHaveBeenCalledWith(expect.stringContaining('guest-A'));
    expect(JSON.parse(String(fetch.mock.calls.at(-1)?.[1]?.body))).toEqual({instance:'guest-A',files:[],task:'new task'});
    expect(get('code-result').textContent).toContain('实例已切换');
    expect(get('code-task').value).toBe('');
    await vi.advanceTimersByTimeAsync(5000);
    expect(fetch.mock.calls.filter(([url]) => url === codePath)).toHaveLength(1);
  });

  it('discards private fields on guest change and never applies a late receipt to the next guest', async () => {
    let instance = 'first', finish!: (response:Response)=>void;
    const {get,fetch} = await mount(() => Response.json({...stopped,vm_state:'running',instance}));
    fetch.mockResolvedValueOnce(Response.json(catalog));
    await get('models-toggle').onclick();
    get('code-files').value = 'source.py';
    get('code-task').value = 'first task';
    fetch.mockImplementationOnce(() => new Promise(resolve => { finish=resolve; }));
    const pending = get('code-run').onclick();
    instance = 'second';
    await vi.advanceTimersByTimeAsync(5000);
    expect(get('code-files').value).toBe('');
    expect(get('code-task').value).toBe('');
    get('code-task').value = 'new draft';
    finish(Response.json(receipt));
    await pending;
    expect(get('code-task').value).toBe('new draft');
    expect(get('code-result').textContent).toBe('');
  });

  it('loads only when opened, displays measured acceleration and clears it on guest changes', async () => {
    const html = readFileSync(new URL('../../../index.html', import.meta.url), 'utf8');
    for (const id of ['toggle','list','refresh','controls','message','current','cli','desktop','restore']) {
      expect(html).toContain(`id="models-${id}"`);
    }
    let active = false;
    const {get,fetch} = await mount(() => active ? running() : Response.json(stopped));
    expect(get('models-toggle').disabled).toBe(true);
    active = true;
    await vi.advanceTimersByTimeAsync(10000);
    const reads = () => fetch.mock.calls.filter(([url]) => url==='/api/local-models/status');
    expect(reads()).toHaveLength(0);
    fetch.mockResolvedValueOnce(Response.json(selected));
    await get('models-toggle').onclick();
    expect(reads()[0][1]).toMatchObject({method:'POST',body:'{}',headers:{'x-creance-token':'token'}});
    expect(get('models-current').textContent).toContain('Small <chat>');
    expect(get('models-list').innerHTML).toContain('Small &lt;chat&gt;');
    expect(get('models-list').innerHTML).toContain('GPU · 1.6 GiB 显存');
    expect(get('models-list').innerHTML).toContain('重新加载');
    expect(get('models-list').innerHTML).not.toContain('<chat>');
    await vi.advanceTimersByTimeAsync(10000);
    expect(reads()).toHaveLength(1);
    active = false;
    await vi.advanceTimersByTimeAsync(5000);
    expect(get('models-list').innerHTML).toBe('');
    expect(get('models-current').textContent).not.toContain('Small');
  });

  it('confirms a download, suppresses duplicate requests, then switches and restores without auto-launch', async () => {
    const {get,fetch} = await mount(running);
    const click = action(get);
    fetch.mockResolvedValueOnce(Response.json(catalog));
    await get('models-toggle').onclick();
    expect(get('models-list').innerHTML).toContain('data-model="small"');
    vi.mocked(window.confirm).mockReturnValueOnce(false);
    await click();
    expect(window.confirm).toHaveBeenCalledWith(expect.stringMatching(/1\.9 GB[\s\S]*Ollama/));
    expect(fetch.mock.calls.some(([path])=>path==='/api/local-models/install')).toBe(false);
    let finish!: (r:Response) => void;
    fetch.mockImplementationOnce(() => new Promise(resolve => { finish=resolve; }));
    const pending = click();
    await click();
    await get('models-refresh').onclick();
    expect(get('models-controls').disabled).toBe(true);
    expect(fetch.mock.calls.filter(([p])=>p==='/api/local-models/install')).toHaveLength(1);
    const fallback = fetch.getMockImplementation()!;
    let runtimeReady = false;
    fetch.mockImplementation(async (path, options) => path === '/api/local-models/status'
      ? Response.json(runtimeReady ? installed : {...catalog, runtime_cached_mib: 41})
      : fallback(path, options));
    await vi.advanceTimersByTimeAsync(12000);
    expect(get('models-message').textContent).toContain('41 MiB');
    runtimeReady = true;
    await vi.advanceTimersByTimeAsync(12000);
    fetch.mockImplementation(fallback);
    expect(get('models-message').textContent).toContain('校验');
    finish(Response.json(installed));
    await pending;
    expect(get('models-controls').disabled).toBe(false);
    expect(get('models-list').innerHTML).toContain('切换');
    expect(get('models-restore').hidden).toBe(true);
    fetch.mockResolvedValueOnce(Response.json(selected));
    await click();
    expect(get('models-restore').hidden).toBe(false);
    expect(get('models-current').textContent).toContain('Small');
    fetch.mockResolvedValueOnce(Response.json(installed));
    await get('models-restore').onclick();
    expect(get('models-restore').hidden).toBe(true);
    expect(fetch.mock.calls.filter(([p])=>p.startsWith('/api/local-models/')).map(([p,o])=>[p,o?.body])).toEqual([
      ['/api/local-models/status','{}'], ['/api/local-models/install','{"id":"small"}'],
      ['/api/local-models/status','{}'], ['/api/local-models/status','{}'],
      ['/api/local-models/select','{"id":"small"}'], ['/api/local-models/select','{"id":""}'],
    ]);
    expect(fetch.mock.calls.some(([p])=>p.startsWith('/api/agents/'))).toBe(false);
  });

  it('offers installation or restoration if the selected model loses its runtime', async () => {
    const {get,fetch} = await mount(running);
    fetch.mockResolvedValueOnce(Response.json({...installed, selected:'small', runtime:false}));
    await get('models-toggle').onclick();
    expect(get('models-cli').disabled).toBe(true);
    expect(get('models-desktop').disabled).toBe(true);
    expect(get('models-restore').hidden).toBe(false);
    expect(get('models-list').innerHTML).toContain('安装 Ollama');
    fetch.mockResolvedValueOnce(Response.json(selected));
    await action(get)();
    expect(window.confirm).toHaveBeenCalledWith(expect.stringContaining('1.8 GB'));
    expect(fetch.mock.calls.at(-1)?.[0]).toBe('/api/local-models/install');
    expect(get('models-desktop').disabled).toBe(false);
    fetch.mockResolvedValueOnce(Response.json(selected));
    await action(get)();
    expect(fetch.mock.calls.at(-1)?.[0]).toBe('/api/local-models/select');
  });

  it('does not claim selection on mismatched responses or retry after failure', async () => {
    const {get,fetch} = await mount(running);
    fetch.mockResolvedValueOnce(Response.json(installed));
    await get('models-toggle').onclick();
    fetch.mockResolvedValueOnce(Response.json(installed));
    await action(get)();
    expect(get('models-message').textContent).toContain('未确认');
    expect(get('models-list').innerHTML).toBe('');
    fetch.mockResolvedValueOnce(Response.json({error:'磁盘空间不足'},{status:409}));
    await get('models-refresh').onclick();
    expect(get('models-message').textContent).toContain('磁盘空间不足');
    await vi.advanceTimersByTimeAsync(5000);
    expect(fetch.mock.calls.filter(([p])=>p.endsWith('/select'))).toHaveLength(1);
    expect(get('models-launch').hidden).toBe(false);
    expect(get('models-restore').hidden).toBe(false);
    expect(get('models-desktop').disabled).toBe(true);
    fetch.mockResolvedValueOnce(Response.json(installed));
    await get('models-restore').onclick();
    expect(fetch.mock.calls.at(-1)?.[1]?.body).toBe('{"id":""}');
  });

  it('ignores delayed results from the previous guest and reuses explicit application launch actions', async () => {
    let instance = 'first', finish!: (r:Response)=>void;
    const {get,fetch} = await mount(() => Response.json({...stopped,vm_state:'running',instance}));
    fetch.mockImplementationOnce(() => new Promise(resolve => { finish=resolve; }));
    const old = get('models-toggle').onclick();
    instance = 'second';
    await vi.advanceTimersByTimeAsync(5000);
    fetch.mockResolvedValueOnce(Response.json({...selected,models:[{...selected.models[0],acceleration:'CPU'}]}));
    await get('models-toggle').onclick();
    finish(Response.json(selected));
    await old;
    expect(get('models-list').innerHTML).toContain('CPU');
    expect(get('models-list').innerHTML).not.toContain('GPU');
    fetch.mockResolvedValueOnce(Response.json({installed:true})).mockResolvedValueOnce(Response.json({ok:true}))
      .mockResolvedValueOnce(Response.json({ok:true}));
    await get('models-desktop').onclick();
    expect(fetch).toHaveBeenCalledWith('/api/agents/launch-desktop',expect.objectContaining({body:'{"id":"opencode-desktop","instance":"second"}'}));
    vi.stubGlobal('WebSocket', StubSocket);
    vi.stubGlobal('location',{host:'fixture',protocol:'http:'});
    await get('models-cli').onclick();
    expect(StubSocket.opened).toHaveLength(1);
    expect(StubSocket.opened[0].url).toContain('opencode');
  });
});

describe('guest components and desktop applications', () => {
  it('refreshes service inventory after same-instance upgrade and rollback, refusing conflicting results', async () => {
    let installer = 'legacy';
    const snapshot = () => Response.json({...inventory,installer,
      apps: inventory.apps.map(a => ({...a, updatable: a.updatable && installer === 'current'}))});
    const {get,fetch} = await mount(running,undefined,undefined,undefined,snapshot);
    for (installer of ['current','legacy']) {
      fetch.mockClear().mockResolvedValueOnce(Response.json(installer));
      await get('verify-service').onclick();
      expect(fetch.mock.calls.map(([path]) => path)).toEqual(['/api/desktop/verify-installer',componentsPath]);
      expect(get('service-guide').hidden).toBe(installer === 'current');
      expect(get('verify-result').textContent).toContain(installer === 'current' ? '当前版服务已响应' : '旧版服务已响应');
    }
    for (const next of [snapshot(),new Response('',{status:500})]) {
      fetch.mockResolvedValueOnce(Response.json('current')).mockResolvedValueOnce(next);
      await get('verify-service').onclick();
      expect(get('verify-result').textContent).toContain('重新核验');
      expect(get('verify-result').textContent).not.toContain('已响应');
    }
  });

  it('reattaches to a live guest on demand without launching, creating or storing a session', async () => {
    const {get,fetch} = await mount(running,undefined,undefined,undefined,
      () => Response.json({...inventory,desktop_open:true}));
    expect(get('desk-card').style.display).toBe('none');
    const resume = get('desktop-resume');
    expect(resume.hidden).toBe(false);
    fetch.mockClear().mockResolvedValueOnce(Response.json({open:true,instance:'guest'}));
    await Promise.all([resume.onclick(),resume.onclick()]);
    expect(fetch).toHaveBeenCalledTimes(1);
    expect(fetch).toHaveBeenCalledWith('/api/desktop/status',expect.objectContaining({
      headers:expect.objectContaining({'x-creance-token':'token'}),cache:'no-store',
    }));
    expect(get('desk-frame').src).toBe('desktop.html#instance=guest');
    expect(get('desktop-page').hidden).toBe(false);
    expect(get('shortcuts').innerHTML).not.toContain('最近使用');
  });

  it('does not create a replacement desktop when the live status is stale or uncertain', async () => {
    for (const result of [{open:false,instance:'guest'},{open:true,instance:'other'},{open:'yes',instance:'guest'}]) {
      const {get,fetch} = await mount(running,undefined,undefined,undefined,
        () => Response.json({...inventory,desktop_open:true}));
      fetch.mockClear().mockResolvedValueOnce(Response.json(result));
      await get('desktop-resume').onclick();
      expect(get('desk-card').style.display).toBe('none');
      expect(fetch).toHaveBeenCalledTimes(1);
      expect(get('desktop-resume').hidden).toBe(true);
      expect(get('component-detail').textContent).toContain('重新检查');
    }
  });

  it('guards old guests with no native installer without hiding installed applications', async () => {
    const {get,fetch} = await mount(running,undefined,undefined,undefined,
      () => Response.json({...inventory,desktop_open:null,installer:'unavailable',apps:[
        {...inventory.apps[0],installed:false,source:'absent',updatable:false,version:null},inventory.apps[1]]}));
    expect(get('desktop-resume').hidden).toBe(true);
    expect(get('installer-detail').textContent).toContain('安装服务');
    expect(get('run-manual').textContent).toBe('打开');
    expect(get('run-native').textContent).not.toBe('安装');
    fetch.mockResolvedValueOnce(Response.json({installed:false}));
    await get('agent-list').addEventListener.mock.calls[0][1]({target:{closest:()=>({dataset:{id:'native'}})}});
    expect(get('result-native').textContent).toContain('安装服务');
    expect(fetch.mock.calls.some(([p]) => p.endsWith('/install'))).toBe(false);
  });

  it('reads only once per running guest, never on stopped guests or every status poll', async () => {
    let active = false;
    const {get,fetch} = await mount(() => active ? running() : Response.json(stopped));
    expect(get('component-check').disabled).toBe(true);
    await vi.advanceTimersByTimeAsync(5000);
    expect(fetch.mock.calls.some(([path]) => path === componentsPath)).toBe(false);
    active = true;
    await vi.advanceTimersByTimeAsync(15000);
    expect(fetch.mock.calls.filter(([path]) => path === componentsPath)).toHaveLength(1);
    expect(get('component-update').hidden).toBe(false);
    expect(get('source-native').textContent).toMatch(/管理.*1\.2/);
    expect(get('source-manual').textContent).toContain('系统');
    expect(get('update-manual').hidden).toBe(true);
    active = false;
    await vi.advanceTimersByTimeAsync(5000);
    expect(get('source-native').textContent).toBe('');
    expect(get('component-update').hidden).toBe(true);
  });

  it('discards a late inventory after stopping a guest', async () => {
    let active = true, finish!: (r:Response) => void;
    const {get} = await mount(() => active ? running() : Response.json(stopped),
      undefined,undefined,undefined,() => new Promise(resolve => { finish=resolve; }));
    active = false;
    await vi.advanceTimersByTimeAsync(5000);
    finish(Response.json(inventory));
    await vi.advanceTimersByTimeAsync(0);
    expect(get('component-check').disabled).toBe(true);
    expect(get('update-native').hidden).toBe(true);
    expect(get('source-native').textContent).toBe('');
  });

  it('allows guest-approved repair even if the installed helper cannot currently run', async () => {
    const {get,fetch} = await mount(running,undefined,undefined,undefined,
      () => Response.json({...inventory,display:'unavailable'}));
    expect(get('component-update').hidden).toBe(false);
    fetch.mockResolvedValueOnce(Response.json({...inventory,display:'unavailable',can_update:false}));
    await get('component-check').onclick();
    expect(get('component-update').hidden).toBe(true);
  });

  it('detaches a previous desktop after an unknown status and instance switch without closing the new guest', async () => {
    let instance = 'first';
    const {get, fetch} = await mount(() => Response.json({...stopped, vm_state:instance ? 'running' : 'unknown',instance}));
    fetch.mockResolvedValueOnce(Response.json({ok:true}));
    await get('nav-desktop').onclick();
    expect(get('desk-frame').src).toBe('desktop.html#instance=first');
    instance = '';
    await vi.advanceTimersByTimeAsync(5000);
    expect(get('desk-card').style.display).toBe('');
    instance = 'second';
    await vi.advanceTimersByTimeAsync(5000);
    expect(get('desk-frame').src).toBe('about:blank');
    expect(get('desk-card').style.display).toBe('none');
    await get('btn-close-desk').onclick();
    expect(fetch.mock.calls.some(([path]) => path.endsWith('/close'))).toBe(false);
  });

  it('drops late close results from a previous guest and inspects the next guest once', async () => {
    let instance = 'first', finish!: (r:Response) => void;
    const {get,fetch} = await mount(() => Response.json({...stopped, vm_state:'running',instance}));
    fetch.mockResolvedValueOnce(Response.json({ok:true}));
    await get('nav-desktop').onclick();
    fetch.mockImplementationOnce(() => new Promise(resolve => { finish=resolve; }));
    const pending = get('btn-close-desk').onclick();
    expect(fetch.mock.calls.at(-1)?.[1]?.body).toBe('{"instance":"first"}');
    instance = 'second';
    await vi.advanceTimersByTimeAsync(5000);
    get('desk-card').style.display = '';
    finish(Response.json({ok:true}));
    await pending;
    expect(get('desk-card').style.display).toBe('');
    expect(fetch.mock.calls.filter(([path]) => path===componentsPath)).toHaveLength(2);
  });

  it('requires confirmation and checked revision, serializes updates and leaves the live frame intact', async () => {
    const {get,fetch} = await mount(running);
    const update = get('component-update');
    const frame = get('desk-frame') as {src?:string};
    frame.src = 'desktop.html#instance=guest';
    vi.mocked(window.confirm).mockReturnValueOnce(false);
    await update.onclick();
    expect(window.confirm).toHaveBeenCalledWith(expect.stringContaining('新连接'));
    expect(fetch.mock.calls.some(([path]) => path.endsWith('/update'))).toBe(false);
    let finish!: (r: Response) => void;
    fetch.mockImplementationOnce(() => new Promise(resolve => { finish = resolve; }));
    const pending = update.onclick();
    await update.onclick();
    await get('component-check').onclick();
    await get('agent-list').addEventListener.mock.calls[0][1]({target:{closest:()=>({dataset:{id:'native'}})}});
    expect(fetch.mock.calls.some(([path]) => path.endsWith('/detect'))).toBe(false);
    const writes = fetch.mock.calls.filter(([path]) => path.endsWith('/update'));
    expect(writes).toHaveLength(1);
    expect(writes[0][0]).toBe(componentsPath+'/update');
    expect(JSON.parse(String(writes[0][1]?.body))).toEqual({revision:'checked'});
    finish(Response.json({...inventory,revision:'next',display:'current',can_update:false,message:'新连接生效'}));
    await pending;
    expect(update.hidden).toBe(true);
    expect(get('component-state').textContent).toContain('最新');
    expect(get('component-detail').textContent).toContain('新连接');
    expect(frame.src).toBe('desktop.html#instance=guest');
  });

  it('requires a fresh inspection on missing, stale or failed update receipts', async () => {
    const {get,fetch} = await mount(running);
    for (const response of [Response.json({}), Response.json(inventory), Response.json({error:'请重新检查'},{status:409})]) {
      fetch.mockResolvedValueOnce(response);
      await get('component-update').onclick();
      expect(get('component-update').hidden).toBe(true);
      expect(get('component-state').textContent).not.toContain('最新');
      expect(get('component-check').disabled).toBe(false);
      expect(get('update-native').hidden).toBe(true);
      await get('component-check').onclick();
      expect(get('component-update').hidden).toBe(false);
    }
  });

  it('uses guest permissions for desktop updates and re-reads the installed source, never dispatching an app', async () => {
    const {get,fetch} = await mount(running);
    const click = () => get('agent-list').addEventListener.mock.calls[0][1]({target:{closest:()=>({dataset:{id:'native',update:'1'}})}});
    vi.mocked(window.confirm).mockReturnValueOnce(false);
    await click();
    expect(window.confirm).toHaveBeenCalledWith(expect.stringContaining('结束共享桌面'));
    expect(fetch.mock.calls.some(([path]) => path.endsWith('/update'))).toBe(false);
    fetch.mockResolvedValueOnce(Response.json({installed:true}))
      .mockResolvedValueOnce(Response.json({ok:true,before:'1.2',after:'1.3',changed:true}))
      .mockResolvedValueOnce(Response.json({...inventory,apps:[{...inventory.apps[0],version:'1.3',updatable:false}]}));
    await click();
    expect(fetch.mock.calls.filter(([path]) => path==='/api/agents/update')).toHaveLength(1);
    expect(get('result-native').textContent).toContain('1.2 → 1.3');
    expect(get('source-native').textContent).toContain('1.3');
    expect(get('update-native').hidden).toBe(true);
    await click();
    expect(fetch.mock.calls.filter(([path]) => path==='/api/agents/update')).toHaveLength(1);
    expect(fetch.mock.calls.some(([path]) => path.endsWith('/launch-desktop'))).toBe(false);
  });

  it('rechecks after an unsuccessful installation without automatically installing again or opening', async () => {
    const {get,fetch} = await mount(running,undefined,undefined,undefined,() => Response.json({...inventory,
      apps:[{id:'native',installed:false,source:'absent',updatable:false,version:null}]}));
    const click = () => get('agent-list').addEventListener.mock.calls[0][1]({target:{closest:()=>({dataset:{id:'native'}})}});
    expect(get('run-native').textContent).toBe('安装');
    fetch.mockResolvedValueOnce(Response.json({installed:false})).mockResolvedValueOnce(Response.json({}));
    await click();
    expect(get('result-native').textContent).toContain('未确认');
    expect(fetch.mock.calls.filter(([path]) => path === componentsPath)).toHaveLength(2);
    expect(fetch.mock.calls.filter(([path]) => path.endsWith('/install'))).toHaveLength(1);
    expect(fetch.mock.calls.some(([path]) => path.endsWith('/launch-desktop'))).toBe(false);
  });

  it('only opens a newly installed app on explicit selection, retaining the local launch result', async () => {
    const {get,fetch} = await mount(running,undefined,undefined,undefined,() => Response.json({...inventory,
      apps:[{id:'native',installed:false,source:'absent',updatable:false,version:null}]}));
    const click = () => get('agent-list').addEventListener.mock.calls[0][1]({target:{closest:()=>({dataset:{id:'native'}})}});
    fetch.mockResolvedValueOnce(Response.json({installed:false})).mockResolvedValueOnce(Response.json({ok:true}))
      .mockResolvedValueOnce(Response.json(inventory));
    await click();
    expect(get('run-native').textContent).toBe('打开');
    expect(fetch.mock.calls.some(([path]) => path.endsWith('/launch-desktop'))).toBe(false);
    expect(get('shortcuts').innerHTML).not.toContain('最近使用');
    fetch.mockResolvedValueOnce(Response.json({installed:true})).mockResolvedValueOnce(Response.json({ok:true}))
      .mockResolvedValueOnce(Response.json({ok:true}));
    await click();
    expect(get('result-native').textContent).toContain('请求已发送');
    expect(get('shortcuts').innerHTML).toContain('最近使用');
  });

  it('does not launch on a different guest after a late desktop-open receipt', async () => {
    let instance = 'first', finish!: (r:Response) => void;
    const {get,fetch} = await mount(() => Response.json({...stopped, vm_state:'running',instance}));
    fetch.mockResolvedValueOnce(Response.json({installed:true}))
      .mockImplementationOnce(() => new Promise(resolve => { finish=resolve; }));
    const pending = get('agent-list').addEventListener.mock.calls[0][1]({target:{closest:()=>({dataset:{id:'native'}})}});
    await vi.advanceTimersByTimeAsync(0);
    instance = 'second';
    await vi.advanceTimersByTimeAsync(5000);
    finish(Response.json({ok:true}));
    await pending;
    expect(fetch.mock.calls.some(([path]) => path.endsWith('/launch-desktop'))).toBe(false);
    expect(get('shortcuts').innerHTML).not.toContain('最近使用');
  });

  it('does not advertise installed or managed actions on contradictory or missing records', async () => {
    const {get,fetch} = await mount(running);
    fetch.mockResolvedValueOnce(Response.json({...inventory, apps:[{...inventory.apps[0],source:'absent'}]}));
    await get('component-check').onclick();
    expect(get('source-native').textContent).toBe('');
    expect(get('ast-native').textContent).toBe('');
    expect(get('update-native').hidden).toBe(true);
    expect(get('component-update').hidden).toBe(true);
  });
});

describe('workbench readiness', () => {
  it('expands either session in place and restores navigation on leaving it', async () => {
    vi.stubGlobal('WebSocket', StubSocket);
    vi.stubGlobal('location',{host:'fixture',protocol:'http:'});
    const {get, fetch} = await mount(running);
    await get('nav-terminal').onclick();
    const before = fetch.mock.calls.length;
    get('focus-terminal').onclick();
    expect(get('workbench-rail').hidden).toBe(true);
    expect(get('focus-terminal').textContent).toBe('显示侧栏');
    get('focus-terminal').onclick();
    expect(get('workbench-rail').hidden).toBe(false);
    expect(StubSocket.opened).toHaveLength(1);
    expect(fetch.mock.calls.length).toBe(before);
    fetch.mockResolvedValueOnce(Response.json({ok:true}));
    await get('nav-desktop').onclick();
    const frame = get('desk-frame');
    get('focus-desktop').onclick();
    expect(get('workbench-rail').hidden).toBe(true);
    expect(frame.hidden).toBe(false);
    get('desk-apps').onclick();
    expect(get('workbench-rail').hidden).toBe(false);
    expect(get('focus-desktop').textContent).toBe('收起侧栏');
    expect(fetch.mock.calls.length).toBe(before+1);
  });
  it('keeps first paint local, exposes compact mode and distinct application marks', async () => {
    const {get, fetch} = await mount(() => Response.json(stopped));
    expect(fetch.mock.calls.some(([path]) => path.includes('/agents/'))).toBe(false);
    expect(get('shortcuts').innerHTML).toContain('快速启动');
    expect(get('shortcuts').innerHTML).not.toContain('最近使用');
    const list = get('agent-list').innerHTML;
    expect(list).toMatch(/id="entry-claude-code">\s*<img /);
    expect(list).toMatch(/id="entry-codex">\s*<img /);
    expect(list).not.toContain('打开或安装');
    get('view-list').onclick();
    expect(get('shortcuts').hidden).toBe(true);
    expect(get('view-list').setAttribute).toHaveBeenCalledWith('aria-pressed','true');
    get('view-launcher').onclick();
    expect(get('shortcuts').hidden).toBe(false);
  });

  it('filters locally without losing live actions, recent view or list density', async () => {
    const {get, fetch} = await mount(() => Response.json(stopped));
    const before = fetch.mock.calls.length;
    const search = get('app-search');
    const filter = search.addEventListener.mock.calls.find(([name]) => name === 'input')![1];
    get('result-codex').textContent = 'result preserved';
    search.value='  CoDeX  ';
    filter();
    expect(get('entry-codex').hidden).toBe(false);
    expect(get('entry-native').hidden).toBe(true);
    expect(get('apps-desktop').hidden).toBe(true);
    expect(get('apps-cli').hidden).toBe(false);
    expect(get('shortcuts').hidden).toBe(true);
    search.value='terminal';
    filter();
    expect(get('search-result').textContent).toContain('没有');
    get('view-list').onclick();
    search.value='';
    filter();
    expect(get('shortcuts').hidden).toBe(true);
    expect(get('apps-desktop').hidden).toBe(false);
    expect(get('search-result').textContent).toBe('');
    get('view-launcher').onclick();
    expect(get('shortcuts').hidden).toBe(false);
    expect(get('result-codex').textContent).toBe('result preserved');
    expect(fetch.mock.calls).toHaveLength(before);
  });

  it('keeps a launch click reversible when the guest reports a missing app', async () => {
    const {get,fetch} = await mount(() => Response.json(stopped));
    const confirm = vi.fn(() => false);
    Object.assign(window,{confirm});
    fetch.mockResolvedValueOnce(Response.json({installed:false}));
    const click = get('agent-list').addEventListener.mock.calls[0][1];
    await click({target:{closest:()=>({dataset:{id:'native'}})}});
    expect(confirm).toHaveBeenCalledWith(expect.stringContaining('Native'));
    expect(fetch.mock.calls.some(([path])=>path.endsWith('/install'))).toBe(false);
    expect(get('ast-native').textContent).not.toBe('已装');
    expect(get('shortcuts').innerHTML).not.toContain('最近使用');
  });

  it('promotes only acknowledged desktop requests, once and only in this session', async () => {
    const {get,fetch} = await mount(running);
    const click = get('shortcuts').addEventListener.mock.calls[0][1];
    const open = () => click({target:{closest:()=>({dataset:{id:'native'}})}});
    fetch.mockImplementation(async path => Response.json({installed:true,ok:!path.endsWith('/launch-desktop')}));
    await open();
    expect(get('shortcuts').innerHTML).not.toContain('最近使用');
    fetch.mockImplementation(async () => Response.json({installed:true,ok:true}));
    await open(); await open();
    expect(get('shortcuts').innerHTML).toContain('最近使用');
    expect(get('shortcuts').innerHTML.match(/data-id="native"/g)).toHaveLength(1);
    expect(sessionStorage.getItem('recent')).toBeNull();
  });

  it('records a CLI only when its current socket opens and never replays MCP opt-in', async () => {
    vi.stubGlobal('WebSocket',StubSocket);
    vi.stubGlobal('location',{host:'fixture',protocol:'http:'});
    const {get} = await mount(() => Response.json(stopped));
    await get('mcp-codex').onclick();
    expect(get('shortcuts').innerHTML).not.toContain('最近使用');
    StubSocket.opened[0].onopen();
    expect(get('shortcuts').innerHTML).toContain('最近使用');
    expect(get('shortcuts').innerHTML).not.toContain('magpie');
    const click = get('shortcuts').addEventListener.mock.calls[0][1];
    await click({target:{closest:()=>({dataset:{id:'codex'}})}});
    expect(new URL(StubSocket.opened[1].url).searchParams.has('mcp')).toBe(false);
  });
  function messages(get: Awaited<ReturnType<typeof mount>>['get']) {
    return get('log').prepend.mock.calls.map(([line]) => line.append.mock.calls[0][1]).join('\n');
  }

  it('verifies native installation once, never auto-launches and reports incomplete installs', async () => {
    const { get, fetch } = await mount(() => Response.json(stopped));
    const click = get('agent-list').addEventListener.mock.calls[0][1];
    const row = { dataset: { id: 'native' }, classList: get('agent-list').classList };
    const event = { target: { closest: () => row } };
    let valid = false;
    const calls: string[] = [];
    fetch.mockImplementation(async path => {
      calls.push(path);
      if (path.endsWith('/detect')) return Response.json({ installed: false });
      return Response.json(valid ? { ok: true } : {error: '签名校验失败'}, {status: valid ? 200 : 409});
    });
    await Promise.all([click(event),click(event)]);
    expect(calls).toEqual(['/api/agents/detect','/api/agents/install']);
    expect(messages(get)).toContain('签名校验失败');
    expect(get('result-native').textContent).toContain('签名校验失败');
    expect(messages(get)).not.toContain('安装完成');
    expect(get('ast-native').textContent).toBe('');
    valid = true;
    await click(event);
    expect(calls).toEqual(['/api/agents/detect','/api/agents/install','/api/agents/detect','/api/agents/install']);
    expect(messages(get)).toContain('下载并验证');
    expect(get('result-native').textContent).toContain('安装完成');
    expect(get('run-native').textContent).toBe('打开');
    expect(get('shortcuts').innerHTML).not.toContain('最近使用');
    expect(get('ast-native').textContent).toBe('已装');
  });

  it('waits for desktop dispatch, coalesces clicks and requires a launch receipt', async () => {
    const { get, fetch } = await mount(running);
    const click = get('agent-list').addEventListener.mock.calls[0][1];
    const row = { dataset: { id: 'manual' }, classList: get('agent-list').classList };
    const event = { target: { closest: () => row } };
    let release!: (response: Response) => void;
    const pending = new Promise<Response>(resolve => { release = resolve; });
    fetch.mockImplementation(async path => {
      if (path.endsWith('/detect')) return Response.json({ installed: true });
      if (path.endsWith('/open')) return Response.json({ ok: true, port: 0 });
      return pending;
    });
    const first = click(event);
    await vi.advanceTimersByTimeAsync(0);
    const again = click(event);
    await vi.advanceTimersByTimeAsync(0);
    expect(fetch.mock.calls.filter(([path]) => path.endsWith('/launch-desktop'))).toHaveLength(1);
    expect(messages(get)).not.toContain('Manual');
    release(Response.json({}));
    await Promise.all([first, again]);
    expect(messages(get)).toContain('未确认启动');
    expect(get('result-manual').textContent).toContain('未确认启动');
    fetch.mockImplementation(async () => Response.json({ installed: true, ok: true }));
    await click(event);
    expect(messages(get)).toContain('请在来宾桌面确认窗口');
  });

  it('serializes browser and native launches with shared desktop shutdown', async () => {
    const { get, fetch } = await mount(running);
    const click = get('agent-list').addEventListener.mock.calls[0][1];
    const choose = (id: string) => click({
      target: { closest: () => ({ dataset: { id }, classList: get('agent-list').classList }) },
    });
    const close = get('btn-close-desk').onclick;
    Object.assign(window, { confirm: () => true });
    let release!: (response: Response) => void;
    const pending = new Promise<Response>(resolve => { release = resolve; });
    fetch.mockImplementation(async path => path.endsWith('/open')
      ? pending : Response.json({ installed: true, ok: true }));
    const first = choose('manual');
    await vi.advanceTimersByTimeAsync(0);
    const next = choose('web');
    const shutdown = close();
    await vi.advanceTimersByTimeAsync(0);
    release(Response.json({ ok: true }));
    await Promise.all([first, next, shutdown]);
    expect(fetch.mock.calls.filter(([path]) => path.endsWith('/open'))).toHaveLength(1);
    expect(fetch.mock.calls.filter(([path]) => path.endsWith('/close'))).toHaveLength(0);
    await close();
    expect(fetch.mock.calls.filter(([path]) => path.endsWith('/close'))).toHaveLength(1);
    await choose('web');
    const requests = fetch.mock.calls.filter(([path]) => path.endsWith('/desktop/open'));
    expect(requests.map(([, opts]) => JSON.parse(String(opts?.body)))).toEqual([
      { native: true, instance: 'guest' }, { native: false, instance: 'guest' },
    ]);
    expect(fetch.mock.calls.filter(([path]) => path.endsWith('/open'))).toHaveLength(2);
    expect(fetch.mock.calls.filter(([path]) => path.endsWith('/launch-desktop'))).toHaveLength(1);
  });

  it('does not dispatch when desktop open was not confirmed', async () => {
    const { get, fetch } = await mount(running);
    const row = { dataset: { id: 'manual' }, classList: get('agent-list').classList };
    fetch.mockImplementation(async () => Response.json({ installed: true }));
    await get('agent-list').addEventListener.mock.calls[0][1]({ target: { closest: () => row } });
    await vi.advanceTimersByTimeAsync(0);
    expect(fetch.mock.calls.some(([path]) => path.endsWith('/launch-desktop'))).toBe(false);
    expect(get('desk-card').style.display).toBe('none');
  });

  it('confirms a shared desktop shutdown and keeps the frame until closure is verified', async () => {
    const { get, fetch } = await mount(running);
    const close = get('btn-close-desk').onclick;
    const confirm = vi.fn(() => false);
    Object.assign(window, { confirm });
    fetch.mockResolvedValueOnce(Response.json({ok:true}));
    await get('nav-desktop').onclick();
    fetch.mockImplementation(async () => Response.json({}));
    await close();
    expect(confirm).toHaveBeenCalledWith(expect.stringContaining('未保存'));
    expect(fetch.mock.calls.some(([path]) => path.endsWith('/close'))).toBe(false);
    confirm.mockReturnValue(true);
    await close();
    expect(get('desk-card').style.display).toBe('');
    expect(messages(get)).toContain('未确认关闭');
    fetch.mockImplementation(async () => Response.json({ ok: true }));
    await close();
    expect(get('desk-card').style.display).toBe('none');
  });

  it('clears a stale installed badge after a manual Agent disappears', async () => {
    const { get, fetch } = await mount(() => Response.json(stopped));
    const badge = get('ast-manual');
    badge.textContent = '已装';
    const row = { dataset: { id: 'manual' }, classList: get('agent-list').classList };
    fetch.mockImplementation(async () => Response.json({ installed: false }));
    await get('agent-list').addEventListener.mock.calls[0][1]({ target: { closest: () => row } });
    expect(messages(get)).toContain('手工安装');
    expect(messages(get)).not.toContain('重建');
    expect(badge.textContent).toBe('');
    expect(badge.classList.remove).toHaveBeenCalledWith('inst');
    expect(fetch.mock.calls.some(([path]) => path.endsWith('/install'))).toBe(false);
  });

  it('coalesces Agent clicks and never treats a missing confirmation as installed', async () => {
    const { get, fetch } = await mount(() => Response.json(stopped));
    const click = get('agent-list').addEventListener.mock.calls[0][1];
    const row = { dataset: { id: 'test' }, classList: get('ast-test').classList };
    const event = { target: { closest: () => row } };
    fetch.mockImplementation(async path => path.endsWith('/detect')
      ? Response.json({ installed: false }) : Response.json({}));
    await Promise.all([click(event), click(event)]);
    expect(fetch.mock.calls.filter(([path]) => path.endsWith('/detect'))).toHaveLength(1);
    expect(fetch.mock.calls.filter(([path]) => path.endsWith('/install'))).toHaveLength(1);
    expect(get('ast-test').textContent).not.toBe('已装');
    fetch.mockImplementation(async path => path.endsWith('/detect')
      ? Response.json({ installed: false }) : Response.json({ ok: true }));
    await click(event);
    expect(get('ast-test').textContent).toBe('已装');
  });

  it('uses the explicit update API without launching or installing an existing Agent', async () => {
    const {get, fetch} = await mount(() => Response.json(stopped));
    const row = {dataset: {id: 'test'}, classList: get('agent-list').classList};
    const click = get('agent-list').addEventListener.mock.calls[0][1];
    const event = {target: {closest: () => ({ dataset: { ...row.dataset, update: '1' } })}};
    fetch.mockImplementation(async path => path.endsWith('/detect')
      ? Response.json({installed: true})
      : Response.json({ok: true, before: '1.0.0', after: '1.1.0', changed: true}));
    await Promise.all([click(event), click(event)]);
    expect(fetch.mock.calls.filter(([path]) => path.endsWith('/update'))).toHaveLength(1);
    expect(fetch.mock.calls.filter(([path]) => path.endsWith('/install'))).toHaveLength(0);
    expect(get('ast-test').textContent).toBe('已装');
  });

  it('does not install or launch from the update button when the Agent is absent', async () => {
    const {get, fetch} = await mount(() => Response.json(stopped));
    const row = {dataset: {id: 'test'}, classList: get('agent-list').classList};
    const click = get('agent-list').addEventListener.mock.calls[0][1];
    get('ast-test').textContent = '已装';
    fetch.mockImplementation(async () => Response.json({installed: false}));
    await click({target: {closest: () => ({ dataset: { ...row.dataset, update: '1' } })}});
    expect(get('ast-test').textContent).toBe('');
    expect(get('ast-test').classList.remove).toHaveBeenCalledWith('inst');
    expect(fetch.mock.calls.filter(([path]) => path.endsWith('/update') || path.endsWith('/install'))).toHaveLength(0);
  });

  it('rechecks actual installation after an update error instead of restarting the Agent', async () => {
    const {get, fetch} = await mount(() => Response.json(stopped));
    const row = {dataset: {id: 'test'}, classList: get('agent-list').classList};
    const click = get('agent-list').addEventListener.mock.calls[0][1];
    fetch.mockImplementation(async path => path.endsWith('/detect')
      ? Response.json({installed: true}) : Response.json({error: 'download failed'}, {status: 409}));
    await click({target: {closest: () => ({ dataset: { ...row.dataset, update: '1' } })}});
    expect(fetch.mock.calls.filter(([path]) => path.endsWith('/detect'))).toHaveLength(2);
    expect(fetch.mock.calls.filter(([path]) => path.endsWith('/install'))).toHaveLength(0);
    expect(get('ast-test').textContent).toBe('已装');
  });

  it('does not update an Agent with an active workbench terminal', async () => {
    vi.stubGlobal('WebSocket', StubSocket);
    vi.stubGlobal('location', {host: 'synthetic.invalid', protocol: 'https:'});
    const {get, fetch} = await mount(() => Response.json(stopped));
    const row = {dataset: {id: 'test'}, classList: get('agent-list').classList};
    const click = get('agent-list').addEventListener.mock.calls[0][1];
    await click({target: {closest: () => row}});
    StubSocket.opened[0].readyState = 1;
    await click({target: {closest: () => ({ dataset: { ...row.dataset, update: '1' } })}});
    expect(fetch.mock.calls.filter(([path]) => path.endsWith('/update'))).toHaveLength(0);
  });

  async function openCli() {
    vi.stubGlobal('WebSocket', StubSocket);
    vi.stubGlobal('location', { host: 'synthetic.invalid', protocol: 'https:' });
    const { get, fetch } = await mount(() => Response.json(stopped));
    const confirm = vi.fn(() => false);
    Object.assign(window, { confirm });
    const open = get('agent-list').addEventListener.mock.calls[0][1];
    const choose = (id: string) => open({
      target: { closest: () => ({ dataset: { id }, classList: get('agent-list').classList }) },
    });
    await choose('test');
    return { get, fetch, confirm, choose };
  }

  it('opens real guest Bash from the rail and focuses it without restarting on return', async () => {
    vi.stubGlobal('WebSocket', StubSocket);
    vi.stubGlobal('location', {host: 'fixture', protocol: 'http:'});
    const { get, fetch } = await mount(() => Response.json(stopped));
    expect(get('agent-list').innerHTML).toContain('桌面应用');
    expect(get('agent-list').innerHTML).not.toContain('data-id="terminal"');
    await get('nav-terminal').onclick();
    expect(StubSocket.opened).toHaveLength(1);
    expect(new URL(StubSocket.opened[0].url).searchParams.get('agent')).toBe('terminal');
    expect(get('terminal-page').hidden).toBe(false);
    expect(StubTerminal.opened[0].focus).toHaveBeenCalledOnce();
    get('nav-network').onclick();
    expect(get('terminal-page').hidden).toBe(true);
    await get('nav-terminal').onclick();
    expect(StubSocket.opened).toHaveLength(1);
    expect(StubTerminal.opened[0].focus).toHaveBeenCalledTimes(2);
    expect(fetch.mock.calls.filter(([p]) => p === '/api/agents/detect')).toHaveLength(1);
    expect(fetch.mock.calls.some(([p]) => p === '/api/agents/install')).toBe(false);
  });

  it('returns to a shared desktop without opening a second stream or launching a browser', async () => {
    const {get,fetch} = await mount(running);
    fetch.mockImplementation(async () => Response.json({ok:true}));
    await get('nav-desktop').onclick();
    expect(get('desktop-page').hidden).toBe(false);
    get('nav-apps').onclick();
    expect(get('desktop-page').hidden).toBe(true);
    await get('nav-desktop').onclick();
    expect(get('desktop-page').hidden).toBe(false);
    expect(fetch.mock.calls.filter(([p]) => p === '/api/desktop/open').map(([,opts]) => JSON.parse(String(opts?.body)))).toEqual([{native:true,instance:'guest'}]);
  });

  it('reopens the guest display after a confirmed VM stop, but keeps it on unknown', async () => {
    let state = 'running';
    const {get,fetch} = await mount(() => Response.json({...stopped, vm_state:state, instance:'guest'}));
    const ok = () => Response.json({ok:true});
    fetch.mockResolvedValueOnce(ok());
    await get('nav-desktop').onclick();
    state = 'unknown';
    await vi.advanceTimersByTimeAsync(5010);
    expect(get('desk-card').style.display).toBe('');
    state = 'stopped';
    await vi.advanceTimersByTimeAsync(5010);
    expect(get('desk-card').style.display).toBe('none');
    expect(get('desktop-page').hidden).toBe(true);
    state = 'running';
    await vi.advanceTimersByTimeAsync(5010);
    fetch.mockResolvedValueOnce(ok());
    await get('nav-desktop').onclick();
    expect(fetch.mock.calls.filter(([p]) => p === '/api/desktop/open')).toHaveLength(2);
    expect(fetch.mock.calls.some(([p]) => p === '/api/desktop/close')).toBe(false);
  });

  it('loads host usage only on demand and discards the previous result on failure', async () => {
    const {get, fetch} = await mount(() => Response.json(stopped));
    get('nav-usage').onclick();
    expect(fetch.mock.calls.some(([p]) => p.includes('magpie'))).toBe(false);
    fetch.mockResolvedValueOnce(Response.json({
      usage_state:'available', quota_state:'partial', usage:{requests:22,tokens:2468},
      quotas:[{provider:'Codex', windows:[{name:'5h', used_percent:0, resets_at:null}]}],
    }));
    await get('read-usage').onclick();
    expect(fetch.mock.calls.at(-1)).toEqual(['/api/magpie/summary',expect.objectContaining({method:'POST',headers:expect.objectContaining({'x-creance-token':'token'})})]);
    expect(get('usage-results').innerHTML).toContain('2,468');
    expect(get('usage-results').innerHTML).toContain('0%');
    fetch.mockRejectedValueOnce(new Error('private'));
    await get('read-usage').onclick();
    expect(get('usage-results').innerHTML).not.toMatch(/private|2,468/);
    expect(get('usage-results').textContent).toContain('无法读取');
  });

  it.each(['codex', 'claude-code'])('opts in to guest Magpie for one %s session only', async id => {
    vi.stubGlobal('WebSocket',StubSocket);
    vi.stubGlobal('location',{host:'fixture',protocol:'http:'});
    const {get,fetch} = await mount(() => Response.json(stopped));
    get('nav-mcp').onclick();
    expect(fetch.mock.calls.some(([p]) => p.includes('magpie'))).toBe(false);
    fetch.mockResolvedValueOnce(Response.json({installed:false}));
    await get('mcp-'+id).onclick();
    expect(StubSocket.opened).toHaveLength(0);
    expect(fetch.mock.calls.some(([p]) => p.endsWith('/install'))).toBe(false);
    await get('mcp-'+id).onclick();
    expect(new URL(StubSocket.opened[0].url).searchParams.get('mcp')).toBe('magpie');
    expect(new URL(StubSocket.opened[0].url).searchParams.get('agent')).toBe(id);
    const confirm = vi.fn(() => true);
    Object.assign(window,{confirm});
    const open = get('agent-list').addEventListener.mock.calls[0][1];
    await open({target:{closest:()=>({dataset:{id},classList:get('agent-list').classList})}});
    expect(confirm).toHaveBeenCalledOnce();
    expect(new URL(StubSocket.opened[1].url).searchParams.has('mcp')).toBe(false);
  });

  it.each([0, 1])('focuses the current CLI without a second probe or new session (socket %i)', async state => {
    const { get, fetch, confirm, choose } = await openCli();
    StubSocket.opened[0].readyState = state;
    StubTerminal.opened[0].focus.mockClear();
    await choose('test');
    expect(StubSocket.opened).toHaveLength(1);
    expect(StubSocket.opened[0].readyState).toBe(state);
    expect(StubTerminal.opened[0].dispose).not.toHaveBeenCalled();
    expect(StubTerminal.opened[0].focus).toHaveBeenCalledOnce();
    expect(get('terminal-page').hidden).toBe(false);
    expect(confirm).not.toHaveBeenCalled();
    expect(fetch.mock.calls.filter(([path]) => path.endsWith('/detect'))).toHaveLength(1);
  });

  it.each([2, 3])('allows reopening a CLI after disconnection (socket %i)', async state => {
    const { confirm, choose } = await openCli();
    StubSocket.opened[0].readyState = state;
    await choose('test');
    expect(confirm).not.toHaveBeenCalled();
    expect(StubSocket.opened).toHaveLength(2);
    expect(StubTerminal.opened[0].dispose).toHaveBeenCalledOnce();
  });

  it('keeps the original terminal usable when the user cancels a switch', async () => {
    const { get, confirm, choose } = await openCli();
    await choose('terminal');
    expect(confirm).toHaveBeenCalledWith(expect.stringContaining('未保存'));
    expect(StubSocket.opened).toHaveLength(1);
    expect(StubTerminal.opened[0].dispose).not.toHaveBeenCalled();
    expect(get('term-title').textContent).toContain('Test');
    StubTerminal.opened[0].onData.mock.calls[0][0]('x');
    expect(StubSocket.opened[0].send).toHaveBeenCalledOnce();
  });

  it('never forwards input, output, acknowledgements, or close notices after a confirmed switch', async () => {
    const { choose, confirm } = await openCli();
    const first = StubSocket.opened[0];
    const old = StubTerminal.opened[0];
    first.onmessage({ data: new ArrayBuffer(4) });
    const acknowledge = old.write.mock.calls[0][1];
    confirm.mockReturnValue(true);
    await choose('terminal');
    expect(confirm).toHaveBeenCalledOnce();
    expect(first.readyState).toBe(3);
    expect(old.dispose).toHaveBeenCalledOnce();
    const second = StubSocket.opened[1];
    const current = StubTerminal.opened[1];
    acknowledge();
    old.onData.mock.calls[0][0]('stale');
    first.onmessage({ data: 'old bytes' });
    first.onclose();
    expect(current.write).not.toHaveBeenCalled();
    expect(second.send).not.toHaveBeenCalled();
    second.onmessage({ data: new ArrayBuffer(8) });
    expect(second.send).not.toHaveBeenCalled();
    current.write.mock.calls[0][1]();
    expect(JSON.parse(second.send.mock.calls[0][0])).toEqual({ creance: 'output-ack', bytes: 8 });
    first.readyState = 1;
    old.onResize.mock.calls[0][0]({ cols: 90, rows: 28 });
    expect(first.send).not.toHaveBeenCalled();
    second.readyState = 0;
    current.cols = 100;
    current.onResize.mock.calls[0][0]({ cols: 100, rows: 24 });
    expect(second.send).toHaveBeenCalledTimes(1);
    second.readyState = 1;
    second.onopen();
    current.onResize.mock.calls[0][0]({ cols: 105, rows: 40 });
    expect(second.send.mock.calls.slice(1).map(([msg]) => JSON.parse(msg))).toEqual([
      { creance: 'resize', cols: 100, rows: 24 },
      { creance: 'resize', cols: 105, rows: 40 },
    ]);
  });

  it('imports the selected local configuration with its original path and edited name', async () => {
    const { get, fetch, inputs, actions } = await mount(() => Response.json(stopped));
    const path = "/fixture/My Profile/A's & B.yaml";
    fetch.mockResolvedValueOnce(Response.json({ found: [{ path: '/fixture/other.yaml' }, { path }] }));
    await get('btn-scan').onclick();
    const buttons = actions().filter(b => b.textContent === '导入');
    expect(buttons).toHaveLength(2);
    inputs[1].value = '  指定配置  ';
    fetch.mockResolvedValueOnce(Response.json({ nodes: 2 }));
    buttons[1].onclick();
    await vi.advanceTimersByTimeAsync(0);
    const posts = fetch.mock.calls.filter(([p]) => p === '/api/proxy/import-local');
    expect(posts).toHaveLength(1);
    expect(JSON.parse(String(posts[0][1]?.body))).toEqual({ path, name: '指定配置' });
  });

  it('shows older, dated operations alongside the most recent record, without treating either as current', async () => {
    const { history, fetch, actions } = await mount(() => Response.json(stopped));
    expect(history.innerHTML).toContain('<summary');
    expect(history.innerHTML).toContain('仅供核对');
    expect(history.innerHTML).toContain('2023');
    expect(history.innerHTML).toContain('编号 91');
    expect(history.innerHTML).toContain('停止环境');
    expect(history.innerHTML).toContain('编号 87');
    expect(history.innerHTML).toContain('待核对');
    expect(actions().map(b => b.textContent)).toEqual(['启动环境']);
    expect(fetch.mock.calls.some(([, opts]) => opts?.method === 'POST')).toBe(false);
  });

  it('prompts page refresh rather than retrying a write after a stale-token 403', async () => {
    const { get, actions, fetch } = await mount(() => Response.json(stopped), () => new Response(null, { status: 403 }));
    actions()[0].onclick();
    await vi.advanceTimersByTimeAsync(0);
    expect(get('status-err').textContent).toContain('刷新页面');
    expect(fetch.mock.calls.filter(([, opts]) => opts?.method === 'POST')).toHaveLength(1);
  });
  it.each([{ action: 'up', run_id: 43 }, { action: 'up' }])('reopens a pending $action request without resending it', async saved => {
    const { get, fetch, actions } = await mount(() => Response.json(stopped), undefined, () =>
      Response.json({ ...summary, state: 'unknown', next_step: '请先核对已有环境。' }), saved);
    const path = saved.run_id ? '/api/operations/up/43' : '/api/operations';
    expect(fetch.mock.calls.filter(([p]) => p === path)).toHaveLength(1);
    expect(get('status-err').textContent).toContain(saved.run_id ? '请先核对已有环境。' : '未收到');
    expect(actions().map(b => b.textContent)).toEqual(['重新检查', '查看当前状态']);
    actions()[0].onclick();
    await vi.advanceTimersByTimeAsync(0);
    expect(fetch.mock.calls.filter(([p]) => p === path)).toHaveLength(2);
    actions()[1].onclick();
    await vi.advanceTimersByTimeAsync(0);
    expect(fetch.mock.calls.some(([, options]) => options?.method === 'POST')).toBe(false);
    expect(actions().map(b => b.textContent)).toEqual(['启动环境']);
    expect(sessionStorage.getItem('creance-operation')).toBeNull();
  });

  it('retires start immediately even when a background poll supersedes the post-failure refresh', async () => {
    const status = vi.fn().mockImplementationOnce(() => Response.json(stopped))
      .mockImplementation(() => new Promise<Response>(() => {}));
    const { actions, fetch } = await mount(status, undefined, () => Response.json({
      ...summary, state: 'failed',
    }));
    actions()[0].onclick();
    await vi.advanceTimersByTimeAsync(5100);
    expect(actions().map(b => b.textContent)).toEqual(['重新检查', '查看当前状态']);
    expect(fetch.mock.calls.filter(([, init]) => init?.method === 'POST')).toHaveLength(1);
  });

  it.each([202, 409])('keeps a safe startup failure and manual recheck across background polls (%i)', async status => {
    const failure = {
      stage: 'boot', category: 'busy', retryable: true,
      message: '环境正在切换。', next_step: '请等当前操作结束。',
    };
    const { get, actions, fetch } = await mount(
      () => Response.json(stopped),
      () => Response.json(status === 409
        ? { error: 'PRIVATE', failure } : { accepted: true, run_id: 43 }, { status }),
      () => Response.json({ ...summary, state: 'failed', failure }),
    );
    actions()[0].onclick();
    await vi.advanceTimersByTimeAsync(5200);
    const error = get('status-err').textContent;
    expect(error).toContain(failure.message);
    expect(error).toContain(failure.next_step);
    expect(error).not.toContain('PRIVATE');
    expect(actions().map(b => b.textContent)).toEqual(status === 202 ? ['重新检查', '查看当前状态'] : ['重新检查']);
    actions()[0].onclick();
    await vi.advanceTimersByTimeAsync(0);
    if (status === 202) {
      actions()[1].onclick();
      await vi.advanceTimersByTimeAsync(0);
    }
    expect(fetch.mock.calls.filter(([, init]) => init?.method === 'POST')).toHaveLength(1);
    expect(actions().map(b => b.textContent)).toEqual(['启动环境']);
  });

  it('offers one explicit start after onboarding and reads Rust readiness after the matching summary', async () => {
    const missing = {
      ...stopped, vm_state: 'running',
      readiness: { label: '需要补全工具', reason: '缺少必需工具', reminders: ['还没有运行过安全检查。'], rows: [] },
    };
    const status = vi.fn().mockReturnValueOnce(Response.json(stopped))
      .mockImplementation(() => Response.json(missing));
    const { get, actions, fetch } = await mount(status);
    expect(actions().map(b => b.textContent)).toEqual(['启动环境']);
    const button = actions()[0];
    button.onclick();
    button.onclick();
    await vi.advanceTimersByTimeAsync(0);
    expect(button.disabled).toBe(true);
    expect(fetch.mock.calls.filter(([path]) => path === '/api/up')).toEqual([
      ['/api/up', expect.objectContaining({ method: 'POST', headers: expect.objectContaining({ 'x-creance-token': 'token' }) })],
    ]);
    await vi.advanceTimersByTimeAsync(2100);
    expect(get('readiness-label').textContent).toBe('需要补全工具');
    expect(get('readiness-reason').textContent).toContain('缺少必需工具');
    expect(get('readiness-rows').innerHTML).toContain('还没有运行过安全检查。');
    expect(actions()).toEqual([]);
  });

  it('does not turn unknown evidence into an empty store, a stopped core, or a start command', async () => {
    const status = {
      ...stopped, store_state: 'unknown', vm_state: 'unknown',
      readiness: { label: '无法确认状态', reason: '读取失败', action: { id: 'refresh_status', label: '重新检查' } },
    };
    const { get, fetch, actions } = await mount(() => Response.json(status));
    expect(get('st-nodes').textContent).toBe('未知');
    expect(get('st-core').innerHTML).toContain('未知');
    expect(get('st-applied').innerHTML).toContain('未知');
    expect(actions().map(b => b.textContent)).toEqual(['重新检查']);
    actions()[0].onclick();
    await vi.advanceTimersByTimeAsync(0);
    expect(fetch.mock.calls.filter(([path]) => path === '/api/status')).toHaveLength(2);
    expect(fetch.mock.calls.some(([, options]) => options?.method === 'POST')).toBe(false);
  });

  it('retires the previous start action when the service stops returning status', async () => {
    const { get, actions } = await mount(vi.fn().mockReturnValueOnce(Response.json(stopped))
      .mockImplementation(() => new Response(null, { status: 503 })));
    await vi.advanceTimersByTimeAsync(5100);
    expect(get('readiness-label').textContent).toContain('未知');
    expect(actions().map(b => b.textContent)).toEqual(['重新检查']);
  });

  it.each([200, 202])('stops only after explicit confirmation, then checks the same stop run (%i)', async status => {
    const running = { ...stopped, vm_state: 'running', readiness: { label: '运行中', reason: '正常' } };
    const { get, fetch } = await mount(() => Response.json(running));
    const stop = get('btn-stop-environment');
    expect(stop.hidden).toBe(false);
    const confirm = vi.fn().mockReturnValueOnce(false).mockReturnValue(true);
    Object.assign(window, { confirm });
    stop.onclick();
    expect(confirm).toHaveBeenCalledOnce();
    expect(fetch.mock.calls.filter(([, opts]) => opts?.method === 'POST').map(([path]) => path)).toEqual([componentsPath]);
    fetch.mockImplementation(async path => {
      if (path === '/api/stop') return Response.json(
        status === 200 ? { ok: true, run_id: 17 } : { accepted: true, run_id: 17 }, { status });
      if (path === '/api/operations/stop/17') return Response.json({ ...summary, action: 'stop', run_id: 17 });
      if (path === '/api/status') return Response.json(stopped);
      return Response.json({});
    });
    stop.onclick();
    stop.onclick();
    await vi.advanceTimersByTimeAsync(2200);
    expect(fetch.mock.calls.filter(([, opts]) => opts?.method === 'POST').map(([path]) => path)).toEqual([componentsPath, '/api/stop']);
    expect(fetch.mock.calls.some(([path]) => path === '/api/operations/stop/17')).toBe(true);
    expect(stop.hidden).toBe(true);
  });

  it('hides stop on unknown or stopped environments', async () => {
    const { get } = await mount(() => Response.json(stopped));
    expect(get('btn-stop-environment').hidden).toBe(true);
  });

  it.each(['connect', 'reconnect', 'reauthorize'])('requires a user click for %s and reuses the exit check', async id => {
    const status = { ...stopped, vm_state: 'running',
      readiness: { label: '需要连接', reason: '网络', action: { id, label: '连接网络' } } };
    const { fetch, actions, get } = await mount(() => Response.json(status));
    expect(actions().map(b => b.textContent)).toEqual(['连接网络']);
    expect(fetch.mock.calls.filter(([, opts]) => opts?.method === 'POST').map(([path]) => path)).toEqual([componentsPath]);
    fetch.mockImplementation(async path => path === '/api/status' ? Response.json(status) : Response.json({}));
    const action = actions()[0];
    action.onclick();
    action.onclick();
    await vi.advanceTimersByTimeAsync(0);
    expect(fetch.mock.calls.filter(([, opts]) => opts?.method === 'POST').map(([path]) => path)).toEqual([componentsPath, '/api/check']);
    expect(get('status-err').textContent).toContain('未确认出口检查结果');
  });

  it('tracks a requested security check by its own operation id, once', async () => {
    const status = { ...stopped, vm_state: 'running',
      readiness: { label: '检查', reason: '状态', action: { id: 'run_security_check', label: '运行安全检查' } } };
    const { fetch, actions } = await mount(() => Response.json(status));
    expect(actions().map(b => b.textContent)).toEqual(['运行安全检查']);
    expect(fetch.mock.calls.filter(([, opts]) => opts?.method === 'POST').map(([path]) => path)).toEqual([componentsPath]);
    fetch.mockImplementation(async path => {
      if (path === '/api/security-check') return Response.json({ accepted: true, run_id: 67 }, { status: 202 });
      if (path === '/api/operations/security-check/67') return Response.json({ ...summary, action: 'security-check', run_id: 67 });
      return Response.json(status);
    });
    const check = actions()[0];
    check.onclick();
    check.onclick();
    await vi.advanceTimersByTimeAsync(2100);
    expect(fetch.mock.calls.filter(([, opts]) => opts?.method === 'POST').map(([path]) => path)).toEqual([componentsPath, '/api/security-check']);
    expect(fetch.mock.calls.some(([path]) => path === '/api/operations/security-check/67')).toBe(true);
  });

  it('only inspects guest components once when the environment is ready', async () => {
    const status = {
      ...stopped, vm_state: 'running',
      readiness: {
        label: '已就绪', reason: '运行中 · 完整', reminders: [], action: null,
      },
    };
    const { get, fetch, actions } = await mount(() => Response.json(status));
    expect(get('readiness-label').textContent).toBe('已就绪');
    expect(get('st-tz').textContent).toBe('—');
    expect(get('readiness-reason').textContent).toBe('运行中 · 完整');
    expect(actions()).toEqual([]);
    expect(get('agent-list').focus).not.toHaveBeenCalled();
    expect(fetch.mock.calls.some(([path]) => path === '/api/nodes')).toBe(false);
    get('nav-network').onclick();
    await vi.advanceTimersByTimeAsync(0);
    expect(fetch.mock.calls.some(([path]) => path === '/api/nodes')).toBe(true);
    expect(fetch.mock.calls.filter(([, opts]) => opts?.method === 'POST').map(([path]) => path)).toEqual([componentsPath]);
  });
});
