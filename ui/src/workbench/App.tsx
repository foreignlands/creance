// 工作台：应用壳（活动栏、侧栏、页签、抽屉、状态栏）接真实数据。结构全部来自
// 生产组件库（ui/react），文字全部来自后端（readiness.rs 的判定）；这里只做
// 拼装，并把每个动作接到 serve 真的会接的请求上。没有内联事件、没有内联 style。
import { Fragment, useCallback, useEffect, useMemo, useRef, useState } from 'react';
import type { ReactNode } from 'react';
import { apiPost } from '../api/client';
import type { AgentInfo, ReadinessActionId, ReadinessResponse, StatusResponse } from '../api/types.gen';
import {
  ActivityBar, AgentTile, AppShell, Banner, Button, CommandPalette, Dialog, Drawer, EmptyState, EnvListItem,
  IconButton, LogViewer, ShieldIndicator, Sidebar, SidebarSection, StatusBar, StatusBarItem, StatusBarSep,
  StatusBarSpacer, Tab, TabBar, TaskRow, Toast, useCommandPaletteHotkey, type AgentState, type PaletteGroup,
} from '../ui/react';
import { Bot, Boxes, Folder, Info, MoreHorizontal, Plus, Settings, Shield, Terminal, UserRound, X } from '../ui/icons';
import {
  connectNetwork, disconnectNetwork, openAgent, rebuildEnvironment, runSecurityCheck, startEnvironment, stopEnvironment,
} from './actions';
import {
  bannerOf, closeTab, commandId, commands, environmentName, markOutput, memoryText, newAgentTab, newTerminalTab,
  NO_TABS, openTab, selectTab, shieldOf, statusItems, type Status, type Tab as WorkTab, type Tabs,
} from './model';
import { agentsStore, busyStore, drawerStore, logStore, statusStore, toastStore, useStore, type LogLine } from './store';
import { TerminalPane } from './TerminalPane';

type PanelId = 'env' | 'proj' | 'agent' | 'acct' | 'settings';
const ACTIVITY = [
  { id: 'env', label: '环境', icon: <Boxes size={20} /> },
  { id: 'proj', label: '项目', icon: <Folder size={20} /> },
  { id: 'agent', label: 'Agent', icon: <Bot size={20} /> },
  { id: 'acct', label: '账号', icon: <UserRound size={20} /> },
];
const ACTIVITY_FOOTER = [{ id: 'settings', label: '设置', icon: <Settings size={20} /> }];
const SETTINGS_NAV = ['网络', 'Agent', '钥匙串', '诊断', '关于'];
/** 忙碌的命令在抽屉「任务」里的名字。 */
const TASK_NAMES: Record<string, string> = {
  'network.connect': '连接网络', 'network.disconnect': '断开网络', 'security.check': '安全检查',
  'environment.start': '启动环境', 'environment.stop': '停止环境', 'environment.rebuild': '重建环境',
};
const ROW_TITLES: Record<ReadinessResponse['rows'][number]['id'], string> = {
  environment: '环境', network: '网络', security_check: '安全检查',
};
const TABS_KEY = 'creance.tabs';

const VERSION = `creance ${__CREANCE_VERSION__.split('.').slice(0, 2).join('.')}`;

interface ConfirmAsk { title: string; body: string; confirm: string; run: () => void }

/** 上次开着哪些页签（只记种类、Agent 和标题）：刷新之后照原样重开，会话是新连的。 */
function restoreTabs(): Tabs {
  try {
    const raw = sessionStorage.getItem(TABS_KEY);
    if (!raw) return NO_TABS;
    const saved = JSON.parse(raw) as { tabs: Array<{ kind: unknown; agent: unknown; title: unknown }>; active: unknown };
    const tabs = saved.tabs.flatMap((t) => {
      if (typeof t.title !== 'string') return [];
      if (t.kind === 'terminal') return [newTerminalTab()];
      if (t.kind === 'agent' && typeof t.agent === 'string') return [newAgentTab(t.agent, t.title)];
      return [];
    });
    const active = typeof saved.active === 'string' && tabs.some((t) => t.agent === saved.active?.replace(/^agent-/, ''))
      ? tabs.find((t) => t.agent === saved.active.replace(/^agent-/, ''))?.id ?? null
      : (tabs[0]?.id ?? null);
    return { tabs, active };
  } catch {
    return NO_TABS;
  }
}

function isNative(): boolean {
  return '__TAURI_INTERNALS__' in window;
}

