import { describe, expect, it } from 'vitest';
import { agentRows, launcherTiles } from '../launcher';

const app = {
  id: 'claude-desktop', name: 'Claude Desktop', kind: 'desktop',
  installable: true, updatable: false, note: 'signature',
};
const shell = { ...app, id: 'terminal', kind: 'cli', name: 'shell', installable:false };
const clean = (s: string) => s.replace(/</g, '&lt;').replace(/"/g, '&quot;');

describe('launcher markup', () => {
  it('keeps short descriptions inline and folds only the second line, without raw markup', () => {
    const short = agentRows([{...app, updatable:true}],clean);
    expect(short).toContain('id="run-claude-desktop"');
    expect(short).toContain('id="source-claude-desktop"');
    expect(short).toContain('id="result-claude-desktop"');
    expect(short).toMatch(/id="update-claude-desktop"[^>]*hidden/);
    expect(short).toContain('<small>signature</small>');
    expect(short).not.toContain('<details>');
    const detail = agentRows([{...app,note:'source <b>\nverify <script>'}],clean);
    expect(detail).toContain('<summary>source &lt;b></summary>');
    expect(detail).toContain('verify &lt;script>');
    expect(detail).not.toContain('安装与使用说明');
  });
  it('allows only bundled artwork, escapes all provider text and hides unavailable entries', () => {
    const odd = {...app,id:'"><svg',name:'<script>',note:'<iframe>'};
    const list = agentRows([app,odd,shell],clean);
    expect(list.match(/<img /g)).toHaveLength(1);
    expect(list).toContain('&lt;iframe>');
    expect(list).toContain('&lt;script>');
    expect(list).not.toMatch(/<iframe|<script|shell/);
    const picks = launcherTiles([app,odd,shell],['terminal','stale',odd.id],clean);
    expect(picks).not.toContain('<img ');
    expect(picks).not.toMatch(/<script|shell|stale|claude-desktop/);
  });

  it('uses packaged native art on both surfaces, never a URL or markup from the agent', () => {
    const ids = ['claude-desktop','chatgpt','opencode-desktop','antigravity','browser',
      'claude-code','codex','opencode','gemini-cli','aider','goose','kiro','copilot'];
    for (const id of ids) {
      const item = {...app, id, icon:'https://example.invalid/a.svg'};
      const row = agentRows([item], clean);
      const tile = launcherTiles([item], [id], clean);
      const image = row.match(/<img [^>]*src="([^"]+)"[^>]*>/);
      expect(image, id).toBeTruthy();
      expect(image![0]).toMatch(/class="app-mark(?: (?:plated|square))?"/);
      expect(image![0]).toContain('alt=""');
      expect(image![1]).not.toMatch(/^(?:[a-z]+:|\/\/)/i);
      expect(tile).toContain(image![0]);
      expect(row + tile).not.toMatch(/example\.invalid|<svg|onerror/);
    }
    for (const id of ['constructor','__proto__','toString','https://example.invalid/app']) {
      expect(agentRows([{...app,id}],clean)).not.toContain('<img ');
    }
  });

  it('distinguishes fresh suggestions from actual session history', () => {
    expect(launcherTiles([shell],[],clean)).toBe('');
    expect(launcherTiles([app,shell],[],clean)).toContain('快速启动');
    expect(launcherTiles([app,shell],['terminal'],clean)).not.toContain('最近使用');
    expect(launcherTiles([app,shell],[app.id],clean)).toContain('最近使用');
  });
});
