// DESIGN-SPEC-0.10 §3.3.1 — 对比度单测。解析 tokens.css，按 WCAG 2.x 公式
// 对指定组合断言门槛，两套主题各跑一遍；每套视觉皮肤（data-skin）再把同一套
// 门槛对深浅两主题各跑一遍。数值不达标就调 token，不许放宽门槛。
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';

const css = readFileSync(
  fileURLToPath(new URL('../tokens.css', import.meta.url)),
  'utf8',
);

/** 提取某个作用域块（:root / :root[data-theme="x"]）内的变量表。 */
function scopeVars(scopeSelector: string): Map<string, string> {
  const escaped = scopeSelector.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  const re = new RegExp(escaped + '\\s*\\{([^}]*)\\}', 'g');
  const vars = new Map<string, string>();
  let m: RegExpExecArray | null;
  while ((m = re.exec(css)) !== null) {
    for (const line of m[1].split(';')) {
      const kv = line.match(/(--[\w-]+)\s*:\s*(.+)/);
      if (kv) vars.set(kv[1].trim(), kv[2].trim());
    }
  }
  return vars;
}

/** 皮肤的覆盖块：:root[data-skin="x"] 与带主题限定的 :root[data-skin="x"][data-theme="y"]。
 *  深色的覆盖写成逗号合并的多选择器块，按其中带限定的那一段匹配。 */