export function App() {
  const status = useStore(statusStore);
  const agents = useStore(agentsStore);
  const busies = useStore(busyStore);
  const logLines = useStore(logStore);
  const drawer = useStore(drawerStore);
  const [panel, setPanel] = useState<PanelId>('env');
  const [tabs, setTabs] = useState<Tabs>(restoreTabs);
  const [palette, setPalette] = useState(false);
  const [securityPanel, setSecurityPanel] = useState(false);
  const [confirm, setConfirm] = useState<ConfirmAsk | null>(null);
  const [detected, setDetected] = useState<Record<string, boolean>>({});
  const [about, setAbout] = useState(false);

  useEffect(() => {
    sessionStorage.setItem(TABS_KEY, JSON.stringify({
      tabs: tabs.tabs.map(({ kind, agent, title }) => ({ kind, agent, title })),
      active: tabs.active,
    }));
  }, [tabs]);

  // Agent 装没装：环境运行着的时候问一遍，给侧栏和 Agent 面板的磁贴用。
  const running = status?.vm_running === true;
  useEffect(() => {
    setDetected({});
    if (!running) return;
    let cancelled = false;
    const list = agentsStore.get();
    void Promise.all(list.map((a) => apiPost<{ installed: boolean }>('/api/agents/detect', { id: a.id })
      .then((d) => [a.id, d.installed] as const, () => null)))
      .then((rows) => {
        if (!cancelled) setDetected(Object.fromEntries(rows.filter((r): r is readonly [string, boolean] => r !== null)));
      });
    return () => { cancelled = true; };
  }, [running, agents]);

  const openTerminal = useCallback(() => setTabs((s) => openTab(s, newTerminalTab())), []);
  const openAgentTab = useCallback(async (id: string) => {
    const agent = agentsStore.get().find((a) => a.id === id);
    if (!agent) return;
    if (agent.kind !== 'cli') {
      // 桌面和浏览器页签是下一批的事；先说清楚，不假装打开。
      toastStore.set([...toastStore.get(), { id: Date.now(), tone: 'info', text: `${agent.name} 的页签在下一批接上` }]);
      return;
    }
    if (await openAgent(id)) setTabs((s) => openTab(s, newAgentTab(id, agent.name)));
  }, []);
  const mark = useCallback((id: string) => setTabs((s) => markOutput(s, id)), []);
  const openSecurityPanel = useCallback(() => setSecurityPanel(true), []);

  const tabCount = tabs.tabs.length;
  const run = useCallback((id: string) => {
    const s = statusStore.get();
    switch (id) {
      case 'terminal.new': openTerminal(); break;
      case 'network.connect': case 'connect': case 'reconnect': case 'reauthorize':
        void connectNetwork(s?.selected ?? ''); break;
      case 'network.disconnect':
        setConfirm({ title: '断开网络？', body: '环境里正在联网的任务会中断。终端和文件不受影响。', confirm: '断开网络', run: () => void disconnectNetwork() });
        break;
      case 'security.check': case 'run_security_check': void runSecurityCheck(); break;
      case 'environment.start': case 'start_environment': void startEnvironment(); break;
      case 'environment.stop':
        setConfirm({
          title: '停止环境？',
          body: `${tabCount ? `${tabCount} 个页签会断开，` : ''}环境里正在运行的任务都会停。登录态和文件保留。`,
          confirm: '停止环境',
          run: () => { setTabs(NO_TABS); void stopEnvironment(); },
        });
        break;
      case 'rebuild_environment':
        setConfirm({
          title: '重建环境？', body: '环境里的所有数据都会被删除，包括登录态和文件。此操作不可撤销。',
          confirm: '重建环境', run: () => void rebuildEnvironment(s?.environment?.specs ?? null),
        });
        break;
      case 'create_environment': case 'start_setup': window.location.assign('/next.html'); break;
      case 'open_agents': setPanel('agent'); break;
      default:
        if (id.startsWith('agent.open:')) void openAgentTab(id.slice('agent.open:'.length));
    }
  }, [openTerminal, openAgentTab, tabCount]);

  const openPalette = useCallback(() => setPalette(true), []);
  useCommandPaletteHotkey(openPalette);
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 't') { e.preventDefault(); openTerminal(); }
      else if (e.key === 'Escape' && securityPanel) setSecurityPanel(false);
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [openTerminal, securityPanel]);

  const groups = useMemo<PaletteGroup[]>(() => commands(status, agents).map((g) => ({
    ...g, items: g.items.map((it) => (busies.has(it.id) ? { ...it, meta: '进行中…' } : it)),
  })), [status, agents, busies]);
  const banner = bannerOf(status);
  const shield = shieldOf(status);

  const settingsItem = (label: string) => {
    if (label === '关于') setAbout(true);
    else drawerStore.set({ expanded: true, tab: 'logs' }), logStore.set([{ at: Date.now(), text: `「${label}」在下一批接上；现在要做这些事，用下面的按钮回到旧工作台。` }, ...logStore.get()].slice(0, 200));
  };

  return (
    <AppShell
      native={isNative()}
      activity={<ActivityBar items={ACTIVITY} footer={ACTIVITY_FOOTER} active={panel} onSelect={(id) => setPanel(id as PanelId)} />}
      sidebar={(
        <SidePanel
          panel={panel} status={status} agents={agents} detected={detected} busies={busies}
          shield={shield} onOpenAgent={(id) => void openAgentTab(id)} onOpenTerminal={openTerminal}
          onOpenSecurityPanel={openSecurityPanel} onSearch={openPalette} onSettingsItem={settingsItem}
        />
      )}
      workspace={(
        <>
          {banner && <Banner tone={banner.tone} text={banner.text} action={banner.actionLabel} onAction={banner.action ? () => run(banner.action) : undefined} onDetail={openSecurityPanel} />}
          {!status && <Banner tone="warn" text="工作台连不上本地服务（serve）。环境本身不受影响；重新打开 creance 再试。" />}
          <TabBar
            leading={<IconButton className="c-tabbar__action" aria-label="新建页签" title="新建终端页签" onClick={openTerminal}><Plus size={16} /></IconButton>}
            trailing={<IconButton className="c-tabbar__action" aria-label="更多" title="更多" onClick={openPalette}><MoreHorizontal size={16} /></IconButton>}
          >
            {tabs.tabs.map((t) => (
              <Tab key={t.id} label={t.title} icon={t.kind === 'agent' ? <Bot size={14} /> : <Terminal size={14} />}
                active={t.id === tabs.active} hasOutput={t.hasOutput}
                onSelect={() => setTabs((s) => selectTab(s, t.id))} onClose={() => setTabs((s) => closeTab(s, t.id))} />
            ))}
          </TabBar>
          <WorkArea tabs={tabs} agents={agents} busies={busies} mark={mark}
            onNewTerminal={openTerminal} onOpenAgent={(id) => void openAgentTab(id)} onPickAgent={() => setPanel('agent')} />
        </>
      )}
      drawer={(
        <Drawer
          expanded={drawer.expanded}
          onToggle={() => drawerStore.set({ ...drawerStore.get(), expanded: !drawerStore.get().expanded })}
          tabs={[{ id: 'tasks', label: '任务', count: busies.size, live: busies.size > 0 }, { id: 'approvals', label: '审批', count: 0 }, { id: 'logs', label: '日志' }]}
          activeTab={drawer.tab}
          onTab={(id) => drawerStore.set({ ...drawerStore.get(), tab: id as typeof drawer.tab })}
        >
          <DrawerBody tab={drawer.tab} busies={busies} logLines={logLines} />
        </Drawer>
      )}
      statusbar={<StatusBarView status={status} shield={shield} onOpenSecurityPanel={openSecurityPanel} />}
      overlay={(
        <>
          {securityPanel && (
            <>
              <div className="wb-dismiss" onClick={() => setSecurityPanel(false)} />
              <SecurityPanel status={status} onClose={() => setSecurityPanel(false)} onAction={run} />
            </>
          )}
          {confirm && (
            <div className="c-dialog-scrim" onMouseDown={(e) => { if (e.target === e.currentTarget) setConfirm(null); }}>
              <Dialog title={confirm.title} body={confirm.body}>
                <Button onClick={() => setConfirm(null)}>取消</Button>
                <Button variant="danger" onClick={() => { const { run: go } = confirm; setConfirm(null); go(); }}>{confirm.confirm}</Button>
              </Dialog>
            </div>
          )}
          {about && (
            <div className="c-dialog-scrim" onMouseDown={(e) => { if (e.target === e.currentTarget) setAbout(false); }}>
              <Dialog title={VERSION} body={`后端：${status?.runtime?.backend ?? '还不知道'}。界面只显示后端真实给出的字段。`}>
                <Button variant="primary" onClick={() => setAbout(false)}>好</Button>
              </Dialog>
            </div>
          )}
          <CommandPalette open={palette} groups={groups} onRun={(id) => { setPalette(false); run(commandId(id)); }} onClose={() => setPalette(false)} />
          <ToastStack />
        </>
      )}
    />
  );
}

