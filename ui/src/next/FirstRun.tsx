import { useState } from 'react';
import { Boxes, Check, ExternalLink, ShieldCheck } from '../ui/icons';
import type { AcceptedResponse, DoctorCheck, EventsResponse } from '../api/types.gen';

type CheckResult = DoctorCheck;
export type Step = 'welcome' | 'doctor' | 'setup' | 'up' | 'done';

const STEPS = [
  { title: '检查与准备', desc: '确认这台电脑能把环境跑起来。' },
  { title: '创建环境', desc: '分配内存和 CPU，下载镜像并建盘。' },
  { title: '启动', desc: '首次启动、自检，然后进入工作台。' },
];

const STEP_INDEX: Record<Step, number> = { welcome: 1, doctor: 1, setup: 2, up: 3, done: 3 };

const STEP_META: Record<Step, { title: string; desc: string }> = {
  welcome: { title: '先确认这台电脑能跑起来', desc: '检查通过后创建环境；不通过的项目会给出修复动作。不会建议你关闭任何系统安全设置。' },
  doctor: { title: '前置检查', desc: '逐项确认运行条件；不通过的项目会给出修复动作。' },
  setup: { title: '创建环境', desc: '给这台机器分配内存和 CPU；创建后可以在设置里调整。' },
  up: { title: '启动环境', desc: '首次启动会下载镜像并初始化，可能需要 10–20 分钟。' },
  done: { title: '环境已就绪', desc: '进入工作台，选择项目，写下第一件事。' },
};

function token(): string {
  return document.querySelector('meta[name="creance-token"]')?.getAttribute('content') ?? '';
}

async function post<T>(path: string, body: unknown): Promise<T> {
  const res = await fetch(path, {
    method: 'POST',
    headers: { 'content-type': 'application/json', 'x-creance-token': token() },
    body: JSON.stringify(body),
  });
  const json = (await res.json().catch(() => ({}))) as T & { error?: string };
  if (!res.ok) throw new Error(json.error ?? `HTTP ${res.status}`);
  return json;
}

function Stepper({ current }: { current: number }) {
  return (
    <ol className="fr__steps">
      {STEPS.map((s, i) => {
        const n = i + 1;
        const state = n < current ? 'done' : n === current ? 'current' : 'todo';
        return (
          <li key={s.title} className={`fr__step fr__step--${state}`} aria-current={state === 'current' ? 'step' : undefined}>
            <span className="fr__marker">{state === 'done' ? <Check size={14} /> : n}</span>
            <span className="fr__steptext">
              <span className="fr__stepname">{s.title}</span>
              {state === 'current' && <span className="fr__stepdesc">{s.desc}</span>}
            </span>
          </li>
        );
      })}
    </ol>
  );
}

