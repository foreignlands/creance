// 组件总览页（DESIGN-SPEC §8 D2）：§5 所有组件的全部状态，两主题上下排开。
// 仅开发模式可达——这是静态陈列，不接任何后端。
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
import '../ui/components/command-palette.css';
import '../ui/components/skins.css';
import './dev-kit.css';
import {
  Button, IconButton, Field, Input, Switch, SegmentedControl, Badge,
  ShieldIndicator, Tab, StatusBarItem, StatusBarSep, NodeTable, AgentTile,
  EnvListItem, EmptyState, Banner, TaskRow, Toast, Dialog, LogViewer,
} from '../ui/react';
import {
  Terminal, AppWindow, Globe, Bot, Search, Plus, Copy, Settings, Boxes, Folder, UserRound,
} from '../ui/icons';
import type { ReactNode } from 'react';

function Section({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section className="kit-section">
      <h2 className="kit-heading">{title}</h2>
      <div className="kit-body">{children}</div>
    </section>
  );
}
function Row({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="kit-row">
      <span className="kit-label">{label}</span>
      <div className="kit-cells">{children}</div>
    </div>
  );
}

function Kit() {
  return (
    <div>
      <Section title="Button 按钮">
        <Row label="variants">
          <Button variant="primary">主操作</Button>
          <Button>次要操作</Button>
          <Button variant="ghost">幽灵</Button>
          <Button variant="danger">删除环境</Button>
        </Row>
        <Row label="states">
          <Button variant="primary">default</Button>
          <Button variant="primary" disabled>disabled</Button>
          <Button variant="primary" busy>busy</Button>
          <Button size="sm">small</Button>
          <Button size="lg">向导 large</Button>
        </Row>
        <Row label="icon">
          <IconButton><Plus size={16} /></IconButton>
          <IconButton><Copy size={16} /></IconButton>
          <IconButton disabled><Settings size={16} /></IconButton>
        </Row>
      </Section>

      <Section title="Field 输入">
        <Row label="states">
          <Field label="订阅地址" help="粘贴服务商提供的订阅链接"><Input placeholder="https://" /></Field>
          <Field label="环境名称"><Input defaultValue="主号-US" /></Field>
          <Field label="订阅地址" error="链接格式不正确"><Input defaultValue="htp://" /></Field>
          <Field label="禁用态"><Input disabled defaultValue="不可编辑" /></Field>
        </Row>
        <Row label="switch">
          <Switch checked={true} /><Switch checked={false} />
        </Row>
        <Row label="segmented">
          <SegmentedControl options={['订阅链接', '粘贴或文件', '从本机迁移']} value="订阅链接" />
        </Row>
      </Section>

      <Section title="Shield 盾牌">
        <Row label="三态+未设置">
          <ShieldIndicator state="ok" text="已就绪" />
          <ShieldIndicator state="warn" text="可用，2 项提醒" />
          <ShieldIndicator state="bad" text="网络已断开" />
          <ShieldIndicator state="off" text="尚未设置" />
        </Row>
      </Section>

      <Section title="Tab 页签">
        <Row label="states">
          <div className="c-tabbar" style={{ width: 560 }}>
            <Tab label="Claude Code" icon={<Bot size={14} />} active onClose={() => {}} />
            <Tab label="终端" icon={<Terminal size={14} />} hasOutput onClose={() => {}} />
            <Tab label="桌面" icon={<AppWindow size={14} />} onClose={() => {}} />
            <Tab label="关闭中" icon={<Globe size={14} />} closing onClose={() => {}} />
          </div>
        </Row>
      </Section>

      <Section title="StatusBar 状态栏">
        <Row label="full">
          <div className="c-statusbar" style={{ width: 720 }}>
            <ShieldIndicator state="ok" text="已就绪" />
            <StatusBarSep />
            <StatusBarItem>主号-US · 运行中 · 3.2 GB</StatusBarItem>
            <StatusBarSep />
            <StatusBarItem>出口 US · 12 秒前验证</StatusBarItem>
            <StatusBarSep />
            <StatusBarItem>安全检查 全部通过</StatusBarItem>
          </div>
        </Row>
      </Section>

      <Section title="NodeTable 节点表">
        <Row label="normal">
          <NodeTable rows={[
            { name: '香港-01', region: 'HK', protocol: 'vless', source: '我的订阅', current: true },
            { name: '美国-洛杉矶 01', region: 'US', protocol: 'vless', source: '我的订阅' },
            { name: '日本-东京 02', region: 'JP', protocol: 'trojan', source: '手动节点' },
          ]} selected="香港-01" />
        </Row>
        <Row label="loading/empty/error">
          <NodeTable rows={[]} state="loading" />
          <NodeTable rows={[]} state="empty" />
          <NodeTable rows={[]} state="error" />
        </Row>
      </Section>

      <Section title="AgentTile Agent 入口">
        <Row label="五态">
          <div style={{ width: 220, display: 'flex', flexDirection: 'column' }}>
            <AgentTile icon={<Terminal size={24} />} name="终端" state="running" />
            <AgentTile icon={<Bot size={24} />} name="Claude Code" state="installed" />
            <AgentTile icon={<Bot size={24} />} name="Codex" state="installing" />
            <AgentTile icon={<Bot size={24} />} name="OpenCode" state="not-installed" />
            <AgentTile icon={<Globe size={24} />} name="浏览器" state="unavailable" hint="桌面通道不可用" />
          </div>
        </Row>
      </Section>

      <Section title="EnvListItem 环境行">
        <Row label="四态+选中">
          <div style={{ width: 240 }}>
            <EnvListItem name="主号-US" region="US" state="ok" meta="3.2 GB" selected />
            <EnvListItem name="备用-HK" region="HK" state="off" />
            <EnvListItem name="工作号-JP" region="JP" state="warn" meta="2.1 GB" />
            <EnvListItem name="测试-DE" region="DE" state="bad" meta="—" />
          </div>
        </Row>
      </Section>

      <Section title="EmptyState 空态">
        <Row label="full">
          <div style={{ width: 480, height: 260, background: 'var(--bg-panel)', borderRadius: 'var(--radius-md)' }}>
            <EmptyState
              icon={<Terminal size={24} />}
              title="从一个终端开始"
              desc="或者选一个 Agent，第一次点会自动安装"
              primary={<Button variant="primary">打开终端</Button>}
              secondary={<Button>查看 Agent</Button>}
            />
          </div>
        </Row>
      </Section>

      <Section title="Banner 提醒与故障">
        <Row label="two-tones">
          <div style={{ width: 560, display: 'flex', flexDirection: 'column', gap: 8 }}>
            <Banner tone="warn" text="环境在运行，但网络已断开。" action="重新联网" onDetail />
            <Banner tone="bad" text="出口漂移到了未授权地区，网络已自动断开。" action="查看详情" onDetail />
          </div>
        </Row>
      </Section>

      <Section title="TaskRow 长操作">
        <Row label="四态">
          <div style={{ width: 720 }}>
            <TaskRow name="创建环境" steps={5} currentStep={2} elapsed="4 分 12 秒" log="step 3/5: installing guest toolchain…" state="running" />
            <TaskRow name="创建环境" steps={5} currentStep={5} elapsed="9 分 48 秒" log="done" state="done" />
            <TaskRow name="创建环境" steps={5} currentStep={2} elapsed="2 分 01 秒" log="curl: (7) connection refused" state="failed" />
            <TaskRow name="创建环境" steps={5} currentStep={1} elapsed="38 秒" log="cancelled by user" state="cancelled" />
          </div>
        </Row>
      </Section>

      <Section title="Toast 操作结果">
        <Row label="四态">
          <div style={{ display: 'flex', flexDirection: 'column', gap: 8 }}>
            <Toast tone="ok" text="节点已应用——出口切换到 US" />
            <Toast tone="warn" text="订阅已 7 天未更新" action="立即更新" />
            <Toast tone="bad" text="环境创建失败——磁盘空间不足" action="查看日志" />
            <Toast tone="info" text="已复制到剪贴板" />
          </div>
        </Row>
      </Section>

      <Section title="Dialog 对话框">
        <Row label="confirm+danger">
          <div className="c-dialog" style={{ position: 'static' }}>
            <Dialog title="关闭页签？" body="终端里还有正在运行的进程，关闭页签会断开连接。">
              <Button>取消</Button>
              <Button variant="primary">关闭</Button>
            </Dialog>
          </div>
          <div className="c-dialog" style={{ position: 'static' }}>
            <Dialog title="删除环境「测试-DE」？" body="环境里的所有数据都会被删除，包括登录态和文件。此操作不可撤销。">
              <Button>取消</Button>
              <Button variant="danger">删除环境和全部数据</Button>
            </Dialog>
          </div>
        </Row>
      </Section>

      <Section title="Popover / Menu / Tooltip">
        <Row label="surfaces">
          <div className="c-popover">
            <div className="c-menu">
              <button className="c-menu__item"><Copy size={14} />复制实例 ID</button>
              <button className="c-menu__item"><Folder size={14} />打开数据目录</button>
              <div className="c-menu__sep" />
              <button className="c-menu__item c-menu__item--danger">删除环境</button>
            </div>
          </div>
          <div className="c-tooltip">完成设置后可用</div>
        </Row>
      </Section>

      <Section title="Skeleton 骨架屏">
        <Row label="shapes">
          <div style={{ display: 'flex', flexDirection: 'column', gap: 8, width: 300 }}>
            <span className="c-skeleton" style={{ width: 180, height: 16 }} />
            <span className="c-skeleton" style={{ width: 260, height: 13 }} />
            <span className="c-skeleton" style={{ width: 220, height: 13 }} />
          </div>
        </Row>
      </Section>

      <Section title="LogViewer 日志">
        <Row label="lines+empty">
          <div style={{ width: 480, height: 120, background: 'var(--bg-panel)', borderRadius: 'var(--radius-md)' }}>
            <LogViewer lines={[
              { ts: '21:47:02', text: 'wire established via ssh -R' },
              { ts: '21:47:04', text: 'exit evidence: US 103.172.182.27' },
              { ts: '21:47:31', text: 'sample failed: upstream timeout', error: true },
            ]} />
          </div>
          <div style={{ width: 240, height: 120, background: 'var(--bg-panel)', borderRadius: 'var(--radius-md)' }}>
            <LogViewer lines={[]} />
          </div>
        </Row>
      </Section>

      <Section title="Badge 标签">
        <Row label="tones">
          <Badge>HK</Badge><Badge>vless</Badge>
          <Badge tone="accent">当前</Badge><Badge tone="ok">通过</Badge>
          <Badge tone="warn">提醒</Badge><Badge tone="bad">失败</Badge>
        </Row>
      </Section>

      <Section title="图标图标系统">
        <Row label="sizes 16/20/24">
          <Boxes size={16} /><Folder size={16} /><Bot size={16} /><UserRound size={16} /><Settings size={16} />
          <Boxes size={20} /><Folder size={20} /><Bot size={20} /><UserRound size={20} /><Settings size={20} />
          <Boxes size={24} /><Folder size={24} /><Bot size={24} /><UserRound size={24} /><Settings size={24} />
        </Row>
      </Section>
    </div>
  );
}

function AppSingle() {
  const params = new URLSearchParams(location.search);
  const theme = params.get('theme') ?? 'dark';
  document.documentElement.dataset.theme = theme;
  // 视觉方向皮肤：?skin=mac|soft；不带就是方向 A（默认 token）。
  const skin = params.get('skin');
  if (skin) document.documentElement.dataset.skin = skin;
  return (
    <div className="kit-page">
      <div className="kit-theme-label">组件总览 · {theme === 'dark' ? '深色' : '浅色'}主题{skin ? ` · 皮肤 ${skin}` : ''} · DESIGN-SPEC §5 全组件全状态</div>
      <Kit />
    </div>
  );
}

const el = document.getElementById('root');
if (el) createRoot(el).render(<AppSingle />);