/* ---------- 侧栏：环境（当前环境 + Agent 入口 + 高级）或其他面板 ---------- */
function SidePanel({ panel, status, agents, detected, busies, shield, onOpenAgent, onOpenTerminal, onOpenSecurityPanel, onSearch, onSettingsItem }: {
  panel: PanelId; status: Status | null; agents: AgentInfo[]; detected: Record<string, boolean>; busies: ReadonlySet<string>;
  shield: { tone: 'ok' | 'warn' | 'bad' | 'off'; text: string };
  onOpenAgent: (id: string) => void; onOpenTerminal: () => void; onOpenSecurityPanel: () => void; onSearch: () => void;
  onSettingsItem: (label: string) => void;
}) {
  const more = <IconButton aria-label="更多"><MoreHorizontal size={16} /></IconButton>;
  const tileState = (a: AgentInfo): AgentState => {
    if (busies.has(`agent:${a.id}`)) return 'installing';
    if (!a.installable) return 'unavailable';
    return detected[a.id] === undefined ? 'not-installed' : detected[a.id] ? 'installed' : 'not-installed';
  };
  const tiles = agents.map((a) => (
    <AgentTile key={a.id} icon={<Bot size={16} />} name={a.name} state={tileState(a)} hint={a.installable ? a.note || a.name : `不可用：${a.note}`}
      onClick={() => onOpenAgent(a.id)} />
  ));
  const envState = shield.tone === 'off' ? 'off' : shield.tone;
  const region = status?.exit?.country ?? status?.exit_bind?.country_code ?? '未验证';
  if (panel === 'env') {
    return (
      <Sidebar title="环境" onSearch={onSearch} actions={more}>
        <SidebarSection>
          <EnvListItem name={environmentName(status)} region={region} state={envState} label={shield.text}
            meta={memoryText(status?.environment?.specs?.memory_bytes) ?? undefined} selected onClick={onOpenSecurityPanel} />
        </SidebarSection>
        <SidebarSection heading="Agent">{tiles}</SidebarSection>
        <SidebarSection heading="高级">
          <AgentTile icon={<Terminal size={16} />} name="终端" state="installed" onClick={onOpenTerminal} />
        </SidebarSection>
      </Sidebar>
    );
  }
  if (panel === 'agent') {
    return <Sidebar title="Agent" actions={more}><SidebarSection heading="全部 Agent">{tiles}</SidebarSection></Sidebar>;
  }
  if (panel === 'acct') {
    return (
      <Sidebar title="账号" actions={more}>
        <SidebarSection heading="这个环境的身份">
          <p className="wb-note">主机名：{status?.environment?.hostname || '未提供'}</p>
          <p className="wb-note">出口地区：{region}</p>
          <p className="wb-note">账号和身份卡在后面几批接上。</p>
        </SidebarSection>
      </Sidebar>
    );
  }
  if (panel === 'settings') {
    return (
      <Sidebar title="设置" actions={more}>
        <SidebarSection>
          <div className="c-menu">
            {SETTINGS_NAV.map((label) => (
              <button key={label} type="button" className="c-menu__item" onClick={() => onSettingsItem(label)}>{label}</button>
            ))}
          </div>
        </SidebarSection>
        <SidebarSection>
          <p className="wb-note">网络、Agent、钥匙串和诊断在下一批接上。</p>
          <Button onClick={() => window.location.assign('/index.html')}>回到旧工作台</Button>
        </SidebarSection>
      </Sidebar>
    );
  }
  return (
    <Sidebar title="项目" actions={more}>
      <SidebarSection><p className="wb-note">项目在后面几批接上。</p></SidebarSection>
    </Sidebar>
  );
}

