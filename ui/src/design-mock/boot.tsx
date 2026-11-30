// S1–S6 + W 静态高保真稿（DESIGN-SPEC §8 D3）。写死数据，不接后端。
// 用法：design-mock.html?s=s2&theme=dark
import { createRoot } from 'react-dom/client';
import '../ui/tokens.css';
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
import { Shell, TabBar, ActivityBar, Sidebar, Drawer, StatusBar } from './shell';
import {
  Button, EmptyState, Banner, TaskRow, NodeTable, Field, Input, Switch,
  SegmentedControl, ShieldIndicator, StatusBarItem, StatusBarSep, Tab,
} from '../ui/react';
import {
  Terminal, ShieldCheck, CircleCheck, Info, Bot,
} from '../ui/icons';

/* ---------- S1 首次打开（未配置） ---------- */
function S1() {
  return (
    <div className="c-shell" data-shell="browser">
      <ActivityBar disabled />
      <div className="c-workspace mock-s1" style={{ gridColumn: '2 / 4' }}>
        <div className="mock-s1__center">
          <h1 className="mock-s1__title">creance</h1>
          <p className="mock-s1__subtitle">让 AI 在笼子里干活</p>
          <p className="mock-s1__desc">
            每个账号一台专属的隔离机器：有自己的身份、固定出口和登录态，碰不到你的主机和钥匙。
          </p>
          <div className="mock-s1__steps">
            <span className="mock-s1__step"><span className="mock-s1__stepnum">1</span>检查与导入</span>
            <span className="mock-s1__steparrow">→</span>
            <span className="mock-s1__step"><span className="mock-s1__stepnum">2</span>命名并创建</span>
            <span className="mock-s1__steparrow">→</span>
            <span className="mock-s1__step"><span className="mock-s1__stepnum">3</span>安全检查</span>
          </div>
          <Button variant="primary" size="lg">开始设置</Button>
          <p className="mock-s1__hint">约 10–20 分钟 · 需要 25 GB 可用磁盘</p>
        </div>
      </div>
      <Drawer />
      <StatusBar>
        <ShieldIndicator state="off" text="尚未设置" />
      </StatusBar>
    </div>
  );
}

