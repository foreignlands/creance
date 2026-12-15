// 命令面板、横幅和盾牌面板上的动作：每一个都对应 serve 真的会接的一个请求。
// 长动作（联网、启动、停止、安全检查）都有上限，等不到就照实说等不到。
import { apiGet, apiPost } from '../api/client';
import type { EventsResponse, SecurityCheckStateResponse } from '../api/types.gen';
import { agentsStore, busy, log, toast } from './store';

const wait = (ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms));
const said = (e: unknown) => (e instanceof Error ? e.message : String(e));

/** serve 的事件环里出现这次运行的结束事件才算完：`ok` 是它自己说的。 */
async function waitForRun(action: string, runId: number, budgetMs: number): Promise<boolean> {
  const deadline = Date.now() + budgetMs;
  while (Date.now() < deadline) {
    const events = await apiGet<EventsResponse>('/api/events').catch(() => null);
    const done = events?.events.find((e) => e.action === action && e.run_id === runId);
    if (done) return done.ok;
    await wait(1000);
  }
  throw new Error(`等了 ${Math.round(budgetMs / 1000)} 秒没有等到结果`);
}

/** 一个长动作的骨架：标忙、记日志、成败都说出来。`quiet`：成败的话由动作自己说。 */
async function perform(id: string, name: string, work: () => Promise<void>, quiet = false): Promise<boolean> {
  busy(id, true);
  log(`正在${name}`);
  try {
    await work();
  } catch (e) {
    toast('bad', `${name}失败：${said(e)}`);
    log(`${name}失败：${said(e)}`, true);
    return false;
  } finally {
    busy(id, false);
  }
  if (!quiet) {
    toast('ok', `已${name}`);
    log(`已${name}`);
  }
  return true;
}

/** 连接网络：选中的节点 → 起核心 → 验证并绑定出口 → 开闸并等客体确认通路。 */
export function connectNetwork(node: string): Promise<boolean> {
  return perform('network.connect', '连接网络', async () => {
    if (!node) throw new Error('还没有选择出口节点');
    const r = await apiPost<{ country: string }>('/api/network-verify', { node });
    toast('ok', `已连接网络 · 出口 ${r.country || '未知'}`);
    log(`已连接网络，出口 ${r.country || '未知'}`);
  }, true);
}

export function disconnectNetwork(): Promise<boolean> {
  return perform('network.disconnect', '断开网络', async () => {
    await apiPost('/api/gate/close', {});
  });
}

/** 安全检查在自己的线程里跑；这里等它结束，再把报告的结论说出来。 */
export function runSecurityCheck(budgetMs = 180_000): Promise<boolean> {
  return perform('security.check', '运行安全检查', async () => {
    await apiPost('/api/security-check', {});
    const deadline = Date.now() + budgetMs;
    let state: SecurityCheckStateResponse | null = null;
    while (Date.now() < deadline) {
      state = await apiGet<SecurityCheckStateResponse>('/api/security-check', { token: true });
      if (!state.running) break;
      await wait(1000);
    }
    const report = state?.report;
    if (!state || state.running || !report) throw new Error(`等了 ${Math.round(budgetMs / 1000)} 秒没有结束`);
    const uncovered = report.not_enforced ? `，${report.not_enforced} 项没有强制执行` : '';
    if (!report.passed) throw new Error(`${report.escaped} 项没有通过${uncovered}`);
    toast('ok', `安全检查通过：${report.contained} 项${uncovered}`);
    log(`安全检查通过：${report.contained} 项通过${uncovered}`);
  }, true);
}

/** 启动要几分钟：请求立刻回 202，结果看这次运行自己的事件。 */
export function startEnvironment(): Promise<boolean> {
  return perform('environment.start', '启动环境', async () => {
    const r = await apiPost<{ run_id?: number }>('/api/up', {});
    if (!r.run_id) return;
    if (!(await waitForRun('up', r.run_id, 15 * 60_000))) throw new Error('环境没有启动起来——详情见 workbench 日志');
  });
}

/** 停止在自己的请求里跑完（半分钟左右），回来就是停了。 */
export function stopEnvironment(): Promise<boolean> {
  return perform('environment.stop', '停止环境', async () => {
    await apiPost('/api/stop', {});
  });
}

/** 重建会删掉环境里的全部数据；请求体沿用现在的规格。 */
export function rebuildEnvironment(specs: { memory_bytes: number; cpus: number } | null): Promise<boolean> {
  return perform('environment.rebuild', '重建环境', async () => {
    if (!specs) throw new Error('还不知道环境现在的规格，没法照原样重建');
    const gib = Math.round(specs.memory_bytes / 2 ** 30);
    if (!Number.isInteger(gib) || gib < 1) throw new Error('内存规格不合法');
    const r = await apiPost<{ run_id?: number }>('/api/setup', { memory: gib, cpus: specs.cpus });
    if (!r.run_id) return;
    if (!(await waitForRun('setup', r.run_id, 30 * 60_000))) throw new Error('环境没有重建成功——详情见 workbench 日志');
  });
}

/**
 * 懒安装：先看装没装；装了就直接开页签；没装、装得了就装（客体里跑，可能要
 * 几分钟），装好直接开；装不了就说为什么。
 */
export async function openAgent(id: string): Promise<boolean> {
  const agent = agentsStore.get().find((a) => a.id === id);
  if (!agent) return false;
  let installed = false;
  try {
    installed = (await apiPost<{ installed: boolean }>('/api/agents/detect', { id })).installed;
  } catch (e) {
    toast('warn', `没法确认 ${agent.name} 装没装：${said(e)}（环境在运行吗？）`);
    return false;
  }
  if (installed) return true;
  if (!agent.installable) {
    toast('warn', `${agent.name} 需要手动安装——${agent.note}`);
    log(`${agent.name} 需要手动安装——${agent.note}`, true);
    return false;
  }
  return perform(`agent:${id}`, `安装 ${agent.name}`, async () => {
    await apiPost('/api/agents/install', { id });
  });
}
