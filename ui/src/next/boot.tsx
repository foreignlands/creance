import '../theme';
import { createRoot } from 'react-dom/client';
import { ConfigRepair, FirstRun, onboardingComplete, OperationReview } from './FirstRun';
import type { StatusResponse } from '../api/types.gen';
import { pendingOperation, readWithTimeout, recentHistory, reviewOperation } from '../api/operations';
import '../ui/components/base.css';
import './first-run.css';

async function boot() {
  const el = document.getElementById('root');
  if (!el) return;
  const root = createRoot(el);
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
    if (onboardingComplete(status)) {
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