export function FirstRun({ initialStep = 'welcome' }: { initialStep?: Step }) {
  const [step, setStep] = useState<Step>(initialStep);
  const [checks, setChecks] = useState<CheckResult[]>([]);
  const [memory, setMemory] = useState(8);
  const [cpus, setCpus] = useState(4);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const [feed, setFeed] = useState<Array<{ action: string; ok: boolean; at: number }>>([]);

  async function start() {
    setBusy(true);
    setError('');
    try {
      try {
        await post('/api/init', {});
      } catch (e) {
        // An existing profile is fine; only a real init failure blocks.
        if (!String(e).includes('exists')) throw e;
      }
      const res = await fetch('/api/doctor');
      const report = await res.json().catch(() => []);
      setChecks(Array.isArray(report) ? report : []);
      setStep('doctor');
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }

  async function setup() {
    setBusy(true);
    setError('');
    try {
      await post('/api/setup', { memory, cpus });
      setStep('up');
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }

  async function up() {
    setBusy(true);
    setError('');
    try {
      // /api/up is accepted asynchronously (202); poll status/events so the
      // wizard reflects the VM actually coming up instead of lying "done".
      const accepted = await post<AcceptedResponse>('/api/up', {});
      const runId = accepted.run_id;
      // First boot downloads and provisions a VM image; the wizard itself
      // tells the user this can take 10–20 minutes. Polling for only four
      // minutes used to fall silent and invite a duplicate /api/up click.
      let completed = false;
      for (let i = 0; i < 600; i++) {
        await new Promise((r) => setTimeout(r, 2000));
        const events = (await fetch('/api/events').then((r) => r.json()).catch(() => ({ events: [] }))) as EventsResponse;
        const status = (await fetch('/api/status').then((r) => r.json()).catch(() => ({}))) as { up_in_flight?: boolean };
        setFeed(events.events ?? []);
        const done = (events.events ?? [])
          .filter((e) => e.action === 'up' && e.run_id === runId)
          .pop();
        if (!done && status.up_in_flight === false) {
          throw new Error('启动结果事件已丢失（可能 serve 已重启）；请查看环境状态后重试');
        }
        if (done) {
          if (!done.ok) throw new Error('启动失败；详情见 workbench 日志');
          setStep('done');
          completed = true;
          break;
        }
      }
      if (!completed) {
        throw new Error('启动等待超过 20 分钟仍未完成；请先查看事件日志。若启动线程仍在运行，重新点击只会恢复等待，不会重复启动。');
      }
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }

  const idx = STEP_INDEX[step];
  const meta = STEP_META[step];
  const hasBlockingCheck = checks.some((c) => c.status === 'fail');

  return (
    <div className="fr">
      <aside className="fr__left">
        <div className="fr__brand">
          <span className="fr__mark"><Boxes size={16} /></span>
          creance
        </div>
        <Stepper current={idx} />
        <div className="fr__foot">
          <div className="fr__assure">
            <span className="fr__assureicon"><ShieldCheck size={16} /></span>
            <span>
              <span className="fr__assuretitle">你的电脑保持原样</span>
              <span className="fr__assuretext">不改系统安全设置，不碰主机上的钥匙。</span>
            </span>
          </div>
          <button className="fr__help" type="button">设置遇到问题？查看指南 <ExternalLink size={14} /></button>
        </div>
      </aside>
      <div className="fr__right">
        <div className="fr__scroll">
          <div className="fr__col">
            <span className="fr__eyebrow">第 {idx} 步，共 3 步</span>
            <h1 className="fr__title">{meta.title}</h1>
            <p className="fr__desc">{meta.desc}</p>
            <div className="fr__body">
              {step === 'welcome' && (
                <p className="fr__hint">需要约 10–20 分钟；环境磁盘约 25 GB，不会立刻占满。</p>
              )}
              {step === 'doctor' && (
                <div className="fr__checks">
                  {checks.length === 0 && (
                    <div className="fr__check">
                      <span className="fr__dot" />
                      <span className="fr__check-detail">检查完成，继续即可</span>
                    </div>
                  )}
                  {checks.map((c, i) => (
                    <div className="fr__check" key={`${c.name}-${i}`}>
                      <span className={`fr__dot ${c.status === 'ok' ? '' : `fr__dot--${c.status}`}`} />
                      <span className="fr__check-name">{c.name}</span>
                      <span className="fr__check-detail">{c.detail}</span>
                    </div>
                  ))}
                </div>
              )}
              {step === 'setup' && (
                <div className="fr__row">
                  <label className="fr__field">
                    内存（GB）
                    <input className="fr__input" type="number" min={4} max={32} value={memory} onChange={(e) => setMemory(Number(e.target.value) || 8)} />
                  </label>
                  <label className="fr__field">
                    CPU
                    <input className="fr__input" type="number" min={2} max={16} value={cpus} onChange={(e) => setCpus(Number(e.target.value) || 4)} />
                  </label>
                </div>
              )}
              {step === 'up' && (
                <div className="fr__feed" aria-live="polite">
                  {feed.length === 0 && <div className="fr__feedrow"><span className="fr__dot" /><span className="fr__feedaction">等待启动…</span></div>}
                  {feed.map((e, i) => (
                    <div className="fr__feedrow" key={`${e.at}-${i}`}>
                      <span className={`fr__dot ${e.ok ? '' : 'fr__dot--fail'}`} />
                      <span className="fr__feedaction">{e.action}</span>
                      <span className="fr__feedok">{e.ok ? 'ok' : 'failed'}</span>
                    </div>
                  ))}
                </div>
              )}
              {step === 'done' && <p className="fr__hint">之后可以在工作台里切换项目、查看任务和日志。</p>}
            </div>
          </div>
        </div>
        <div className="fr__bar">
          <div className="fr__barinner">
            {error && <span className="fr__error" role="alert">{error}</span>}
            <div className="fr__barspacer" />
            {step === 'doctor' && (
              <button className="fr__btn" disabled={busy} onClick={start}>重新检查</button>
            )}
            {step === 'welcome' && (
              <button className="fr__btn fr__btn--primary" disabled={busy} onClick={start}>开始设置</button>
            )}
            {step === 'doctor' && (
              <button
                className="fr__btn fr__btn--primary"
                disabled={busy || hasBlockingCheck}
                title={hasBlockingCheck ? '先修复检查失败的项目' : undefined}
                onClick={() => setStep('setup')}
              >
                继续
              </button>
            )}
            {step === 'setup' && (
              <button className="fr__btn fr__btn--primary" disabled={busy} onClick={setup}>创建</button>
            )}
            {step === 'up' && (
              <button className="fr__btn fr__btn--primary" disabled={busy} onClick={up}>启动</button>
            )}
            {step === 'done' && (
              <button className="fr__btn fr__btn--primary" onClick={() => window.location.reload()}>进入工作台</button>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}
