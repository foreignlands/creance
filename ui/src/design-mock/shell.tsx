// 应用壳静态稿 — DESIGN-SPEC §4 几何 + §6 逐屏目标。
// 写死数据，不接后端；每个屏由 ?s=s1..s6,w 选择，?theme=dark|light 选主题。
import type { ReactNode } from 'react';
import {
  ShieldIndicator, StatusBarItem, StatusBarSep, Tab, EnvListItem, AgentTile,
} from '../ui/react';
import {
  Boxes, Folder, Bot, UserRound, Settings, Terminal, AppWindow, Globe, Plus, MoreHorizontal, ChevronRight,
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
      <button className="c-activity__button" title={disabled ? '完成设置后可用' : '设置'} disabled={disabled}>
        <Settings size={20} />
      </button>
    </div>
  );
}

/* 侧栏：环境列表 + Agent */
export function Sidebar({ children }: { children?: ReactNode }) {
  return (
    <div className="c-sidebar">
      <div className="c-sidebar__scroll">
        {children ?? (
          <>
            <div className="c-sidebar__section">
              <div className="c-sidebar__heading">环境</div>
              <EnvListItem name="主号-US" region="US" state="ok" meta="3.2 GB" selected />
              <EnvListItem name="备用-HK" region="HK" state="off" />
            </div>
            <div className="c-sidebar__section">
              <div className="c-sidebar__heading">Agent</div>
              <AgentTile icon={<Terminal size={24} />} name="终端" state="running" />
              <AgentTile icon={<Bot size={24} />} name="Claude Code" state="installed" />
              <AgentTile icon={<Bot size={24} />} name="Codex" state="not-installed" />
              <AgentTile icon={<AppWindow size={24} />} name="桌面" state="installed" />
              <AgentTile icon={<Globe size={24} />} name="浏览器" state="installed" />
            </div>
          </>
        )}
      </div>
    </div>
  );
}

/* 页签条 */
export function TabBar({ children }: { children?: ReactNode }) {
  return (
    <div className="c-tabbar">
      {children ?? (
        <>
          <Tab label="Claude Code" icon={<Bot size={14} />} active onClose={() => {}} />
          <Tab label="终端" icon={<Terminal size={14} />} hasOutput onClose={() => {}} />
          <Tab label="桌面" icon={<AppWindow size={14} />} onClose={() => {}} />
        </>
      )}
      <button className="c-icon-button" style={{ alignSelf: 'center' }}><Plus size={16} /></button>
      <div style={{ flex: 1 }} />
      <button className="c-icon-button" style={{ alignSelf: 'center' }}><MoreHorizontal size={16} /></button>
    </div>
  );
}

/* 底部抽屉 */
export function Drawer({ expanded = false, children }: { expanded?: boolean; children?: ReactNode }) {
  return (
    <div className={`c-drawer ${expanded ? '' : 'c-drawer--collapsed'}`}>
      <div className="c-drawer__header">
        <span className="c-drawer__chev" style={{ transform: expanded ? 'rotate(90deg)' : 'none', transition: 'transform var(--dur-med) var(--ease)' }}><ChevronRight size={14} /></span>
        <span>任务 <span className="c-drawer__count">{expanded ? '1' : '0'}</span></span>
        <span>审批 <span className="c-drawer__count">0</span></span>
        <span>日志</span>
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
            <StatusBarItem>主号-US · 运行中 · 3.2 GB</StatusBarItem>
            <StatusBarSep />
            <StatusBarItem>出口 US · 12 秒前验证</StatusBarItem>
            <StatusBarSep />
            <StatusBarItem>安全检查 全部通过</StatusBarItem>
          </>
        )}
      </div>
    </div>
  );
}

/* 整壳 */
export function Shell({ workspace, drawer, statusbar, sidebar, native = false, drawerExpanded = false }: {
  workspace: ReactNode; drawer?: ReactNode; statusbar?: ReactNode; sidebar?: ReactNode;
  native?: boolean; drawerExpanded?: boolean;
}) {
  return (
    <div className="c-shell" data-shell={native ? 'native' : 'browser'}>
      <ActivityBar />
      <Sidebar>{sidebar}</Sidebar>
      <div className="c-workspace">{workspace}</div>
      <Drawer expanded={drawerExpanded}>{drawer}</Drawer>
      <StatusBar>{statusbar}</StatusBar>
    </div>
  );
}
