// S1–S6 + W 静态高保真稿（DESIGN-SPEC §8 D3）。写死数据，不接后端。
// 用法：design-mock.html?s=s2&theme=dark
import { createRoot } from 'react-dom/client';
import '../ui/tokens.css';
import '../ui/tokens-modern.css';
import '../ui/components/base.css';
import '../ui/components/button.css';
import '../ui/components/icon-button.css';
import '../ui/components/field.css';
import '../ui/components/segmented.css';
import '../ui/components/badge.css';
import '../ui/components/shield.css';
import '../ui/components/tabs.css';
import '../ui/components/statusbar.css';
import '../ui/components/app-shell.css';
import '../ui/components/node-table.css';
import '../ui/components/agent-tile.css';
import '../ui/components/env-list-item.css';
import '../ui/components/empty-state.css';
import '../ui/components/banner.css';
import '../ui/components/task-row.css';
import '../ui/components/toast.css';
import '../ui/components/dialog.css';
import '../ui/components/popover.css';
import '../ui/components/skeleton.css';
import '../ui/components/log-viewer.css';
import '../ui/components/sidebar.css';
import '../ui/components/drawer.css';
import './mock.css';
import { Shell, TabBar } from './shell';
import { S1a, S1b, W, W3, W4, W5 } from './wizard';
import {
  Button, EmptyState, Banner, TaskRow, NodeTable, Field, Input, Switch,
  SegmentedControl, ShieldIndicator, StatusBarItem, StatusBarSep, Tab,
} from '../ui/react';
import {
  Terminal, Info, Bot, Folder, Globe, Shield, ChevronDown, ChevronRight, Search, ShieldCheck, Settings,
} from '../ui/icons';

/* Agent login：页签内居中一列，不套卡片 */
function Login() {
  return (
    <Shell
      workspace={
        <>
          <TabBar terminal={false}><Tab label="Claude Code" icon={<Bot size={14} />} active onClose={() => {}} /></TabBar>
          <div className="mock-center">
            <div className="mock-center__col">
              <span className="mock-tile"><Bot size={24} /></span>
              <h1 className="mock-center__title">登录 Claude Code</h1>
              <p className="mock-center__desc">在隔离浏览器里登录。登录态只留在这个环境里，不会碰你的主机。</p>
              <ol className="mock-steps">
                <li><span>1</span>打开隔离浏览器</li>
                <li><span>2</span>登录你的 Claude 账号</li>
                <li><span>3</span>回到这里，检测到登录后自动继续</li>
              </ol>
              <div className="mock-center__actions">
                <Button variant="primary" size="lg">打开隔离浏览器</Button>
                <Button variant="ghost" size="lg">我已经登录了</Button>
              </div>
              <p className="mock-center__hint">首次登录可能会要求邮箱或手机验证，这是账号风控，不是环境出了问题。</p>
            </div>
          </div>
        </>
      }
    />
  );
}

/* 项目 + 第一件事：输入框是主角，项目和 Agent 收进输入框底栏 */
function First() {
  return (
    <Shell
      workspace={
        <>
          <TabBar terminal={false}><Tab label="新任务" icon={<Bot size={14} />} active onClose={() => {}} /></TabBar>
          <div className="mock-first">
            <div className="mock-first__col">
              <h1 className="mock-first__title">你想让它做什么？</h1>
              <p className="mock-first__desc">用平常说话的方式描述。Agent 在环境里动手，你看结果、点批准。</p>
              <div className="mock-composer">
                <textarea className="mock-composer__input" placeholder="例如：把登录接口的单元测试补齐" />
                <div className="mock-composer__bar">
                  <button className="mock-chip"><Folder size={14} />acme-api<ChevronDown size={14} /></button>
                  <button className="mock-chip"><Bot size={14} />Claude Code<ChevronDown size={14} /></button>
                  <span className="mock-composer__spacer" />
                  <span className="mock-kbd">⌘ ↵</span>
                  <Button variant="primary">开始</Button>
                </div>
              </div>
              <div className="mock-first__label">试试这些</div>
              <div className="mock-suggest">
                <button className="mock-suggest__item"><span>补上登录接口的单元测试</span><ArrowRight /></button>
                <button className="mock-suggest__item"><span>解释这个项目的结构，从入口讲起</span><ArrowRight /></button>
                <button className="mock-suggest__item"><span>找出并修掉失败的测试</span><ArrowRight /></button>
              </div>
            </div>
          </div>
        </>
      }
    />
  );
}
function ArrowRight() {
  return <span className="mock-suggest__arrow"><ChevronRight size={16} /></span>;
}

