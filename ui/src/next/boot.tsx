import { createRoot } from 'react-dom/client';
import { FirstRun } from './FirstRun';
import '../ui/tokens.css';
import './first-run.css';

async function boot() {
  const el = document.getElementById('root');
  if (!el) return;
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
  createRoot(el).render(<FirstRun />);
}

void boot();
