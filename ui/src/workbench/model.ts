// 工作台的纯逻辑：页签、盾牌、状态栏的文字和命令清单。不碰 DOM 和网络，
// 这里的一切都进单测。文字只来自后端真实字段：盾牌、原因、推荐动作和每一行
// 的证据都是 readiness.rs 判定好的，这里不重算、不猜（PRODUCT-PROMPT §7 护栏一）。
import type { ReadinessActionId, ReadinessRowId, StatusResponse } from '../api/types.gen';
import type { PaletteGroup } from '../ui/react/shell';

export type Status = Partial<StatusResponse>;

/* ---------- 页签 ---------- */
export type TabKind = 'agent' | 'terminal';
export interface Tab {
  id: string;
  kind: TabKind;
  /** 这条会话是哪个 Agent 的；普通终端为 null。 */
  agent: string | null;
  title: string;
  hasOutput: boolean;
}
export interface Tabs {
  tabs: Tab[];
  active: string | null;
}
export const NO_TABS: Tabs = { tabs: [], active: null };

let nextTerminal = 1;
export function newTerminalTab(): Tab {
  return { id: `term-${nextTerminal++}`, kind: 'terminal', agent: null, title: '终端', hasOutput: false };
}
export function newAgentTab(agent: string, title: string): Tab {
  return { id: `agent-${agent}`, kind: 'agent', agent, title, hasOutput: false };
}

/** 同一个 Agent 只有一个页签（它的会话只有一条）；普通终端每开一次多一个。 */
export function openTab(state: Tabs, tab: Tab): Tabs {
  if (tab.kind === 'agent') {
    const existing = state.tabs.find((t) => t.id === tab.id);
    if (existing) return { tabs: state.tabs, active: existing.id };
  }
  return { tabs: [...state.tabs, tab], active: tab.id };
}
export function closeTab(state: Tabs, id: string): Tabs {
  const at = state.tabs.findIndex((t) => t.id === id);
  if (at < 0) return state;
  const tabs = state.tabs.filter((t) => t.id !== id);
  if (state.active !== id) return { tabs, active: state.active };
  const neighbour = tabs[Math.min(at, tabs.length - 1)] ?? null;
  return { tabs, active: neighbour ? neighbour.id : null };
}
export function selectTab(state: Tabs, id: string): Tabs {
  return state.tabs.some((t) => t.id === id) ? { ...state, active: id } : state;
}
/** 非激活页签来了输出才点圆点；看着它的那个页签不点。 */
export function markOutput(state: Tabs, id: string): Tabs {
  return { ...state, tabs: state.tabs.map((t) => (t.id === id && state.active !== id ? { ...t, hasOutput: true } : t)) };
}

/* ---------- 盾牌与状态栏 ---------- */
export type ShieldTone = 'ok' | 'warn' | 'bad' | 'off';
export function shieldTone(shield: StatusResponse['readiness']['shield'] | undefined): ShieldTone {
  switch (shield) {
    case 'ok': return 'ok';
    case 'attention': return 'warn';
    case 'down': return 'bad';
    default: return 'off';
  }
}
/** serve 没应答时盾牌是灰的「状态未知」，不装绿。 */
export function shieldOf(status: Status | null): { tone: ShieldTone; text: string } {
  if (!status?.readiness) return { tone: 'off', text: '状态未知' };
  return { tone: shieldTone(status.readiness.shield), text: status.readiness.label || '状态未知' };
}
/** 环境起了名字就用名字；没起就老实说没起。实例名里带哈希，不当主信息。 */
export function environmentName(status: Status | null): string {
  return status?.environment?.name?.trim() || '未命名环境';
}
/** 后端只给总量：用量还没有来源，所以不写「已用 / 总量」。 */
export function memoryText(bytes: number | null | undefined): string | null {
  if (!bytes || bytes <= 0) return null;
  const gb = bytes / 2 ** 30;
  return `${Number.isInteger(gb) ? gb : gb.toFixed(1)} GB`;
}
export interface StatusItem { key: ReadinessRowId; text: string }
/** 状态栏从左到右：环境、网络、安全检查。每项是名字加 Rust 给的证据文字。 */
export function statusItems(status: Status | null): StatusItem[] {
  const readiness = status?.readiness;
  if (!readiness) return [];
  const line = (id: ReadinessRowId) => readiness.rows.find((r) => r.id === id);
  const environment = [environmentName(status), line('environment')?.evidence ?? '未提供', memoryText(status?.environment?.specs?.memory_bytes)]
    .filter(Boolean).join(' · ');
  // 出口国别是真实字段（出口证据采样）；闸没开着就不提它。
  const exit = status?.gate?.state === 'open' && status.exit?.country ? ` · 出口 ${status.exit.country}` : '';
  return [
    { key: 'environment', text: environment },
    { key: 'network', text: line('network') ? `${line('network')?.evidence}${exit}` : '未提供' },
    { key: 'security_check', text: `安全检查 ${line('security_check')?.evidence ?? '未提供'}` },
  ];
}

