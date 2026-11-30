import { createRoot } from 'react-dom/client';
import { StatusBar } from './StatusBar';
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
  createRoot(el).render(configured ? <StatusBar /> : <FirstRun />);
}

void boot();