/*
 * S1a/S1b are the wizard entry (W1 = S1b). The old workbench-shaped S1
 * welcome was removed: first run is a full-window wizard, not a dashboard.
 */

/* ---------- S2 就绪态主界面（终端工作区） ---------- */
/* 按 Claude Code 真实输出的形状画：没有画不齐的方框（DESIGN-SPEC §6 S2）。 */
function MockTerminal({ offline = false }: { offline?: boolean }) {
  if (offline) {
    return (
      <div className="mock-term mock-term--offline">
        <div className="mock-term__line mock-term__dim">连接已断开</div>
        <div className="mock-term__line mock-term__dim">等待网络恢复后继续；文件和运行中的任务不受影响。</div>
        <div className="mock-term__line">&nbsp;</div>
        <div className="mock-term__line"><span className="mock-term__prompt">&gt;</span> <span className="mock-term__cursor" /></div>
      </div>
    );
  }
  return (
    <div className="mock-term">
      <div className="mock-term__line"><span className="mock-term__prompt">dev@main-us</span><span className="mock-term__path">~/work/acme-api</span></div>
      <div className="mock-term__line"><span className="mock-term__prompt">$</span> claude</div>
      <div className="mock-term__line">&nbsp;</div>
      <div className="mock-term__line"><span className="mock-term__accent">✻</span> Welcome to Claude Code</div>
      <div className="mock-term__line mock-term__dim">  /help for help, /status for your current setup</div>
      <div className="mock-term__line">&nbsp;</div>
      <div className="mock-term__line"><span className="mock-term__prompt">&gt;</span> 把登录接口的单元测试补齐</div>
      <div className="mock-term__line">&nbsp;</div>
      <div className="mock-term__line"><span className="mock-term__bullet">⏺</span> 我先看一下现有测试和登录接口。</div>
      <div className="mock-term__line"><span className="mock-term__bullet">⏺</span> Read(<span className="mock-term__dim">src/auth/login.ts</span>)</div>
      <div className="mock-term__line"><span className="mock-term__bullet">⏺</span> Update(<span className="mock-term__dim">tests/auth/login.test.ts</span>)</div>
      <div className="mock-term__line mock-term__dim">  ⎿  补了 3 个用例：过期 token、错误密码、锁定账号</div>
      <div className="mock-term__line"><span className="mock-term__bullet">⏺</span> Bash(<span className="mock-term__dim">npm test -- auth</span>)</div>
      <div className="mock-term__line mock-term__dim">  ⎿  <span className="mock-term__ok">3 passed</span>, 0 failed</div>
      <div className="mock-term__line">&nbsp;</div>
      <div className="mock-term__line"><span className="mock-term__prompt">&gt;</span> <span className="mock-term__cursor" /></div>
    </div>
  );
}

function S2() {
  return (
    <Shell
      workspace={
        <>
          <TabBar />
          <div className="mock-workspace-fill"><MockTerminal /></div>
        </>
      }
    />
  );
}

/* ---------- S3 空工作区 ---------- */
function S3() {
  return (
    <Shell
      workspace={
        <>
          <TabBar terminal={false}>{null}</TabBar>
          <EmptyState
            icon={<Bot size={24} />}
            title="让 Agent 开始工作"
            desc="选一个 Agent，第一次点会自动安装，装好直接打开。终端在侧栏的「高级」里。"
            primary={<Button variant="primary" size="lg">打开 Claude Code</Button>}
            secondary={<Button size="lg">选择其他 Agent</Button>}
            hint={<>按 <span className="mock-kbd">⌘ T</span> 随时新建页签</>}
          />
        </>
      }
    />
  );
}