/* ---------- S2 就绪态主界面（终端工作区） ---------- */
function MockTerminal({ offline = false }: { offline?: boolean }) {
  if (offline) {
    return (
      <div className="mock-term mock-term--offline">
        <div className="mock-term__line mock-term__dim">连接已断开</div>
        <div className="mock-term__line mock-term__dim">等待网络恢复后继续；文件和运行中的任务不受影响。</div>
        <div className="mock-term__line">&nbsp;</div>
        <div className="mock-term__line"><span className="mock-term__prompt">&gt;</span> <span className="mock-term__cursor">▌</span></div>
      </div>
    );
  }
  return (
    <div className="mock-term">
      <div className="mock-term__line"><span className="mock-term__prompt">dev7f3a2c@main-us</span><span className="mock-term__path">~/work</span></div>
      <div className="mock-term__line"><span className="mock-term__prompt">$</span> claude</div>
      <div className="mock-term__line mock-term__dim">╭──────────────────────────────────────────────╮</div>
      <div className="mock-term__line mock-term__dim">│  Welcome to Claude Code                       │</div>
      <div className="mock-term__line mock-term__dim">│  /help for help · /status for status           │</div>
      <div className="mock-term__line mock-term__dim">│  cwd: ~/work/acme-api                         │</div>
      <div className="mock-term__line mock-term__dim">╰──────────────────────────────────────────────╯</div>
      <div className="mock-term__line"><span className="mock-term__prompt">&gt;</span> 把登录接口的单元测试补齐</div>
      <div className="mock-term__line mock-term__dim">  ⏺ 我先看一下现有测试和登录接口。</div>
      <div className="mock-term__line mock-term__dim">  ⏺ 读取 src/auth/login.ts、tests/auth/login.test.ts</div>
      <div className="mock-term__line mock-term__dim">  ⏺ 补了 3 个用例：过期 token、错误密码、锁定账号</div>
      <div className="mock-term__line mock-term__dim">  ⏺ 运行测试：3 passed</div>
      <div className="mock-term__line">&nbsp;</div>
      <div className="mock-term__line"><span className="mock-term__prompt">&gt;</span> <span className="mock-term__cursor">▌</span></div>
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
          <div className="c-tabbar" />
          <EmptyState
            icon={<Bot size={24} />}
            title="让 Agent 开始工作"
            desc="选一个 Agent，第一次点会自动安装，装好直接打开；终端在「高级」里。"
            primary={<Button variant="primary">选择 Claude Code</Button>}
            secondary={<Button>打开终端</Button>}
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
function S5() {
  return (
    <Shell
      active="settings"
      sidebar={
        <div className="c-sidebar__section">
          <div className="c-sidebar__heading">设置</div>
          <button className="c-env-item c-env-item--selected"><span className="c-env-item__main"><span className="c-env-item__name" style={{ fontWeight: 400, fontSize: 'var(--text-sm)' }}>网络</span></span><span className="c-env-item__dot c-env-item__dot--ok" /></button>
          {['Agent', '钥匙串', '诊断', '关于'].map((x) => (
            <button key={x} className="c-env-item"><span className="c-env-item__main"><span className="c-env-item__name" style={{ fontWeight: 400, fontSize: 'var(--text-sm)' }}>{x}</span></span></button>
          ))}
        </div>
      }
      workspace={
        <div className="mock-settings">
          <h1 className="mock-settings__title">网络</h1>
          <SegmentedControl options={['订阅链接', '粘贴或文件', '从本机迁移']} value="订阅链接" />
          <div className="mock-settings__formrow">
            <div style={{ flex: 1 }}>
              <Field label="订阅地址"><Input placeholder="https://" /></Field>
            </div>
            <Button variant="primary" style={{ marginTop: 22 }}>导入</Button>
          </div>
          <div className="mock-settings__switchrow">
            <Switch checked={false} />
            <span className="mock-settings__switchlabel">通过主机网络下载</span>
            <span className="mock-settings__switchhint">用本机网络直接获取订阅内容，不经代理</span>
          </div>
          <div className="mock-settings__divider" />
          <h2 className="mock-settings__sectiontitle">出口节点</h2>
          <NodeTable rows={[
            { name: '香港-01', region: 'HK', protocol: 'vless', source: '我的订阅', current: true },
            { name: '美国-洛杉矶 01', region: 'US', protocol: 'vless', source: '我的订阅' },
            { name: '日本-东京 02', region: 'JP', protocol: 'trojan', source: '手动节点' },
          ]} selected="香港-01" />
          <div className="mock-settings__divider" />
          <h2 className="mock-settings__sectiontitle">来源</h2>
          <div className="mock-source">
            <div className="mock-source__main">
              <span className="mock-source__name">我的订阅</span>
              <span className="mock-source__meta">58 个节点 · 2 分钟前更新</span>
            </div>
            <div className="mock-source__actions"><Button size="sm">刷新</Button><Button size="sm" variant="ghost">删除</Button></div>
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

/* ---------- W 首次设置向导（第 2 屏：导入代理） ---------- */
function W() {
  return (
    <div className="mock-wiz">
      <div className="mock-wiz__left">
        <div className="mock-wiz__brand">creance</div>
        <h1 className="mock-wiz__steptitle">导入代理</h1>
        <p className="mock-wiz__stepdesc">环境里的所有流量都从这个出口走出去。粘贴服务商给的订阅链接即可。</p>
        <div className="mock-wiz__steps">
          <div className="mock-wiz__step mock-wiz__step--done"><span className="mock-wiz__stepnum">1</span>检查与准备</div>
          <div className="mock-wiz__step mock-wiz__step--current"><span className="mock-wiz__stepnum">2</span>导入代理</div>
          <div className="mock-wiz__step"><span className="mock-wiz__stepnum">3</span>命名环境</div>
          <div className="mock-wiz__step"><span className="mock-wiz__stepnum">4</span>创建环境</div>
          <div className="mock-wiz__step"><span className="mock-wiz__stepnum">5</span>安全检查</div>
        </div>
      </div>
      <div className="mock-wiz__right">
        <div className="mock-wiz__form">
          <SegmentedControl options={['订阅链接', '粘贴或文件', '从本机迁移']} value="订阅链接" />
          <Field label="订阅地址" help="以 https:// 开头，服务商后台可复制">
            <Input large placeholder="https://" />
          </Field>
          <div className="mock-wiz__switchrow">
            <Switch checked={false} />
            <span>通过主机网络下载</span>
            <span className="mock-wiz__switchhint">用本机网络直接获取订阅内容，不经代理</span>
          </div>
          <div className="mock-wiz__actions">
            <Button>上一步</Button>
            <Button variant="primary" size="lg">导入并继续</Button>
          </div>
        </div>
      </div>
    </div>
  );
}

const screens: Record<string, () => JSX.Element> = { s1: S1, s2: S2, s3: S3, s4: S4, s5: S5, s6: S6, w: W };

function Boot() {
  const params = new URLSearchParams(location.search);
  const theme = params.get('theme') ?? 'dark';
  document.documentElement.dataset.theme = theme;
  const s = params.get('s') ?? 's2';
  const Screen = screens[s] ?? S2;
  return <Screen />;
}

const el = document.getElementById('root');
if (el) createRoot(el).render(<Boot />);