export interface BannerView {
  tone: 'warn' | 'bad';
  text: string;
  action?: ReadinessActionId;
  actionLabel?: string;
}
/** 横幅只在盾牌是琥珀或红色时出现；一句话是 Rust 给的原因，动作也是。 */
export function bannerOf(status: Status | null): BannerView | null {
  const readiness = status?.readiness;
  if (!readiness || (readiness.shield !== 'down' && readiness.shield !== 'attention')) return null;
  return {
    tone: readiness.shield === 'down' ? 'bad' : 'warn',
    text: readiness.reason || readiness.label,
    action: readiness.action?.id,
    actionLabel: readiness.action?.label,
  };
}

/* ---------- 命令面板 ---------- */
export interface AgentBrief { id: string; name: string; kind: string; installable: boolean }

export type CommandId =
  | 'terminal.new' | 'network.connect' | 'network.disconnect' | 'security.check'
  | 'environment.start' | 'environment.stop' | `agent.open:${string}`;

/** 现在能做的命令：只列后端此刻真的会接的。 */
export function commands(status: Status | null, agents: AgentBrief[]): PaletteGroup[] {
  const running = status?.vm_running === true;
  const gate = status?.gate?.state;
  const network = status?.readiness?.rows.find((r) => r.id === 'network');
  const connect = network?.action?.id === 'connect' || network?.action?.id === 'reconnect';  const security = status?.readiness?.rows.find((r) => r.id === 'security_check');
  const groups: PaletteGroup[] = [{ label: '动作', items: [
    { id: 'terminal.new', label: '打开终端', keywords: ['terminal', '⌘t'], meta: '⌘T' },
    ...(running && connect && status?.selected ? [{ id: 'network.connect', label: network?.action?.label ?? '连接网络', keywords: ['联网', '网络', 'connect'] }] : []),
    ...(running && (gate === 'open' || gate === 'checking') ? [{ id: 'network.disconnect', label: '断开网络', keywords: ['联网', '网络', 'disconnect'] }] : []),
    ...(running && security?.action?.id === 'run_security_check' ? [{ id: 'security.check', label: security.action.label, keywords: ['检查', '安全', 'check'] }] : []),
    ...(running ? [{ id: 'environment.stop', label: '停止环境', keywords: ['环境', 'stop'] }] : [{ id: 'environment.start', label: '启动环境', keywords: ['环境', 'start'] }]),
  ] }];
  if (agents.length) {
    groups.push({ label: 'Agent', items: agents.map((a) => ({ id: `agent.open:${a.id}`, label: `打开 ${a.name}`, keywords: ['agent', a.kind] })) });
  }
  return groups;
}
export function commandId(id: string): CommandId {
  return id as CommandId;
}
