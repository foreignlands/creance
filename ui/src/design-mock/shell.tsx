// 应用壳静态稿 — DESIGN-SPEC §4 几何 + §6 逐屏目标。
// 写死数据，不接后端；每个屏由 ?s=s1..s6,w 选择，?theme=dark|light 选主题。
import type { ReactNode } from 'react';
import {
  ShieldIndicator, StatusBarItem, StatusBarSep, Tab, EnvListItem, AgentTile,
} from '../ui/react';
import {
  Boxes, Folder, Bot, UserRound, Settings, Terminal, AppWindow, Globe, Plus, MoreHorizontal, ChevronRight, Search,
} from '../ui/icons';

/* 活动栏（S1 未设置态可整体禁用） */
export function ActivityBar({ active = 'env', disabled = false }: { active?: string; disabled?: boolean }) {
  const items = [
    { id: 'env', icon: <Boxes size={20} />, label: '环境' },
    { id: 'proj', icon: <Folder size={20} />, label: '项目' },
    { id: 'agent', icon: <Bot size={20} />, label: 'Agent' },
    { id: 'acct', icon: <UserRound size={20} />, label: '账号' },
  ];
  return (
    <div className="c-activity">
      {items.map((it) => (
        <button key={it.id} title={disabled ? '完成设置后可用' : it.label}
          className={`c-activity__button ${active === it.id && !disabled ? 'c-activity__button--active' : ''}`}
          disabled={disabled}>
          {it.icon}
        </button>
      ))}
      <div className="c-activity__spacer" />
      <button className={`c-activity__button ${active === 'settings' && !disabled ? 'c-activity__button--active' : ''}`}
        title={disabled ? '完成设置后可用' : '设置'} disabled={disabled}>
        <Settings size={20} />
      </button>
    </div>
  );
}

/* 侧栏：环境列表 + Agent */
export function Sidebar({ title = '环境', envState = 'ok', children }: { title?: string; envState?: 'ok' | 'warn' | 'bad'; children?: ReactNode }) {
  return (
    <div className="c-sidebar">
      <div className="c-sidebar__header">
        <span className="c-sidebar__title">{title}</span>
        <button className="c-icon-button" aria-label="更多"><MoreHorizontal size={16} /></button>
      </div>
      <button className="c-sidebar__search">
        <Search size={14} />
        <span className="c-sidebar__searchtext">搜索或执行操作</span>
        <kbd className="c-kbd">⌘K</kbd>
      </button>
      <div className="c-sidebar__scroll">
        {children ?? (
          <>
            <div className="c-sidebar__section">
              <EnvListItem name="主号-US" region="美国" state={envState} label={envState === 'bad' ? '网络已断开' : undefined} meta="3.2 / 24 GB" selected />
            </div>
            <div className="c-sidebar__section">
              <div className="c-sidebar__heading">Agent</div>
              <AgentTile icon={<Bot size={16} />} name="Claude Code" state="running" />
              <AgentTile icon={<Bot size={16} />} name="Codex" state="not-installed" hint="点击安装" />
              <AgentTile icon={<AppWindow size={16} />} name="桌面" state="installed" />
              <AgentTile icon={<Globe size={16} />} name="浏览器" state="installed" />
            </div>
            <div className="c-sidebar__section">
              <div className="c-sidebar__heading">高级</div>
              <AgentTile icon={<Terminal size={16} />} name="终端" state="installed" />
            </div>
          </>
        )}
      </div>
    </div>
  );
}

/* 页签条 */
export function TabBar({ children, terminal = true }: { children?: ReactNode; terminal?: boolean }) {
  return (
    <div className={`c-tabbar ${terminal ? 'c-tabbar--terminal' : ''}`}>
      {children !== undefined ? children : (
        <>
          <Tab label="Claude Code" icon={<Bot size={14} />} active onClose={() => {}} />
          <Tab label="终端" icon={<Terminal size={14} />} hasOutput onClose={() => {}} />
          <Tab label="桌面" icon={<AppWindow size={14} />} onClose={() => {}} />
          <Tab label="浏览器" icon={<Globe size={14} />} onClose={() => {}} />
        </>
      )}
      <button className="c-icon-button c-tabbar__action" aria-label="新建页签"><Plus size={16} /></button>
      <div className="c-tabbar__spacer" />
      <button className="c-icon-button c-tabbar__action" aria-label="更多"><MoreHorizontal size={16} /></button>
    </div>
  );
}

/* 底部抽屉 */
export function Drawer({ expanded = false, taskCount = 0, children }: { expanded?: boolean; taskCount?: number; children?: ReactNode }) {
  return (
    <div className={`c-drawer ${expanded ? 'c-drawer--expanded' : 'c-drawer--collapsed'}`}>
      <div className="c-drawer__header">
        <span className="c-drawer__chev"><ChevronRight size={14} /></span>
        <span className={`c-drawer__tab ${expanded ? 'c-drawer__tab--active' : ''}`}>任务<span className={`c-drawer__count ${taskCount ? 'c-drawer__count--live' : ''}`}>{taskCount}</span></span>
        <span className="c-drawer__tab">审批<span className="c-drawer__count">0</span></span>
        <span className="c-drawer__tab">日志</span>
      </div>
      {expanded && <div className="c-drawer__body">{children}</div>}
    </div>
  );
}

/* 状态栏 */
export function StatusBar({ children }: { children?: ReactNode }) {
  return (
    <div className="c-statusbar-wrap">
      <div className="c-statusbar">
        {children ?? (
          <>
            <ShieldIndicator state="ok" text="已就绪" />
            <StatusBarSep />
            <StatusBarItem>主号-US · 运行中 · 3.2 / 24 GB</StatusBarItem>
            <StatusBarSep />
            <StatusBarItem>出口 US · 12 秒前验证</StatusBarItem>
            <StatusBarSep />
            <StatusBarItem>安全检查 通过 18 项 · 未覆盖 2 项</StatusBarItem>
            <span className="c-statusbar__spacer" />
            <StatusBarItem>creance 0.10</StatusBarItem>
          </>
        )}
      </div>
    </div>
  );
}

/* 整壳 */
export function Shell({ workspace, drawer, statusbar, sidebar, sidebarTitle, envState, active = 'env', native, drawerExpanded = false, taskCount = 0, overlay }: {
  workspace: ReactNode; drawer?: ReactNode; statusbar?: ReactNode; sidebar?: ReactNode; sidebarTitle?: string; envState?: 'ok' | 'warn' | 'bad';
  active?: string; native?: boolean; drawerExpanded?: boolean; taskCount?: number; overlay?: ReactNode;
}) {
  const isNative = native ?? new URLSearchParams(location.search).get('native') === '1';
  return (
    <div className="c-shell" data-shell={isNative ? 'native' : 'browser'}>
      <div className="c-shell__drag" />
      <ActivityBar active={active} />
      <Sidebar title={sidebarTitle} envState={envState}>{sidebar}</Sidebar>
      <div className="c-workspace">
        <div className="c-workspace__main">{workspace}</div>
        <Drawer expanded={drawerExpanded} taskCount={taskCount}>{drawer}</Drawer>
      </div>
      <StatusBar>{statusbar}</StatusBar>
      {overlay}
    </div>
  );
}
