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
    const configured = Boolean(status.applied || status.sources > 0 || status.timezone);
    if (configured) {
      // The legacy workbench still owns the configured experience; the next
      // shell only owns first-run until the D3 direction is approved (D4).
      window.location.replace('/');
      return;
    }
    root.render(<FirstRun />);
  } catch (e) {
    root.render(<div style={{ padding: 40, color: '#ff5d5d' }}>boot failed: {String(e)}</div>);
  }
}

void boot();
