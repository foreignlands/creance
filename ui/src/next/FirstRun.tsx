import { hostPreview } from '../workbench/updates';
import { useEffect, useId, useRef, useState } from 'react';
import { Check, ShieldCheck } from '../ui/icons';
import type { ConfigResetResponse, DoctorCheck, FirstRunView, ImportedResponse, NodeInfo, NetworkVerifyResponse, ScanLocalResponse, StatusResponse } from '../api/types.gen';
import { apiGet, apiPost } from '../api/client';
import { dismissOperation, pendingOperation, submitOperation, readWithTimeout, recentHistory, type HistoryView } from '../api/operations';
import { readNodes, readStatus, readinessText, workbenchCommand } from '../api/status';
import setupPrompt from './install-prompt.txt?raw';

type CheckResult = DoctorCheck;
export type Step = FirstRunView['resume_step' | 'after_proxy_step'] | 'doctor' | 'done';

const STEPS = [
  { title: '检查与准备', desc: '确认这台电脑能把环境跑起来。' },
  { title: '接入代理', desc: '导入订阅并选择一个出口节点。' },
  { title: '创建环境', desc: '分配内存和 CPU，下载镜像并建盘。' },
  { title: '启动', desc: '首次启动、自检，然后进入工作台。' },
];

const STEP_INDEX: Record<Step, number | null> = {
  welcome: 1, doctor: 1, proxy: 2, setup: 3, up: 4, done: 4,
  recovery: null, creating: null,
};

const STEP_META: Record<Exclude<Step, 'done'>, { title: string; desc: string }> = {
  welcome: { title: '先确认这台电脑能跑起来', desc: '检查通过后创建环境；不通过的项目会给出修复动作。不会建议你关闭任何系统安全设置。' },
  doctor: { title: '前置检查', desc: '逐项确认运行条件；不通过的项目会给出修复动作。' },
  setup: { title: '创建环境', desc: '为环境分配内存和 CPU。请为主机上的其他应用留出资源。' },
  recovery: { title: '请先检查已有环境', desc: '暂时无法确认环境状态。请保留已有文件，等待其他操作结束后重新检查。' },
  creating: { title: '正在创建环境', desc: '已有创建任务在运行。请等待任务完成，再点“重新检查”查看结果。' },
  proxy: { title: '接入代理节点', desc: '粘贴订阅链接即可导入；首次配置还没有代理时，可以勾选通过主机网络下载订阅文本。' },
  up: { title: '启动环境', desc: '首次启动会下载基础组件并初始化。慢网下可能超过一小时，可稍后回来查看结果。' },
};

function SetupHelp() {
  const [copy, setCopy] = useState<'ready' | 'copied' | 'manual'>('ready');
  async function copyPrompt() {
    try {
      await navigator.clipboard.writeText(setupPrompt);
      setCopy('copied');
    } catch {
      setCopy('manual');
    }
  }
  return (
    <div className="fr__panel">
      <h2 className="fr__paneltitle">让本机 AI 助手协助配置</h2>
      <p className="fr__hint">复制后粘贴给能操作这台电脑的助手。提示词不含你的配置和登录信息。</p>
      <div className="fr__row">
        <button type="button" className="fr__btn" onClick={copyPrompt}>复制 AI 配置提示词</button>
        <span className="fr__hint" role="status">
          {copy === 'copied' ? '已复制' : copy === 'manual' ? '请手动复制下方文字' : ''}
        </span>
      </div>
      <details className="fr__hint" open={copy === 'manual' || undefined}>
        <summary>查看提示词</summary>
        <label className="fr__field">
          <textarea className="fr__textarea" readOnly aria-label="AI 配置提示词"
            onFocus={event => event.currentTarget.select()} value={setupPrompt} />
        </label>
      </details>
    </div>
  );
}

