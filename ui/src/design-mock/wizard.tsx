// 首次设置向导静态稿（S1a/S1b/W2–W5）。独占窗口，左右分栏（DESIGN-SPEC §6 W）。
// 左栏：产品名、五步步进器（当前步带一句解释）、底部的安心说明与帮助入口。
// 右栏：居中的内容列；操作条固定在底部，主按钮右对齐。
import type { ReactNode } from 'react';
import { Button, Field, Input, SegmentedControl, Switch } from '../ui/react';
import {
  Boxes, Check, CircleCheck, Info, LoaderCircle, ShieldCheck, ArrowLeft, ExternalLink,
} from '../ui/icons';

const STEPS = [
  { title: '检查与准备', desc: '确认这台 Mac 能把环境跑起来。' },
  { title: '导入代理', desc: '环境里的所有流量都从这个出口出去。' },
  { title: '命名环境', desc: '起一个认得出的名字；身份和出口随之固定。' },
  { title: '创建环境', desc: '下载镜像、建磁盘、首次启动。' },
  { title: '安全检查', desc: '逐项核对隔离层；没覆盖的会如实标出。' },
];

function Stepper({ current }: { current: number }) {
  return (
    <ol className="mock-wiz__steps">
      {STEPS.map((s, i) => {
        const n = i + 1;
        const state = n < current ? 'done' : n === current ? 'current' : 'todo';
        return (
          <li key={s.title} className={`mock-wiz__step mock-wiz__step--${state}`} aria-current={state === 'current' ? 'step' : undefined}>
            <span className="mock-wiz__marker">{state === 'done' ? <Check size={14} /> : n}</span>
            <span className="mock-wiz__steptext">
              <span className="mock-wiz__stepname">{s.title}</span>
              {state === 'current' && <span className="mock-wiz__stepdesc">{s.desc}</span>}
            </span>
          </li>
        );
      })}
    </ol>
  );
}

export function Wizard({ step, title, desc, children, primary, secondary, back = step > 1 }: {
  step: number; title: string; desc?: string; children?: ReactNode;
  primary?: ReactNode; secondary?: ReactNode; back?: boolean;
}) {
  return (
    <div className="mock-wiz">
      <aside className="mock-wiz__left">
        <div className="mock-wiz__brand">
          <span className="mock-wiz__mark"><Boxes size={16} /></span>
          creance
        </div>
        <Stepper current={step} />
        <div className="mock-wiz__foot">
          <div className="mock-wiz__assure">
            <span className="mock-wiz__assureicon"><ShieldCheck size={16} /></span>
            <span>
              <span className="mock-wiz__assuretitle">你的 Mac 保持原样</span>
              <span className="mock-wiz__assuretext">不改系统安全设置，不碰主机上的钥匙。</span>
            </span>
          </div>
          <button className="mock-wiz__help">设置遇到问题？查看指南 <ExternalLink size={14} /></button>
        </div>
      </aside>
      <main className="mock-wiz__right">
        <div className="mock-wiz__scroll">
          <div className="mock-wiz__col">
            <div className="mock-wiz__eyebrow">第 {step} 步，共 5 步</div>
            <h1 className="mock-wiz__title">{title}</h1>
            {desc && <p className="mock-wiz__desc">{desc}</p>}
            <div className="mock-wiz__body">{children}</div>
          </div>
        </div>
        <footer className="mock-wiz__bar">
          <div className="mock-wiz__barinner">
            {back && <Button variant="ghost" size="lg"><ArrowLeft size={16} />上一步</Button>}
            <span className="mock-wiz__barspacer" />
            {secondary}
            {primary}
          </div>
        </footer>
      </main>
    </div>
  );
}

/* 分组列表：macOS 设置式的嵌入分组，行高 44。 */
function Group({ children }: { children: ReactNode }) {
  return <div className="mock-group">{children}</div>;
}
function Row({ icon, label, value, tone }: { icon?: ReactNode; label: ReactNode; value?: ReactNode; tone?: 'ok' | 'warn' | 'accent' | 'dim' }) {
  return (
    <div className={`mock-group__row ${tone ? `mock-group__row--${tone}` : ''}`}>
      {icon && <span className="mock-group__icon">{icon}</span>}
      <span className="mock-group__label">{label}</span>
      {value !== undefined && <span className="mock-group__value">{value}</span>}
    </div>
  );
}

/* S1a: 未开始检查 */
export function S1a() {
  return (
    <Wizard
      step={1}
      title="让 AI 在笼子里干活"
      desc="每个账号一台专属的隔离机器：有自己的身份、固定出口和登录态，碰不到你的主机。"
      primary={<Button variant="primary" size="lg">开始检查</Button>}
    >
      <div className="mock-wiz__label">开始前，准备好这几样</div>
      <Group>
        <Row label="一个代理订阅" value="没有的话，下一步可以导入" />
        <Row label="25 GB 可用磁盘" value="按需增长，不会立刻占满" />
        <Row label="8 GB 可用内存" value="环境运行时占用" />
        <Row label="10–20 分钟" value="大部分时间在下载镜像" />
      </Group>
    </Wizard>
  );
}