/* ---------- 工作区：页签内容，或者空态 ---------- */
function WorkArea({ tabs, agents, busies, mark, onNewTerminal, onOpenAgent, onPickAgent }: {
  tabs: Tabs; agents: AgentInfo[]; busies: ReadonlySet<string>; mark: (id: string) => void;
  onNewTerminal: () => void; onOpenAgent: (id: string) => void; onPickAgent: () => void;
}) {
  if (tabs.tabs.length === 0) {
    const first = agents.find((a) => a.kind === 'cli' && a.installable);
    return (
      <EmptyState
        icon={<Bot size={24} />}
        title="让 Agent 开始工作"
        desc="选一个 Agent，第一次点会自动安装，装好直接打开。终端在侧栏的「高级」里。"
        primary={first ? <Button variant="primary" size="lg" busy={busies.has(`agent:${first.id}`)} onClick={() => onOpenAgent(first.id)}>打开 {first.name}</Button>
          : <Button variant="primary" size="lg" onClick={onNewTerminal}>打开终端</Button>}
        secondary={<Button size="lg" onClick={onPickAgent}>选择其他 Agent</Button>}
        hint={<>按 <kbd className="c-kbd">⌘ T</kbd> 随时新建页签</>}
      />
    );
  }
  return (
    <div className="wb-panes">
      {tabs.tabs.map((t: WorkTab) => (
        <TerminalPane key={t.id} agent={t.agent ?? 'terminal'} active={t.id === tabs.active} onOutput={() => mark(t.id)} />
      ))}
    </div>
  );
}