/* ---------- S4 提醒与故障 ---------- */
function S4() {
  return (
    <Shell
      envState="bad"
      workspace={
        <>
          <Banner tone="bad" text="环境在运行，但网络已断开。" action="重新联网" onDetail />
          <TabBar />
          <div className="mock-workspace-fill"><MockTerminal offline /></div>
        </>
      }
      statusbar={
        <>
          <ShieldIndicator state="bad" text="网络已断开" />
          <StatusBarSep />
          <StatusBarItem>主号-US · 运行中 · 3.2 / 24 GB</StatusBarItem>
          <StatusBarSep />
          <StatusBarItem>出口 未验证</StatusBarItem>
          <StatusBarSep />
          <StatusBarItem>安全检查 通过 18 项 · 未覆盖 2 项</StatusBarItem>
        </>
      }
    />
  );
}

/* ---------- S5 设置 › 网络 ---------- */
function SettingsNav() {
  const items = [
    { label: '网络', icon: <Globe size={16} />, active: true },
    { label: 'Agent', icon: <Bot size={16} /> },
    { label: '钥匙串', icon: <Shield size={16} /> },
    { label: '诊断', icon: <Terminal size={16} /> },
    { label: '关于', icon: <Info size={16} /> },
  ];
  return (
    <div className="c-sidebar__section">
      {items.map((it) => (
        <button key={it.label} className={`mock-nav ${it.active ? 'mock-nav--active' : ''}`}>
          <span className="mock-nav__icon">{it.icon}</span>{it.label}
        </button>
      ))}
    </div>
  );
}

function S5() {
  return (
    <Shell
      active="settings"
      sidebarTitle="设置"
      sidebar={<SettingsNav />}
      workspace={
        <div className="mock-settings">
          <div className="mock-settings__col">
            <header>
              <h1 className="mock-settings__title">网络</h1>
              <p className="mock-settings__lead">环境里的所有流量只从当前出口出去；换节点不会改变环境的身份。</p>
            </header>

            <section className="mock-settings__section">
              <div className="mock-settings__sectionhead">
                <h2 className="mock-settings__sectiontitle">导入代理</h2>
                <SegmentedControl options={['订阅链接', '粘贴或文件', '从本机迁移']} value="订阅链接" />
              </div>
              <div className="mock-settings__formrow">
                <Field label="订阅地址"><Input placeholder="https://" /></Field>
                <Button variant="primary">导入</Button>
              </div>
              <div className="mock-option">
                <span className="mock-option__text">
                  <span className="mock-option__title">通过主机网络下载</span>
                  <span className="mock-option__desc">用本机网络直接获取订阅内容，绕过代理。</span>
                </span>
                <Switch checked={false} />
              </div>
            </section>

            <section className="mock-settings__section">
              <div className="mock-settings__sectionhead">
                <h2 className="mock-settings__sectiontitle">出口节点</h2>
                <span className="mock-settings__meta">58 个 · 当前 香港-01</span>
              </div>
              <NodeTable rows={[
                { name: '香港-01', region: 'HK', protocol: 'vless', source: '我的订阅', current: true },
                { name: '美国-洛杉矶 01', region: 'US', protocol: 'vless', source: '我的订阅' },
                { name: '日本-东京 02', region: 'JP', protocol: 'trojan', source: '手动节点' },
              ]} selected="香港-01" />
            </section>

            <section className="mock-settings__section">
              <div className="mock-settings__sectionhead">
                <h2 className="mock-settings__sectiontitle">来源</h2>
              </div>
              <div className="mock-group">
                <div className="mock-group__row mock-group__row--tall">
                  <span className="mock-group__icon"><Globe size={16} /></span>
                  <span className="mock-group__label">
                    <span className="mock-group__name">我的订阅</span>
                    <span className="mock-group__sub">58 个节点 · 2 分钟前更新</span>
                  </span>
                  <Button size="sm">刷新</Button>
                  <Button size="sm" variant="ghost">删除</Button>
                </div>
                <div className="mock-group__row mock-group__row--tall">
                  <span className="mock-group__icon"><Terminal size={16} /></span>
                  <span className="mock-group__label">
                    <span className="mock-group__name">手动节点</span>
                    <span className="mock-group__sub">1 个节点 · 粘贴导入</span>
                  </span>
                  <Button size="sm" variant="ghost">删除</Button>
                </div>
              </div>
            </section>
          </div>
        </div>
      }
    />
  );
}

