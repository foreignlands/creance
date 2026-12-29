// 应用壳静态稿 — DESIGN-SPEC §4 几何 + §6 逐屏目标。
// 写死数据，不接后端；每个屏由 ?s=s1..s6,w 选择，?theme=dark|light 选主题。
// 结构全部来自生产组件（ui/react/shell.tsx），这里只喂静态数据。
import type { ReactNode } from 'react';
import {
  AppShell, ActivityBar as ActivityBarC, Sidebar as SidebarC, SidebarSection, TabBar as TabBarC, Tab,
  Drawer as DrawerC, StatusBar as StatusBarC, StatusBarSpacer, ShieldIndicator, StatusBarItem, StatusBarSep,
  EnvListItem, AgentTile,
} from '../ui/react';
import {
  Boxes, Folder, Bot, UserRound, Settings, Terminal, AppWindow, Globe, Plus, MoreHorizontal,
} from '../ui/icons';

const ACTIVITY = [
  { id: 'env', icon: <Boxes size={20} />, label: '环境' },
  { id: 'proj', icon: <Folder size={20} />, label: '项目' },
  { id: 'agent', icon: <Bot size={20} />, label: 'Agent' },
  { id: 'acct', icon: <UserRound size={20} />, label: '账号' },
];
const ACTIVITY_FOOTER = [{ id: 'settings', icon: <Settings size={20} />, label: '设置' }];

/* 活动栏（S1 未设置态可整体禁用） */
export function ActivityBar({ active = 'env', disabled = false }: { active?: string; disabled?: boolean }) {
  return <ActivityBarC items={ACTIVITY} footer={ACTIVITY_FOOTER} active={active}
    disabledReason={disabled ? '完成设置后可用' : undefined} />;
}

/* 侧栏：环境列表 + Agent */
export function Sidebar({ title = '环境', envState = 'ok', children }: { title?: string; envState?: 'ok' | 'warn' | 'bad'; children?: ReactNode }) {
  return (
    <SidebarC title={title} onSearch={() => {}}
      actions={<button className="c-icon-button" aria-label="更多"><MoreHorizontal size={16} /></button>}>
      {children ?? (
        <>
          <SidebarSection>
            <EnvListItem name="主号-US" region="美国" state={envState} label={envState === 'bad' ? '网络已断开' : undefined} meta="3.2 / 24 GB" selected />
          </SidebarSection>
          <SidebarSection heading="Agent">
            <AgentTile icon={<Bot size={16} />} name="Claude Code" state="running" />
            <AgentTile icon={<Bot size={16} />} name="Codex" state="not-installed" hint="确认后安装" />
            <AgentTile icon={<AppWindow size={16} />} name="桌面" state="installed" />
            <AgentTile icon={<Globe size={16} />} name="浏览器" state="installed" />
          </SidebarSection>
          <SidebarSection heading="高级">
            <AgentTile icon={<Terminal size={16} />} name="终端" state="installed" />
          </SidebarSection>
        </>
      )}
    </SidebarC>
  );
}

/* 页签条：不传 children 时给 S2 的默认四个页签 */
export function TabBar({ children }: { children?: ReactNode }) {
  return (
    <TabBarC
      leading={<button className="c-icon-button c-tabbar__action" aria-label="新建页签"><Plus size={16} /></button>}
      trailing={<button className="c-icon-button c-tabbar__action" aria-label="更多"><MoreHorizontal size={16} /></button>}>
      {children !== undefined ? children : (
        <>
          <Tab label="Claude Code" icon={<Bot size={14} />} active onClose={() => {}} />
          <Tab label="终端" icon={<Terminal size={14} />} hasOutput onClose={() => {}} />
          <Tab label="桌面" icon={<AppWindow size={14} />} onClose={() => {}} />
          <Tab label="浏览器" icon={<Globe size={14} />} onClose={() => {}} />
        </>
      )}
    </TabBarC>
  );
}

/* 底部抽屉 */
export function Drawer({ expanded = false, taskCount = 0, children }: { expanded?: boolean; taskCount?: number; children?: ReactNode }) {
  return (
    <DrawerC expanded={expanded} activeTab="tasks" tabs={[
      { id: 'tasks', label: '任务', count: taskCount, live: taskCount > 0 },
      { id: 'approvals', label: '审批', count: 0 },
      { id: 'logs', label: '日志' },
    ]}>{children}</DrawerC>
  );
}

/* 状态栏 */
export function StatusBar({ children }: { children?: ReactNode }) {
  return (
    <StatusBarC>
      {children ?? (
        <>
          <ShieldIndicator state="ok" text="已就绪" />
          <StatusBarSep />
          <StatusBarItem>主号-US · 运行中 · 3.2 / 24 GB</StatusBarItem>
          <StatusBarSep />
          <StatusBarItem>出口 US · 12 秒前验证</StatusBarItem>
          <StatusBarSep />
          <StatusBarItem>安全检查 通过 18 项 · 未覆盖 2 项</StatusBarItem>
          <StatusBarSpacer />
          <StatusBarItem>creance 0.10</StatusBarItem>
        </>
      )}
    </StatusBarC>
  );
}

/* 整壳 */
export function Shell({ workspace, drawer, statusbar, sidebar, sidebarTitle, envState, active = 'env', native, drawerExpanded = false, taskCount = 0, overlay }: {
  workspace: ReactNode; drawer?: ReactNode; statusbar?: ReactNode; sidebar?: ReactNode; sidebarTitle?: string; envState?: 'ok' | 'warn' | 'bad';
  active?: string; native?: boolean; drawerExpanded?: boolean; taskCount?: number; overlay?: ReactNode;
}) {
  const isNative = native ?? new URLSearchParams(location.search).get('native') === '1';
  return (
    <AppShell
      native={isNative}
      activity={<ActivityBar active={active} />}
      sidebar={<Sidebar title={sidebarTitle} envState={envState}>{sidebar}</Sidebar>}
      workspace={workspace}
      drawer={<Drawer expanded={drawerExpanded} taskCount={taskCount}>{drawer}</Drawer>}
      statusbar={<StatusBar>{statusbar}</StatusBar>}
      overlay={overlay}
    />
  );
}
