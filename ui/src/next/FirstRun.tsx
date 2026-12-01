import { useState } from 'react';

type Check = { status: 'ok' | 'warn' | 'fail'; name: string; detail: string };
type Step = 'welcome' | 'doctor' | 'setup' | 'up' | 'done';

function token(): string {
  return document.querySelector('meta[name="creance-token"]')?.getAttribute('content') ?? '';
}

async function post(path: string, body: unknown): Promise<{ ok?: boolean; error?: string }> {
  const res = await fetch(path, {
    method: 'POST',
    headers: { 'content-type': 'application/json', 'x-creance-token': token() },
    body: JSON.stringify(body),
  });
  const json = (await res.json().catch(() => ({}))) as { ok?: boolean; error?: string };
  if (!res.ok) throw new Error(json.error ?? `HTTP ${res.status}`);
  return json;
}

export function FirstRun() {
  const [step, setStep] = useState<Step>('welcome');
  const [checks, setChecks] = useState<Check[]>([]);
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
      await post('/api/up', {});
      for (let i = 0; i < 120; i++) {
        await new Promise((r) => setTimeout(r, 2000));
        const status = await fetch('/api/status').then((r) => r.json()).catch(() => ({}));
        const events = await fetch('/api/events').then((r) => r.json()).catch(() => ({ events: [] }));
        setFeed(events.events ?? []);
        const done = (events.events ?? []).filter((e: { action: string }) => e.action === 'up').pop();
        if (done) {
          if (!done.ok) throw new Error('启动失败；详情见 workbench 日志');
          setStep('done');
          break;
        }
        if (status.vm_running) {
          setStep('done');
          break;
        }
      }
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }

  const idx = { welcome: 1, doctor: 1, setup: 2, up: 3, done: 3 }[step];

  return (
    <div className="fr">
      <div className="fr__left">
        <div className="fr__brand">creance</div>
        <h1 className="fr__title">让 AI 在笼子里干活</h1>
        <p className="fr__desc">每个账号一台专属的隔离机器：有自己的身份、固定出口和登录态，碰不到你的主机和钥匙。</p>
        <ol className="fr__steps">
          <li className={`fr__step ${idx >= 1 ? (idx > 1 ? 'fr__step--done' : 'fr__step--current') : ''}`}><span className="fr__num">1</span>检查与准备</li>
          <li className={`fr__step ${idx >= 2 ? (idx > 2 ? 'fr__step--done' : 'fr__step--current') : ''}`}><span className="fr__num">2</span>创建环境</li>
          <li className={`fr__step ${idx >= 3 ? (idx > 3 ? 'fr__step--done' : 'fr__step--current') : ''}`}><span className="fr__num">3</span>启动</li>
        </ol>
      </div>
      <div className="fr__right">
        <div className="fr__card">
          {step === 'welcome' && (
            <>
              <h2 className="fr__h2">先确认这台 Mac 能跑起来</h2>
              <p className="fr__p">检查通过后创建环境；不通过的项目会给出修复动作。不会建议你关闭任何系统安全设置。</p>
              <div className="fr__actions">
                <button className="fr__btn fr__btn--primary" disabled={busy} onClick={start}>开始设置</button>
              </div>
              <p className="fr__hint">需要约 10–20 分钟；环境磁盘约 25 GB，不会立刻占满。</p>
            </>
          )}
          {step === 'doctor' && (
            <>
              <h2 className="fr__h2">前置检查</h2>
              <div className="fr__checks">
                {checks.length === 0 && <div className="fr__check"><span className="fr__dot" /><span className="fr__check-detail">检查完成，继续即可</span></div>}
                {checks.map((c) => (
                  <div className="fr__check" key={c.name}>
                    <span className={`fr__dot ${c.status === 'ok' ? '' : `fr__dot--${c.status}`}`} />
                    <span className="fr__check-name">{c.name}</span>
                    <span className="fr__check-detail">{c.detail}</span>
                  </div>
                ))}
              </div>
              <div className="fr__actions">
                <button className="fr__btn" disabled={busy} onClick={start}>重新检查</button>
                <button className="fr__btn fr__btn--primary" disabled={busy} onClick={() => setStep('setup')}>继续</button>
              </div>
            </>
          )}
          {step === 'setup' && (
            <>
              <h2 className="fr__h2">创建环境</h2>
              <p className="fr__p">给这台机器分配内存和 CPU；创建后可以在设置里调整。</p>
              <div className="fr__row">
                <label className="fr__field">内存（GB）<input className="fr__input" type="number" min={4} max={32} value={memory} onChange={(e) => setMemory(Number(e.target.value) || 8)} /></label>
                <label className="fr__field">CPU<input className="fr__input" type="number" min={2} max={16} value={cpus} onChange={(e) => setCpus(Number(e.target.value) || 4)} /></label>
              </div>
              <div className="fr__actions">
                <button className="fr__btn fr__btn--primary" disabled={busy} onClick={setup}>创建</button>
              </div>
            </>
          )}
          {step === 'up' && (
            <>
              <h2 className="fr__h2">启动环境</h2>
              <p className="fr__p">首次启动会下载镜像并初始化，可能需要几分钟。</p>
              <div className="fr__feed">
                {feed.map((e, i) => (
                  <div className="fr__feedrow" key={`${e.at}-${i}`}>
                    <span className={`fr__dot ${e.ok ? '' : 'fr__dot--fail'}`} />
                    <span className="fr__feedaction">{e.action}</span>
                    <span className="fr__feedok">{e.ok ? 'ok' : 'failed'}</span>
                  </div>
                ))}
              </div>
              <div className="fr__actions">
                <button className="fr__btn fr__btn--primary" disabled={busy} onClick={up}>启动</button>
              </div>
            </>
          )}
          {step === 'done' && (
            <>
              <h2 className="fr__h2">环境已就绪</h2>
              <p className="fr__p">进入工作台，选择项目，写下第一件事。</p>
              <div className="fr__actions">
                <button className="fr__btn fr__btn--primary" onClick={() => window.location.reload()}>进入工作台</button>
              </div>
            </>
          )}
          {error && <p className="fr__error">{error}</p>}
        </div>
      </div>
    </div>
  );
}
