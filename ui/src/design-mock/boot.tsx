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
  Terminal, ShieldCheck, CircleCheck, Info, Bot, Folder,
} from '../ui/icons';

/* ---------- WIZARD SHELL + S1a/S1b/W3/W4/W5 ---------- */
function WizSteps({ current }: { current: number }) {
  const steps = ['检查与准备', '导入代理', '命名环境', '创建环境', '安全检查'];
  return (
    <div className="mock-wiz__steps">
      {steps.map((s, i) => {
        const n = i + 1;
        const cls = n < current ? 'mock-wiz__step--done' : n === current ? 'mock-wiz__step--current' : '';
        return <div key={s} className={`mock-wiz__step ${cls}`}><span className="mock-wiz__stepnum">{n}</span>{s}</div>;
      })}
    </div>
  );
}

function WizLeft({ title, desc, current }: { title: string; desc: string; current: number }) {
  return (
    <div className="mock-wiz__left">
      <div className="mock-wiz__brand">creance</div>
      <h1 className="mock-wiz__steptitle">{title}</h1>
      <p className="mock-wiz__stepdesc">{desc}</p>
      <WizSteps current={current} />
    </div>
  );
}

function CheckRow({ label, value, state = 'ok' }: { label: string; value: string; state?: 'ok' | 'warn' | 'bad' }) {
  return (
    <div className="mock-check__row">
      <span className={`mock-check__icon mock-check__icon--${state}`}>
        {state === 'ok' ? <CircleCheck size={14} /> : <Info size={14} />}
      </span>
      <span className="mock-check__label">{label}</span>
      <span className="mock-check__value">{value}</span>
    </div>
  );
}

/* S1a: 未开始检查 */
function S1a() {
  return (
    <div className="mock-wiz">
      <WizLeft title="检查与准备" desc="先确认这台 Mac 能跑起来，再开始配置。" current={1} />
      <div className="mock-wiz__right">
        <div className="mock-wiz__form">
          <h2 className="mock-wiz__formtitle">让 AI 在笼子里干活</h2>
          <p className="mock-wiz__formdesc">
            每个账号一台专属的隔离机器：有自己的身份、固定出口和登录态，碰不到你的主机和钥匙。
          </p>
          <div className="mock-need">
            <div className="mock-need__row"><span>一个代理订阅</span><span className="mock-need__hint">没有的话，先在下一步导入</span></div>
            <div className="mock-need__row"><span>25 GB 可用磁盘</span><span className="mock-need__hint">环境磁盘，不会立刻占满</span></div>
            <div className="mock-need__row"><span>8 GB 可用内存</span><span className="mock-need__hint">运行时会占住</span></div>
            <div className="mock-need__row"><span>约 10–20 分钟</span><span className="mock-need__hint">取决于下载速度</span></div>
          </div>
          <Button variant="primary" size="lg">开始设置</Button>
          <p className="mock-wiz__hint">不会建议你关闭任何系统安全设置。</p>
        </div>
      </div>
    </div>
  );
}

/* S1b: 前置检查结果 */
function S1b() {
  return (
    <div className="mock-wiz">
      <WizLeft title="检查与准备" desc="检查通过后继续；不通过的项目会给出修复动作。" current={1} />
      <div className="mock-wiz__right">
        <div className="mock-wiz__form">
          <h2 className="mock-wiz__formtitle">前置检查</h2>
          <div className="mock-check">
            <CheckRow label="macOS" value="14.5 · Apple Silicon" />
            <CheckRow label="虚拟化" value="limactl 1.0.4 · vz" />
            <CheckRow label="可用磁盘" value="42 GB" />
            <CheckRow label="可用内存" value="16 GB" />
            <CheckRow label="外网" value="可连接" />
          </div>
          <div className="mock-wiz__actions">
            <Button>重新检查</Button>
            <Button variant="primary" size="lg">继续设置</Button>
          </div>
        </div>
      </div>
    </div>
  );
}

/* W3: 命名环境 */
function W3() {
  return (
    <div className="mock-wiz">
      <WizLeft title="命名环境" desc="给这台机器起一个你认得出的名字；身份和出口在创建后保持稳定。" current={3} />
      <div className="mock-wiz__right">
        <div className="mock-wiz__form">
          <Field label="环境名称"><Input large placeholder="主号-US" /></Field>
          <Field label="备注" help="可选，例如：工作号 / 备用"><Input placeholder="例如：工作号" /></Field>
          <div className="mock-identity">
            <div className="mock-identity__title">这台机器会认为自己在哪里</div>
            <div className="mock-identity__row"><span>主机名</span><code>main-us</code></div>
            <div className="mock-identity__row"><span>时区</span><span>America/Los_Angeles</span></div>
            <div className="mock-identity__row"><span>语言</span><span>en-US</span></div>
            <div className="mock-identity__row"><span>出口</span><span>美国 · 洛杉矶</span></div>
          </div>
          <div className="mock-wiz__actions">
            <Button>上一步</Button>
            <Button variant="primary" size="lg">创建环境</Button>
          </div>
        </div>
      </div>
    </div>
  );
}