/* ---------- 状态栏：盾牌、环境、网络、安全检查 ---------- */
function StatusBarView({ status, shield, onOpenSecurityPanel }: { status: Status | null; shield: { tone: 'ok' | 'warn' | 'bad' | 'off'; text: string }; onOpenSecurityPanel: () => void }) {
  const items = statusItems(status);
  return (
    <StatusBar>
      <ShieldIndicator state={shield.tone} text={shield.text} onClick={onOpenSecurityPanel} />
      {items.map((it) => (
        <Fragment key={it.key}>
          <StatusBarSep />
          <StatusBarItem onClick={onOpenSecurityPanel}>{it.text}</StatusBarItem>
        </Fragment>
      ))}
      <StatusBarSpacer />
      <StatusBarItem>{VERSION}</StatusBarItem>
    </StatusBar>
  );
}

/* ---------- 抽屉：任务、审批、日志 ---------- */
function DrawerBody({ tab, busies, logLines }: { tab: 'tasks' | 'status' | 'logs'; busies: ReadonlySet<string>; logLines: LogLine[] }) {
  if (tab === 'logs') {
    return <LogViewer lines={[...logLines].reverse().map((l) => ({ ts: new Date(l.at).toLocaleTimeString(), text: l.text, error: l.error }))} />;
  }
  if (tab === 'approvals') return <p className="wb-note">没有等你批准的操作。审批在后面几批接上。</p>;
  const running = [...busies].filter((id) => TASK_NAMES[id]);
  if (running.length === 0) return <p className="wb-note">没有进行中的任务。</p>;
  return <>{running.map((id) => <TaskRow key={id} name={TASK_NAMES[id]} steps={4} currentStep={1} elapsed="" log="进行中" state="running" />)}</>;
}

/* ---------- 盾牌面板：「安全与连接」的三行和提醒 ---------- */
function SecurityPanel({ status, onClose, onAction }: { status: Status | null; onClose: () => void; onAction: (id: ReadinessActionId) => void }) {
  const first = useRef<HTMLButtonElement>(null);
  useEffect(() => { first.current?.focus(); }, []);
  const readiness = status?.readiness;
  return (
    <div className="c-popover wb-panel" role="dialog" aria-modal="false" aria-label="安全与连接">
      <div className="wb-panel__head">
        <Shield size={14} />
        <span>安全与连接</span>
        <IconButton aria-label="关闭" ref={first} onClick={onClose}><X size={12} /></IconButton>
      </div>
      {readiness?.rows.map((row) => (
        <div className="wb-panel__row" key={row.id}>
          <span className={`wb-panel__dot wb-panel__dot--${row.state}`} />
          <span className="wb-panel__title">{ROW_TITLES[row.id]}</span>
          <span className="wb-panel__evidence">{row.evidence}</span>
          {row.action && <Button size="sm" onClick={() => onAction(row.action!.id)}>{row.action.label}</Button>}
        </div>
      ))}
      {readiness?.reminders.length ? (
        <div className="wb-panel__reminders">
          {readiness.reminders.map((text) => <p key={text}><Info size={12} /> {text}</p>)}
        </div>
      ) : null}
    </div>
  );
}

/* ---------- 提示：右下角，状态栏上方 ---------- */
function ToastStack() {
  const toasts = useStore(toastStore);
  return (
    <div className="wb-toasts" aria-live="polite">
      {toasts.map((t) => <Toast key={t.id} tone={t.tone} text={t.text} />)}
    </div>
  );
}

export const __workbenchInternals = { restoreTabs };
export type { ReactNode };