/* S1b: 前置检查结果 */
export function S1b() {
  const ok = <CircleCheck size={16} />;
  return (
    <Wizard
      step={1}
      back={false}
      title="这台 Mac 可以运行 creance"
      desc="5 项检查全部通过。不通过的项会在这里给出修复动作。"
      secondary={<Button size="lg">重新检查</Button>}
      primary={<Button variant="primary" size="lg">继续</Button>}
    >
      <Group>
        <Row tone="ok" icon={ok} label="系统" value="macOS 14.5 · Apple Silicon" />
        <Row tone="ok" icon={ok} label="虚拟化" value="Apple 虚拟化框架可用" />
        <Row tone="ok" icon={ok} label="可用磁盘" value="42 GB" />
        <Row tone="ok" icon={ok} label="可用内存" value="16 GB" />
        <Row tone="ok" icon={ok} label="网络" value="可以连接下载源" />
      </Group>
    </Wizard>
  );
}

/* W2: 导入代理 */
export function W() {
  return (
    <Wizard
      step={2}
      title="粘贴订阅链接"
      desc="服务商后台可以复制到，以 https:// 开头。也可以粘贴节点或从本机迁移。"
      primary={<Button variant="primary" size="lg">导入并继续</Button>}
    >
      <SegmentedControl options={['订阅链接', '粘贴或文件', '从本机迁移']} value="订阅链接" />
      <Field label="订阅地址"><Input large placeholder="https://" /></Field>
      <div className="mock-wiz__option">
        <span className="mock-wiz__optiontext">
          <span className="mock-wiz__optiontitle">通过主机网络下载</span>
          <span className="mock-wiz__optiondesc">用本机网络直接获取订阅内容，绕过代理。只在订阅地址本身需要直连时打开。</span>
        </span>
        <Switch checked={false} />
      </div>
    </Wizard>
  );
}

/* W3: 命名环境 */
export function W3() {
  return (
    <Wizard
      step={3}
      title="给环境起个名字"
      desc="只给你自己看。建议带上用途和地区，比如「主号-US」。"
      primary={<Button variant="primary" size="lg">创建环境</Button>}
    >
      <Field label="环境名称"><Input large defaultValue="主号-US" /></Field>
      <Field label="备注（可选）"><Input large placeholder="例如：工作号" /></Field>
      <div className="mock-wiz__label">这台机器会认为自己在</div>
      <Group>
        <Row label="出口" value="美国 · 洛杉矶" />
        <Row label="时区" value="America/Los_Angeles" />
        <Row label="语言" value="英语（美国）" />
        <Row label="主机名" value={<code className="mock-code">main-us</code>} />
      </Group>
    </Wizard>
  );
}

/* W4: 创建环境 */
export function W4() {
  const done = <Check size={14} />;
  return (
    <Wizard
      step={4}
      back={false}
      title="正在创建环境"
      desc="可以关闭窗口，创建会在后台继续；下次打开会接着显示进度。"
      secondary={<Button size="lg" disabled title="首次启动阶段不可取消">取消</Button>}
      primary={<Button variant="primary" size="lg">后台运行</Button>}
    >
      <div className="mock-progress">
        <div className="mock-progress__head">
          <span>首次启动 · 阶段 3 / 4</span>
          <span className="mock-progress__elapsed">已用 3 分 12 秒</span>
        </div>
        <div className="mock-progress__track">
          <span className="mock-progress__seg mock-progress__seg--done" />
          <span className="mock-progress__seg mock-progress__seg--done" />
          <span className="mock-progress__seg mock-progress__seg--current" />
          <span className="mock-progress__seg" />
        </div>
      </div>
      <Group>
        <Row tone="ok" icon={done} label="下载镜像" value="1.2 GB · 完成" />
        <Row tone="ok" icon={done} label="创建磁盘" value="完成" />
        <Row tone="accent" icon={<LoaderCircle size={14} className="c-spin" />} label="首次启动" value="进行中" />
        <Row tone="dim" icon={<span className="mock-group__pending" />} label="自检" value="等待" />
      </Group>
      <div className="mock-log">
        <span className="mock-log__ts">14:02:51</span>
        <span>cloud-init: 正在配置用户和网络…</span>
      </div>
    </Wizard>
  );
}

/* W5: 安全检查 */
export function W5() {
  const ok = <CircleCheck size={16} />;
  return (
    <Wizard
      step={5}
      back={false}
      title="隔离已生效"
      desc="18 项通过。2 项目前无法自动检查，如实列出，不算通过。"
      secondary={<Button size="lg">查看全部 20 项</Button>}
      primary={<Button variant="primary" size="lg">开始使用</Button>}
    >
      <Group>
        <Row tone="ok" icon={ok} label="身份" value="主机名、用户、时区一致" />
        <Row tone="ok" icon={ok} label="凭据" value="主机凭据未进入环境" />
        <Row tone="ok" icon={ok} label="网络" value="唯一出口，直连已阻断" />
        <Row tone="ok" icon={ok} label="文件" value="只挂载项目目录" />
        <Row tone="ok" icon={ok} label="出口一致性" value="美国 · 时区和语言匹配" />
      </Group>
      <div className="mock-note">
        <span className="mock-note__icon"><Info size={16} /></span>
        <span>
          <span className="mock-note__title">2 项未覆盖</span>
          <span className="mock-note__text">目前无法自动检查，需要你在环境里人工确认；不影响开始使用。</span>
        </span>
      </div>
    </Wizard>
  );
}