function SetupUpdates() {
  const [preview, setPreview] = useState<Awaited<ReturnType<typeof hostPreview>>>();
  const [failed, setFailed] = useState(false);
  const [checking, setChecking] = useState(false);
  async function check() {
    if (checking) return;
    setChecking(true);
    setFailed(false);
    try {
      setPreview(await hostPreview());
    } catch {
      setPreview(undefined);
      setFailed(true);
    } finally {
      setChecking(false);
    }
  }
  return (
    <details className="fr__help" onToggle={e => { if (e.currentTarget.open) void check(); }}>
      <summary id="setup-updates">版本与更新</summary>
      <div role="status">
        {checking ? '正在检查本地版本…' : failed ? '未能读取版本。请重新展开检查。' : preview && <>
          <strong>Creance {preview.version}</strong>
          <p>{preview.channel}</p>
          <p>{preview.detail}</p>
        </>}
      </div>
    </details>
  );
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

function setupPhaseLabel(phase: string): string {
  const labels: Record<string, string> = {
    starting: '正在提交创建请求…',
    idle: '等待创建开始…',
    validating: '检查配置与身份…',
    preparing: '准备工作目录…',
    creating: '创建虚拟磁盘…',
    'downloading-image': '下载 Ubuntu 镜像（仅首次）…',
    'creating-disk': '写入虚拟磁盘与 cloud-init…',
    finalizing: '写入环境指纹…',
  };
  return Object.hasOwn(labels, phase) ? labels[phase] : '正在创建环境…';
}

export function ConfigRepair({ error }: { error: string }) {
  const [busy, setBusy] = useState(false);
  const [repairError, setRepairError] = useState('');
  const [backup, setBackup] = useState('');

  async function repair() {
    setBusy(true);
    setRepairError('');
    try {
      const r = await apiPost<ConfigResetResponse>('/api/config-reset', {});
      setBackup(r.backup ?? '');
    } catch (e) {
      setRepairError(String(e));
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="fr">
      <aside className="fr__left">
        <div className="wordmark">Creance</div>
        <div className="fr__foot">
          <SetupUpdates />
          <div className="fr__assure">
            <span className="fr__assureicon"><ShieldCheck size={16} /></span>
            <span>
              <span className="fr__assuretitle">修复不会跳过安全检查</span>
              <span className="fr__assuretext">损坏文件会先备份；代理、环境和出口规则之后重新确认。</span>
            </span>
          </div>
        </div>
      </aside>
      <div className="fr__right">
        <div className="fr__scroll">
          <div className="fr__col">
            <span className="fr__eyebrow">配置修复</span>
            <h1 className="fr__title">配置文件损坏，无法安全继续</h1>
            <p className="fr__desc">为避免把坏配置误当成“未配置”，向导已停下。你可以备份坏文件并恢复默认配置，也可以退出后手工修复。</p>
            <div className="fr__body">
              <section className="fr__panel">
                <div className="fr__paneltitle">检测到的错误</div>
                <p className="fr__error">{error}</p>
              </section>
              {backup ? (
                <section className="fr__panel">
                  <div className="fr__paneltitle">已恢复默认配置</div>
                  <p className="fr__hint">损坏文件已备份到：{backup}</p>
                  <button className="fr__btn fr__btn--primary" type="button" onClick={() => window.location.reload()}>重新进入向导</button>
                </section>
              ) : (
                <>
                  {repairError && <p className="fr__error">{repairError}</p>}
                  <div className="fr__row">
                    <button className="fr__btn fr__btn--primary" type="button" disabled={busy} onClick={repair}>
                      {busy ? '正在备份并修复…' : '备份并恢复默认配置'}
                    </button>
                  </div>
                </>
              )}
            </div>
          </div>
        </div>
      </div>
    </div>
  );
}

function showCurrentStatus() {
  dismissOperation();
  window.location.reload();
}

function History({ initial }: { initial: HistoryView }) {
  const [history, setHistory] = useState(initial);
  const [checking, setChecking] = useState(false);
  async function refresh() {
    if (history.expired) return window.location.reload();
    setChecking(true);
    setHistory(await recentHistory());
    setChecking(false);
  }
  return (
    <details className="fr__more">
      <summary>{history.heading}</summary>
      {history.entries.map((entry, i) => <p key={i} className="fr__hint">{entry}</p>)}
      <button type="button" className="fr__btn" disabled={checking} onClick={refresh}>
        {history.expired ? '刷新页面' : '重新读取记录'}
      </button>
    </details>
  );
}

export function OperationReview({ summary, recent }: { summary: string; recent: HistoryView }) {
  return (
    <main className="fr">
      <section className="fr__right">
        <div className="fr__scroll">
          <div className="fr__col">
            <h1 className="fr__title">核对上次操作</h1>
            <p className="fr__desc" role="status">{summary}</p>
            <p className="fr__hint">重新检查只会读取记录。查看当前状态会退出记录核对，不会取消或重复提交操作。</p>
            <History initial={recent} />
          </div>
        </div>
        <div className="fr__bar">
          <div className="fr__barinner">
            <div className="fr__barspacer" />
            <button className="fr__btn" type="button" onClick={showCurrentStatus}>查看当前状态</button>
            <button className="fr__btn fr__btn--primary" type="button" onClick={() => window.location.reload()}>重新检查</button>
          </div>
        </div>
      </section>
    </main>
  );
}

// The CLI can finish onboarding while first_run.resume_step still says "proxy".
export function onboardingComplete(status: StatusResponse | null) {
  return status?.onboarding_complete === true && !status.config_error;
}

export function FirstRun({ view, recent }: { view: FirstRunView; recent?: HistoryView }) {
  const [step, setStep] = useState<Step>(view.resume_step);
  const [checks, setChecks] = useState<CheckResult[]>([]);
  const [memory, setMemory] = useState(8);
  const [cpus, setCpus] = useState(4);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const [nodes, setNodes] = useState<NodeInfo[] | null>();
  const [completed, setCompleted] = useState<StatusResponse['readiness'] | null>(null);
  const proxyRead = useRef<AbortController | null>(null);
  const [selectedNode, setSelectedNode] = useState('');
  const proxyNodeGroup = useId();
  const [subName, setSubName] = useState('我的订阅');
  const [subUrl, setSubUrl] = useState('');
  const [hostDownload, setHostDownload] = useState(true);
  const [pasteName, setPasteName] = useState('粘贴配置');
  const [pasteContent, setPasteContent] = useState('');
  const [localConfigs, setLocalConfigs] = useState<ScanLocalResponse['found']>([]);
  const [proxyNotice, setProxyNotice] = useState('');
  const [setupPhase, setSetupPhase] = useState('idle');
  const provisionWait = useRef<AbortController | null>(null);
  const edited = useRef(false);
  const [externalReady, setExternalReady] = useState(false);

  useEffect(() => () => provisionWait.current?.abort(), []);

  function handoff(status: StatusResponse | null) {
    if (!onboardingComplete(status)) return false;
    if (edited.current) setExternalReady(true);
    else window.location.replace('/');
    return true;
  }

  useEffect(() => {
    if (busy || error || externalReady || step === 'done' || step === 'creating' || step === 'recovery') return;
    const controller = new AbortController();
    let checking = false;
    async function check() {
      if (checking || document.hidden || pendingOperation()) return;
      checking = true;
      const status = await readWithTimeout<StatusResponse>('/api/status', controller.signal);
      checking = false;
      if (!controller.signal.aborted && !document.hidden && !pendingOperation()) handoff(status);
    }
    const timer = setInterval(check, 8000);
    window.addEventListener('focus', check);
    document.addEventListener('visibilitychange', check);
    return () => {
      controller.abort();
      clearInterval(timer);
      window.removeEventListener('focus', check);
      document.removeEventListener('visibilitychange', check);
    };
  }, [busy, error, externalReady, step]);

  // Close the gap before the next poll, including after a long network check.
  async function nextStep(signal?: AbortSignal) {
    const status = await readWithTimeout<StatusResponse>('/api/status', signal);
    if (signal?.aborted) return;
    if (pendingOperation() || status?.config_error || typeof status?.onboarding_complete !== 'boolean') {
      setError('暂时无法确认首启状态，请重新检查。');
      return;
    }
    if (handoff(status)) return;
    if (!status.first_run?.after_proxy_step) setError('首启状态响应不完整');
    return status.first_run?.after_proxy_step;
  }

  async function start() {
    setBusy(true);
    setError('');
    try {
      // Existing valid profiles are a success response from /api/init.
      await apiPost('/api/init', {});
      const report = await apiGet<DoctorCheck[]>('/api/doctor');
      if (!Array.isArray(report)) throw new Error('前置检查结果格式不正确');
      setChecks(report);
      setStep('doctor');
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }

  async function runProvision(action: 'setup' | 'up') {
    if (provisionWait.current) return;
    const controller = new AbortController();
    provisionWait.current = controller;
    setBusy(true);
    setError('');
    if (action === 'setup') setSetupPhase('starting');
    try {
      const next = await nextStep(controller.signal);
      if (!next) return;
      if (next !== action) {
        setStep(next);
        return;
      }
      const failure = await submitOperation(action === 'setup' ? { memory, cpus } : 'up', {
        signal: controller.signal, onSetupPhase: setSetupPhase,
      });
      if (controller.signal.aborted) return;
      if (failure) {
        setError(failure);
      } else if (action === 'setup') {
        setStep('up');
      } else {
        const status = await readStatus(controller.signal);
        if (controller.signal.aborted) return;
        setCompleted(status?.readiness ?? null);
        setStep('done');
      }
    } finally {
      provisionWait.current = null;
      if (!controller.signal.aborted) setBusy(false);
    }
  }

  async function recheckCompletion() {
    if (provisionWait.current) return;
    const controller = new AbortController();
    provisionWait.current = controller;
    setBusy(true);
    const status = await readStatus(controller.signal);
    provisionWait.current = null;
    if (!controller.signal.aborted) {
      setCompleted(status?.readiness ?? null);
      setBusy(false);
    }
  }

  useEffect(() => {
    if (step !== 'proxy') return;
    void refreshProxy();
    return () => proxyRead.current?.abort();
  }, [step]);

  async function refreshProxy() {
    proxyRead.current?.abort();
    const controller = new AbortController();
    proxyRead.current = controller;
    setNodes(undefined);
    const [list, status] = await Promise.all([readNodes(controller.signal), readStatus(controller.signal)]);
    if (controller.signal.aborted) return;
    setNodes(list);
    setSelectedNode(current => {
      const choice = current || status?.selected || '';
      return list?.some(n => n.id === choice) ? choice : '';
    });
  }

  async function importSubscription() {
    if (!subName.trim() || !subUrl.trim()) {
      setError('订阅名称和链接都不能为空');
      return;
    }
    setBusy(true);
    setError('');
    setProxyNotice('');
    try {
      const r = await apiPost<ImportedResponse>('/api/proxy/import', {
        name: subName.trim(),
        url: subUrl.trim(),
        host_download: hostDownload,
      });
      setSubUrl('');
      setProxyNotice(`导入成功，共 ${r.nodes} 个节点；请在下方选择一个出口。`);
      await refreshProxy();
    } catch (e) {
      const hint = hostDownload
        ? '请检查链接，或改用粘贴或本机配置导入。'
        : '请检查链接。首次配置还没有代理时，可以勾选「通过主机网络下载」。';
      setError(`${e instanceof Error ? e.message : String(e)} ${hint}`);
    } finally {
      setBusy(false);
    }
  }

  async function importPaste() {
    if (!pasteName.trim() || !pasteContent.trim()) {
      setError('配置名称和内容都不能为空');
      return;
    }
    setBusy(true);
    setError('');
    setProxyNotice('');
    try {
      const r = await apiPost<ImportedResponse>('/api/proxy/import-paste', {
        name: pasteName.trim(),
        content: pasteContent,
      });
      setPasteContent('');
      setProxyNotice(`导入成功，共 ${r.nodes} 个节点；请在下方选择一个出口。`);
      await refreshProxy();
    } catch (e) {
      setError(`${e instanceof Error ? e.message : String(e)}\n→ 支持 Clash YAML 或每行一条分享链接。`);
    } finally {
      setBusy(false);
    }
  }

  async function scanLocal() {
    setBusy(true);
    setError('');
    try {
      const r = await apiGet<ScanLocalResponse>('/api/proxy/scan-local');
      setLocalConfigs(r.found ?? []);
      if ((r.found ?? []).length === 0) setProxyNotice('没有发现 Clash Verge / Clash 的本机配置。');
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }

  async function importLocal(path: string) {
    setBusy(true);
    setError('');
    setProxyNotice('');
    try {
      const name = path.split('/').pop()?.replace(/\.(yaml|yml|txt)$/i, '') || '本机配置';
      const r = await apiPost<ImportedResponse>('/api/proxy/import-local', { path, name });
      setProxyNotice(`已从本机配置导入，共 ${r.nodes} 个节点；请在下方选择一个出口。`);
      await refreshProxy();
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }

  async function continueFromProxy(verify: boolean) {
    if (busy) return;
    if (verify && !selectedNode) {
      setError('请先点击选择一个出口节点');
      return;
    }
    setBusy(true);
    setError('');
    try {
      let next = await nextStep();
      if (verify && (next === 'setup' || next === 'up')) {
        setProxyNotice('正在启动代理核心、绑定出口地区并验证联网；可能需要 30 秒…');
        await apiPost<NetworkVerifyResponse>('/api/network-verify', { node: selectedNode });
        setProxyNotice('');
        next = await nextStep();
      }
      if (next) setStep(next);
    } catch (e) {
      setProxyNotice('');
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }

  // Re-read the backend decision before offering another write.
  const provisionError = (step === 'setup' || step === 'up') && !!error;
  const idx = provisionError ? null : STEP_INDEX[step];
  const completion = readinessText(completed);
  const command = workbenchCommand(completion.action?.id);
  const meta = provisionError
    ? { title: '请重新检查环境状态', desc: '重新检查只会读取当前状态，不会重复提交请求。' }
    : step === 'done' ? completion : STEP_META[step];
  const proxyLocked = busy || externalReady;
  const hasBlockingCheck = checks.some((c) => c.status === 'fail');

  return (
    <div className="fr" onChangeCapture={() => { edited.current = true; }}>
      <aside className="fr__left">
        <div className="wordmark">Creance</div>
        {idx !== null && <Stepper current={idx} />}
        <div className="fr__foot">
          <SetupUpdates />
          <div className="fr__assure">
            <span className="fr__assureicon"><ShieldCheck size={16} /></span>
            <span>
              <span className="fr__assuretitle">你的电脑保持原样</span>
              <span className="fr__assuretext">不改系统安全设置，不碰主机上的钥匙。</span>
            </span>
          </div>
          {idx !== null && (
            <details className="fr__help">
              <summary>设置遇到问题？查看指南</summary>
              <p>请先处理检查中未通过的项目。还没有代理节点时，可选择“稍后配置”。</p>
              <p>创建或启动中断后，保留已有磁盘和工作区，查看近期操作记录并核对状态，避免重复提交。</p>
            </details>
          )}
        </div>
      </aside>
      <div className="fr__right">
        <div className="fr__scroll">
          <div className="fr__col">
            <span className="fr__eyebrow">{idx === null ? '环境状态' : `第 ${idx} 步，共 4 步`}</span>
            <h1 className="fr__title">{meta.title}</h1>
            <p className="fr__desc">{meta.desc}</p>
            {recent && step === view.resume_step && <History initial={recent} />}
            <div className="fr__body">
              {step === 'welcome' && (
                <p className="fr__hint">创建时下载系统镜像，首次启动后按需安装 Agent。磁盘约 25 GB，按使用量占用。</p>
              )}
              {(step === 'welcome' || (step === 'doctor' && hasBlockingCheck)) && <SetupHelp />}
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
              {step === 'recovery' && (
                <p className="fr__hint">请先检查环境目录，备份虚拟磁盘和工作文件。不要删除或覆盖原文件，也不要手动补写创建标记。</p>
              )}
              {step === 'creating' && (
                <p className="fr__hint">重新检查只会读取当前状态，不会中断或重复创建。</p>
              )}
              {provisionError && <p className="fr__error" role="alert">{error}</p>}
              {step === 'setup' && !provisionError && (
                busy ? (
                  <div className="fr__panel" aria-live="polite">
                    <div className="fr__paneltitle">正在创建环境</div>
                    <div className="fr__progressrow"><span className="fr__dot" />{setupPhaseLabel(setupPhase)}</div>
                    <p className="fr__hint">首次创建需要下载 Ubuntu 镜像并写入虚拟磁盘，请等待创建完成。</p>
                  </div>
                ) : (
                  <div className="fr__row">
                    <label className="fr__field">
                      内存（GB）
                      <input className="fr__input" type="number" min={4} max={32} readOnly={externalReady} value={memory} onChange={(e) => setMemory(Number(e.target.value) || 8)} />
                    </label>
                    <label className="fr__field">
                      CPU
                      <input className="fr__input" type="number" min={2} max={16} readOnly={externalReady} value={cpus} onChange={(e) => setCpus(Number(e.target.value) || 4)} />
                    </label>
                  </div>
                )
              )}
              {step === 'proxy' && (
                <>
                  <section className="fr__panel">
                    <div className="fr__paneltitle">订阅链接</div>
                    <label className="fr__field">
                      订阅链接
                      <input
                        className="fr__input"
                        type="url"
                        placeholder="https://…"
                        readOnly={externalReady}
                        value={subUrl}
                        onChange={(e) => setSubUrl(e.target.value)}
                      />
                    </label>
                    <div className="fr__row fr__row--align">
                      <label className="fr__field fr__field--compact">
                        名称
                        <input className="fr__input" readOnly={externalReady} value={subName} onChange={(e) => setSubName(e.target.value)} />
                      </label>
                      <button className="fr__btn fr__btn--primary" type="button" disabled={proxyLocked || !subUrl.trim()} onClick={importSubscription}>导入订阅</button>
                    </div>
                    <label className="fr__checkline">
                      <input type="checkbox" disabled={proxyLocked} checked={hostDownload} onChange={(e) => setHostDownload(e.target.checked)} />
                      <span>通过主机网络下载订阅文本（只用于首次拿到订阅，不改变之后流量的出口规则）</span>
                    </label>
                  </section>

                  <details className="fr__more">
                    <summary>其他导入方式：粘贴配置或迁移本机 Clash</summary>
                    <section className="fr__panel">
                    <div className="fr__paneltitle">粘贴配置</div>
                    <label className="fr__field">
                      Clash YAML 或分享链接
                      <textarea
                        className="fr__textarea"
                        rows={4}
                        placeholder="proxies: … 或 ss:// / vmess:// / vless:// 每行一条"
                        readOnly={externalReady}
                        value={pasteContent}
                        onChange={(e) => setPasteContent(e.target.value)}
                      />
                    </label>
                    <div className="fr__row fr__row--align">
                      <label className="fr__field fr__field--compact">
                        名称
                        <input className="fr__input" readOnly={externalReady} value={pasteName} onChange={(e) => setPasteName(e.target.value)} />
                      </label>
                      <button className="fr__btn" type="button" disabled={proxyLocked || !pasteContent.trim()} onClick={importPaste}>导入粘贴内容</button>
                    </div>
                  </section>

                  <section className="fr__panel">
                    <div className="fr__paneltitle">从本机 Clash / Clash Verge 迁移</div>
                    <button className="fr__btn" type="button" disabled={proxyLocked} onClick={scanLocal}>扫描本机配置</button>
                    {localConfigs.length > 0 && (
                      <div className="fr__files">
                        {localConfigs.map((f) => (
                          <button className="fr__file" type="button" key={f.path} disabled={proxyLocked} onClick={() => importLocal(f.path)}>
                            <span className="fr__filepath">{f.path}</span>
                            <span className="fr__filesize">{Math.max(1, Math.round(f.size / 1024))} KB</span>
                          </button>
                        ))}
                      </div>
                    )}
                    </section>
                  </details>

                  {proxyNotice && <p className="fr__notice">{proxyNotice}</p>}
                  <section className="fr__panel">
                    <div className="fr__paneltitle">选择出口节点</div>
                    {nodes === undefined ? (
                      <p className="fr__hint">正在读取节点列表…</p>
                    ) : nodes === null ? (
                      <button className="fr__btn" type="button" disabled={proxyLocked} onClick={refreshProxy}>暂无法读取节点，重新检查</button>
                    ) : nodes.length === 0 ? (
                      <p className="fr__hint">还没有节点。导入订阅、粘贴配置，或从本机 Clash 配置迁移。</p>
                    ) : (
                      <div className="fr__nodes" role="radiogroup" aria-label="出口节点">
                        {nodes.map((n) => (
                          <label
                            key={n.id}
                            className={`fr__node ${selectedNode === n.id ? 'fr__node--selected' : ''}`}
                          >
                            <input
                              className="fr__node-radio"
                              type="radio"
                              name={proxyNodeGroup}
                              checked={selectedNode === n.id}
                              disabled={proxyLocked}
                              onChange={() => setSelectedNode(n.id)}
                            />
                            <span className="fr__nodename">{n.name}</span>
                            <span className="fr__nodemeta">{n.type} · {n.source}</span>
                          </label>
                        ))}
                      </div>
                    )}
                  </section>
                </>
              )}
              {step === 'up' && !provisionError && (
                <div className="fr__feed" aria-live="polite">
                  <div className="fr__feedrow"><span className="fr__dot" /><span className="fr__feedaction">{busy ? '正在等待启动结果…' : '等待启动…'}</span></div>
                </div>
              )}
              {step === 'done' && (command === 'check' || command === 'security-check') && (
                <p className="fr__hint">进入工作台后，点击「{command === 'check' ? completion.action?.label : '运行安全检查'}」。</p>
              )}
              {step === 'done' && completion.reminders.map(text => <p key={text} className="fr__hint">{text}</p>)}
            </div>
          </div>
        </div>
        <div className="fr__bar">
          {externalReady ? <div className="fr__barinner">
            <span className="fr__hint" role="status">环境已在其他地方完成配置。离开后会丢弃未提交的输入。</span>
            <div className="fr__barspacer" />
            <button className="fr__btn fr__btn--primary" onClick={() => window.location.reload()}>进入工作台</button>
          </div> : <div className="fr__barinner">
            {error && !provisionError && <span className="fr__error" role="alert">{error}</span>}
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
                onClick={() => setStep('proxy')}
              >
                继续
              </button>
            )}
            {provisionError && pendingOperation() && (
              <button className="fr__btn" type="button" onClick={showCurrentStatus}>查看当前状态</button>
            )}
            {(step === 'recovery' || step === 'creating' || provisionError) && (
              <button className="fr__btn fr__btn--primary" type="button" onClick={() => window.location.reload()}>重新检查</button>
            )}
            {step === 'setup' && !provisionError && (
              <button className="fr__btn fr__btn--primary" disabled={busy} onClick={() => void runProvision('setup')}>创建</button>
            )}
            {step === 'proxy' && (
              <>
                <button className="fr__btn" disabled={busy} onClick={() => void continueFromProxy(false)}>稍后配置</button>
                <button className="fr__btn fr__btn--primary" disabled={busy || !nodes || !selectedNode} onClick={() => void continueFromProxy(true)}>选择并验证</button>
              </>
            )}
            {step === 'up' && !provisionError && (
              <button className="fr__btn fr__btn--primary" disabled={busy} onClick={() => void runProvision('up')}>启动</button>
            )}
            {step === 'done' && completion.action?.id === 'refresh_status' && (
              <button className="fr__btn" disabled={busy} onClick={recheckCompletion}>{completion.action.label}</button>
            )}
            {step === 'done' && (
              <button className="fr__btn fr__btn--primary" onClick={() => window.location.reload()}>进入工作台</button>
            )}
          </div>}
        </div>
      </div>
    </div>
  );
}