function skinVars(skin: string, theme: string): Map<string, string> {
  const vars = new Map<string, string>();
  const re = /:root\[data-skin=['"]([\w-]+)['"]\](\[data-theme=['"](dark|light)['"]\])?\s*\{([^}]*)\}/g;
  let m: RegExpExecArray | null;
  while ((m = re.exec(css)) !== null) {
    if (m[1] !== skin) continue;
    // 不带主题限定的块对两套主题都生效；带限定的只对那一套生效。
    if (m[2] && m[3] !== theme) continue;
    for (const line of m[4].split(';')) {
      const kv = line.match(/(--[\w-]+)\s*:\s*(.+)/);
      if (kv) vars.set(kv[1].trim(), kv[2].trim());
    }
  }
  return vars;
}

/** 皮肤没覆盖的 token 沿用基础主题。 */
function effectiveVars(skin: string, theme: 'dark' | 'light'): Map<string, string> {
  const base = scopeVars(theme === 'dark' ? ':root, :root[data-theme="dark"]' : ':root[data-theme="light"]');
  return new Map([...base, ...skinVars(skin, theme)]);
}

/** 解析 #rgb/#rrggbb 为 0-1 通道。 */
function hexChannels(hex: string): [number, number, number] {
  const h = hex.replace('#', '');
  const full = h.length === 3 ? h.split('').map((c) => c + c).join('') : h;
  return [0, 2, 4].map((i) => parseInt(full.slice(i, i + 2), 16) / 255) as [
    number,
    number,
    number,
  ];
}

function luminance(hex: string): number {
  const lin = hexChannels(hex).map((c) =>
    c <= 0.03928 ? c / 12.92 : Math.pow((c + 0.055) / 1.055, 2.4),
  );
  return 0.2126 * lin[0] + 0.7152 * lin[1] + 0.0722 * lin[2];
}

function contrast(fg: string, bg: string): number {
  const [l1, l2] = [luminance(fg), luminance(bg)];
  return (Math.max(l1, l2) + 0.05) / (Math.min(l1, l2) + 0.05);
}

/** 变量必须是纯色 hex（rgba 表面不参与文字对比组合）。 */
function solid(vars: Map<string, string>, name: string): string {
  const v = vars.get(name);
  if (!v) throw new Error(`missing token ${name}`);
  if (!v.startsWith('#')) throw new Error(`${name} is not a solid hex: ${v}`);
  return v;
}

/** Parse rgba()/rgb() channels (0-1) and alpha. */
function rgbaChannels(v: string): [number, number, number, number] {
  const m = v.match(/rgba?\(([^)]+)\)/);
  if (!m) throw new Error(`not a rgba(): ${v}`);
  const parts = m[1].split(',').map((x) => Number(x.trim()));
  return [parts[0] / 255, parts[1] / 255, parts[2] / 255, parts[3] ?? 1];
}

/** Blend a translucent token over an opaque surface, returning hex. */
function blend(fg: string, bg: string): string {
  if (fg.startsWith('#')) return fg;
  const [r, g, b, a] = rgbaChannels(fg);
  const [br, bgc, bb] = hexChannels(bg);
  const c = [r * a + br * (1 - a), g * a + bgc * (1 - a), b * a + bb * (1 - a)];
  return '#' + c.map((x) => Math.round(x * 255).toString(16).padStart(2, '0')).join('');
}

const SURFACES = ['--bg-panel', '--bg-sidebar', '--bg-bar'] as const;

const themes: Array<[string, string]> = [
  ['dark', ':root, :root[data-theme="dark"]'],
  ['light', ':root[data-theme="light"]'],
];

// tokens.css 里声明过的皮肤；新增皮肤要登记在这里才会被检查。
const SKINS = ['mac', 'soft'] as const;

describe.each(themes)('workbench palette %s', (_,selector) => {
  const vars = scopeVars(selector);
  it('uses warm reading surfaces, with legible shortcut labels and navigation', () => {
    for (const s of SURFACES) {
      const [r, , b] = hexChannels(solid(vars,s));
      expect(r).toBeGreaterThan(b);
    }
    for (const s of ['--bg-sidebar', '--bg-panel']) {
      const selected = blend(vars.get('--bg-selected')!, solid(vars,s));
      expect(contrast(solid(vars,'--accent-text'),selected)).toBeGreaterThanOrEqual(4.5);
    }
  });
});

const cases: Array<[string, Map<string, string>]> = [
  ...themes.map(([name, selector]) => [`theme ${name}`, scopeVars(selector)] as [string, Map<string, string>]),
  ...SKINS.flatMap((skin) =>
    (['dark', 'light'] as const).map(
      (theme) => [`skin ${skin} / theme ${theme}`, effectiveVars(skin, theme)] as [string, Map<string, string>],
    ),
  ),
];

describe.each(cases)('contrast %s', (_name, vars) => {
  // 多选择器作用域（深色定义在 `:root, :root[data-theme="dark"]` 合并块）：
  // 逐段匹配过于脆弱，改为按主题切分整个文件再提取。
  it('theme block parses with all required tokens', () => {
    for (const t of ['--text', '--text-2', '--text-3', '--bg-panel', '--accent', '--on-accent', '--accent-text', '--danger-fill', '--ok', '--warn', '--bad'])
      expect(vars.has(t), `missing ${t}`).toBe(true);
  });

  it('--text on reading surfaces >= 7:1', () => {
    for (const s of SURFACES)
      expect(contrast(solid(vars, '--text'), solid(vars, s)), `--text on ${s}`).toBeGreaterThanOrEqual(7);
  });

  it('--text-2 on reading surfaces >= 4.5:1', () => {
    for (const s of SURFACES)
      expect(contrast(solid(vars, '--text-2'), solid(vars, s)), `--text-2 on ${s}`).toBeGreaterThanOrEqual(4.5);
  });

  // 现代化外壳里侧栏、活动栏、状态栏直接落在窗口材质（--bg-window）上。
  it('chrome text on --bg-window: --text-2 >= 4.5:1, --text-3 >= 3:1', () => {
    expect(contrast(solid(vars, '--text-2'), solid(vars, '--bg-window')), '--text-2 on window').toBeGreaterThanOrEqual(4.5);
    expect(contrast(solid(vars, '--text-3'), solid(vars, '--bg-window')), '--text-3 on window').toBeGreaterThanOrEqual(3);
  });

  it('--text-3 on panel >= 3:1', () => {
    expect(contrast(solid(vars, '--text-3'), solid(vars, '--bg-panel'))).toBeGreaterThanOrEqual(3);
  });

  it('--on-accent on --accent >= 4.5:1', () => {
    expect(contrast(solid(vars, '--on-accent'), solid(vars, '--accent'))).toBeGreaterThanOrEqual(4.5);
  });

  it('--accent-text on panel >= 4.5:1', () => {
    expect(contrast(solid(vars, '--accent-text'), solid(vars, '--bg-panel'))).toBeGreaterThanOrEqual(4.5);
  });

  it('status text colors on panel >= 4.5:1', () => {
    for (const c of ['--ok', '--warn', '--bad'] as const)
      expect(contrast(solid(vars, c), solid(vars, '--bg-panel')), `${c} on panel`).toBeGreaterThanOrEqual(4.5);
  });

  // Component-level combinations (DESIGN-SPEC §3.3.1): token-vs-token can be
  // green while the actual painted pair fails. These are the pairs the UI
  // really paints.
  it('danger button: white on --danger-fill >= 4.5:1', () => {
    expect(contrast(solid(vars, '--on-accent'), solid(vars, '--danger-fill'))).toBeGreaterThanOrEqual(4.5);
  });

  it('selected row: --text on --bg-selected over panel >= 4.5:1', () => {
    const bg = blend(vars.get('--bg-selected')!, solid(vars, '--bg-panel'));
    expect(contrast(solid(vars, '--text'), bg)).toBeGreaterThanOrEqual(4.5);
  });

  it('status text on its translucent background over panel >= 4.5:1', () => {
    for (const [fg, bg] of [['--ok', '--ok-bg'], ['--warn', '--warn-bg'], ['--bad', '--bad-bg']] as const) {
      const surface = blend(vars.get(bg)!, solid(vars, '--bg-panel'));
      expect(contrast(solid(vars, fg), surface), `${fg} on ${bg}`).toBeGreaterThanOrEqual(4.5);
    }
  });

  it('--accent-text on sidebar and --text-2 on elevated >= 4.5:1', () => {
    expect(contrast(solid(vars, '--accent-text'), solid(vars, '--bg-sidebar'))).toBeGreaterThanOrEqual(4.5);
    expect(contrast(solid(vars, '--text-2'), solid(vars, '--bg-elevated'))).toBeGreaterThanOrEqual(4.5);
  });
});
