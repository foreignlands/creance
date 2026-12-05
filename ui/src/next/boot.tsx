import { createRoot } from 'react-dom/client';
import { ConfigRepair, FirstRun } from './FirstRun';
import type { StatusResponse } from '../api/types.gen';
import { apiGet } from '../api/client';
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
    const status = await apiGet<StatusResponse>('/api/status').catch(() => ({}) as Partial<StatusResponse>);
    if (status.config_error) {
      root.render(<ConfigRepair error={status.config_error} />);
      return;
    }
    const ready = Boolean(status.onboarding_complete);
    if (ready) {
      // The legacy workbench owns the post-onboarding experience; first-run
      // stays reachable until the environment has completed one full up.
      window.location.replace('/');
      return;
    }
    const resumeStep = status.setup_completed
      ? (status.selected ? 'up' : 'proxy')
      : (status.selected ? 'setup' : 'welcome');
    root.render(<FirstRun initialStep={resumeStep} />);
  } catch (e) {
    root.render(<div style={{ padding: 40, color: '#ff5d5d' }}>boot failed: {String(e)}</div>);
  }
}

void boot();
