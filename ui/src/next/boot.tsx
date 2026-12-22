import { createRoot } from 'react-dom/client';
import { ConfigRepair, FirstRun, OperationReview } from './FirstRun';
import type { StatusResponse } from '../api/types.gen';
import { pendingOperation, readWithTimeout, recentHistory, reviewOperation } from '../api/operations';
import '../ui/tokens.css';
import './first-run.css';

async function boot() {
  const el = document.getElementById('root');
  if (!el) return;
  const root = createRoot(el);
  // Boot probe: if this is not visible in the real WKWebView, the bundle
  // itself is not executing (not a first-run logic problem).
  root.render(<div style={{ padding: 40, color: '#f2f2f4', fontSize: 14 }}>creance booting…</div>);
  try {
    const pending = pendingOperation();
    if (pending) {
      const [summary, recent] = await Promise.all([reviewOperation(pending), recentHistory()]);
      root.render(<OperationReview summary={summary} recent={recent} />);
      return;
    }
    const status = await readWithTimeout<StatusResponse>('/api/status');
    if (status?.config_error) {
      root.render(<ConfigRepair error={status.config_error} />);
      return;
    }
    if (typeof status?.onboarding_complete !== 'boolean') {
      throw new Error('状态响应不完整');
    }
    const ready = status.onboarding_complete;
    if (ready) {
      // The legacy workbench owns the post-onboarding experience; first-run
      // stays reachable until the environment has completed one full up.
      window.location.replace('/');
      return;
    }
    if (!status.first_run) throw new Error('首启状态响应不完整');
    root.render(<FirstRun view={status.first_run} recent={await recentHistory()} />);
  } catch (e) {
    root.render(
      <main style={{ padding: 'var(--sp-8)' }}>
        <p className="fr__error" role="alert">无法读取环境状态。{e instanceof Error ? e.message : ''}</p>
        <button type="button" className="fr__btn" onClick={() => window.location.reload()}>重试</button>
      </main>,
    );
  }
}

void boot();