/* W4: 创建环境 */
function W4() {
  return (
    <div className="mock-wiz">
      <WizLeft title="创建环境" desc="下载镜像、建磁盘、首次启动、自检。可以关窗，创建会继续。" current={4} />
      <div className="mock-wiz__right">
        <div className="mock-wiz__form">
          <h2 className="mock-wiz__formtitle">正在创建环境</h2>
          <div className="mock-progress">
            <div className="mock-progress__row mock-progress__row--done"><span>1</span>下载镜像<span>完成</span></div>
            <div className="mock-progress__row mock-progress__row--done"><span>2</span>创建磁盘<span>完成</span></div>
            <div className="mock-progress__row mock-progress__row--current"><span>3</span>首次启动<span>3 分 12 秒</span></div>
            <div className="mock-progress__row"><span>4</span>自检<span>等待</span></div>
          </div>
          <p className="mock-wiz__hint">可以关闭窗口，创建会继续；下次打开会接着显示进度。</p>
          <div className="mock-wiz__actions">
            <Button disabled title="首次启动不可取消；下载阶段可以取消">取消</Button>
            <Button>后台运行</Button>
          </div>
        </div>
      </div>
    </div>
  );
}

/* W5: 安全检查 */
function W5() {
  return (
    <div className="mock-wiz">
      <WizLeft title="安全检查" desc="逐项检查隔离层；未覆盖的项会如实标出，不会假装全过。" current={5} />
      <div className="mock-wiz__right">
        <div className="mock-wiz__form">
          <h2 className="mock-wiz__formtitle">安全检查</h2>
          <div className="mock-check">
            <CheckRow label="身份" value="主机名 / 用户 / 时区一致" />
            <CheckRow label="凭证" value="宿主凭证未进入环境" />
            <CheckRow label="网络" value="唯一出口 · 直连被阻断" />
            <CheckRow label="挂载" value="只挂载项目目录" />
            <CheckRow label="出口一致性" value="US · 时区 / 语言一致" />
            <CheckRow label="未覆盖" value="2 项 · 查看详情" state="warn" />
          </div>
          <div className="mock-wiz__actions">
            <Button>查看详情</Button>
            <Button variant="primary" size="lg">开始使用</Button>
          </div>
        </div>
      </div>
    </div>
  );
}

/* Agent login */
function Login() {
  return (
    <Shell
      workspace={
        <div className="mock-login">
          <div className="mock-login__card">
            <span className="mock-login__icon"><Bot size={24} /></span>
            <h1 className="mock-login__title">登录 Claude Code</h1>
            <p className="mock-login__desc">在隔离浏览器里登录；登录态留在环境里，不会碰你的主机。</p>
            <div className="mock-login__steps">
              <div><span>1</span>打开隔离浏览器</div>
              <div><span>2</span>登录你的 Claude 账号</div>
              <div><span>3</span>回到这里，检测到登录后自动继续</div>
            </div>
            <Button variant="primary" size="lg">打开隔离浏览器</Button>
            <Button>我已在浏览器里登录</Button>
            <p className="mock-wiz__hint">首次登录可能被要求邮箱/手机验证；这是账号风控，不是环境问题。</p>
          </div>
        </div>
      }
    />
  );
}

/* Project + first task */
function First() {
  return (
    <Shell
      workspace={
        <>
          <TabBar />
          <div className="mock-first">
            <h1 className="mock-first__title">你想让它做什么？</h1>
            <p className="mock-first__desc">选一个项目，写下第一件事；Agent 在环境里做，你看结果。</p>
            <div className="mock-first__project">
              <Folder size={16} />
              <span>~/Projects/acme-api</span>
              <Button size="sm">更换</Button>
            </div>
            <div className="mock-first__examples">
              <button>补上登录接口的单元测试</button>
              <button>解释这个项目的结构</button>
              <button>修掉这个失败的测试</button>
            </div>
            <div className="mock-first__composer">
              <textarea placeholder="描述你想让它做的事…" />
              <div className="mock-first__composerbar">
                <span>Claude Code · 本地模型（测试）</span>
                <Button variant="primary">开始</Button>
              </div>
            </div>
          </div>
        </>
      }
    />
  );
}

/*
 * S1a/S1b are the wizard entry (W1 = S1b). The old workbench-shaped S1
 * welcome was removed: first run is a full-window wizard, not a dashboard.
 */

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
        <WizSteps current={2} />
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

const screens: Record<string, () => JSX.Element> = { s1: S1a, s1b: S1b, s2: S2, s3: S3, s4: S4, s5: S5, s6: S6, w: W, w3: W3, w4: W4, w5: W5, login: Login, first: First };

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
