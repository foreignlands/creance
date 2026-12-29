import './ui/tokens.css';
// Each entry point (including the same-origin viewer) observes the system.
// Nothing is persisted in a profile or bound to a short-lived HTTP port.
const scheme = matchMedia('(prefers-color-scheme: dark)');
function syncPalette() {
  document.documentElement.dataset.theme = scheme.matches ? 'dark' : 'light';
}
syncPalette();
scheme.addEventListener('change', syncPalette);