/* ---------- S6 长操作（抽屉展开） ---------- */
function S6() {
  return (
    <Shell
      envState="warn"
      drawerExpanded
      taskCount={2}
      workspace={
        <>
          <TabBar />
          <div className="mock-workspace-fill"><MockTerminal /></div>
        </>
      }
      drawer={
        <>
          <TaskRow name="更新订阅「我的订阅」" steps={2} currentStep={2} elapsed="6 秒" log="58 个节点已更新" state="done" />
          <TaskRow name="安全检查" steps={4} currentStep={2} elapsed="1 分 12 秒" log="正在检查出口一致性 · 第 2 步，共 4 步" state="running" />
        </>
      }
      statusbar={
        <>
          <ShieldIndicator state="warn" text="可用，1 项提醒" />
          <StatusBarSep />
          <StatusBarItem>主号-US · 运行中 · 3.2 / 24 GB</StatusBarItem>
          <StatusBarSep />
          <StatusBarItem>出口 US · 12 秒前验证</StatusBarItem>
          <StatusBarSep />
          <StatusBarItem>安全检查 通过 18 项 · 未覆盖 2 项</StatusBarItem>
        </>
      }
    />
  );
}

/* ---------- ⌘K 命令面板（在 S2 之上） ---------- */
function Palette() {
  const item = (icon: JSX.Element, label: JSX.Element, meta: string, active = false) => (
    <div className={`mock-palette__item ${active ? 'mock-palette__item--active' : ''}`}>
      <span className="mock-palette__icon">{icon}</span>
      <span className="mock-palette__label">{label}</span>
      <span className="mock-palette__meta">{meta}</span>
    </div>
  );
  return (
    <Shell
      workspace={<><TabBar /><div className="mock-workspace-fill"><MockTerminal /></div></>}
      overlay={
        <div className="mock-palette-scrim">
          <div className="mock-palette" role="dialog" aria-label="命令面板">
            <div className="mock-palette__input"><Search size={18} /><input defaultValue="出口" aria-label="搜索" /><kbd className="c-kbd">esc</kbd></div>
            <div className="mock-palette__list">
              <div className="mock-palette__group">动作</div>
              {item(<Globe size={16} />, <>切换<mark>出口</mark>节点</>, '当前 香港-01', true)}
              {item(<ShieldCheck size={16} />, <>重新验证<mark>出口</mark></>, '12 秒前验证')}
              <div className="mock-palette__group">节点</div>
              {item(<Globe size={16} />, <>美国-洛杉矶 01</>, 'US · vless')}
              {item(<Globe size={16} />, <>日本-东京 02</>, 'JP · trojan')}
              <div className="mock-palette__group">设置</div>
              {item(<Settings size={16} />, <>设置 › 网络 › <mark>出口</mark>节点</>, '')}
            </div>
            <div className="mock-palette__foot">
              <span><kbd className="c-kbd">↑</kbd><kbd className="c-kbd">↓</kbd>选择</span>
              <span><kbd className="c-kbd">↵</kbd>执行</span>
              <span><kbd className="c-kbd">⌘K</kbd>随时打开</span>
            </div>
          </div>
        </div>
      }
    />
  );
}

const screens: Record<string, () => JSX.Element> = { s1: S1a, s1b: S1b, s2: S2, s3: S3, s4: S4, s5: S5, s6: S6, w: W, w3: W3, w4: W4, w5: W5, login: Login, first: First, palette: Palette };

function Boot() {
  const params = new URLSearchParams(location.search);
  const theme = params.get('theme') ?? 'dark';
  document.documentElement.dataset.theme = theme;
  // 截图脚本带 motion=0：离屏 WKWebView 不推进过渡，入场动效会停在起点。
  if (params.get('motion') === '0') document.documentElement.dataset.motion = 'off';
  const s = params.get('s') ?? 's2';
  const Screen = screens[s] ?? S2;
  return <Screen />;
}

const el = document.getElementById('root');
if (el) createRoot(el).render(<Boot />);
