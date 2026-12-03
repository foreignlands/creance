import { createRoot } from 'react-dom/client';
import { FirstRun } from './FirstRun';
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
    const status = await fetch('/api/status')
      .then((r) => r.json())
      .catch(() => ({}));
    const ready = Boolean(status.environment_ready);
    if (ready) {
      // The legacy workbench owns the post-onboarding experience; first-run
      // stays reachable until the environment has completed one full up.
      window.location.replace('/');
      return;
    }
    root.render(<FirstRun initialStep={status.setup_completed ? 'up' : 'welcome'} />);
  } catch (e) {
    root.render(<div style={{ padding: 40, color: '#ff5d5d' }}>boot failed: {String(e)}</div>);
  }
}

void boot();
