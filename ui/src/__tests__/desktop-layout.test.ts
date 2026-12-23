import { readFileSync } from 'node:fs';
import { expect, it } from 'vitest';

// D7: noVNC sizes its screen to 100% of its host. An unsized host collapses
// the canvas even after a successful connection. Check the production entry.
it('reserves the viewport below the desktop status row for noVNC', () => {
  const read = (path: string) => readFileSync(new URL(path, import.meta.url), 'utf8');
  expect(read('../desktop.ts')).toMatch(/import\s+['"]\.\/desktop\.css['"]/);
  const html = read('../../desktop.html');
  const css = read('../desktop.css').replace(/\/\*[\s\S]*?\*\//g, '');
  function rule(id: string) {
    expect(html).toContain(`id="${id}"`);
    return new RegExp(`#${id}\\s*\\{([^}]*)\\}`).exec(css)?.[1] ?? '';
  }
  const root = rule('desktop-root');
  expect(root).toMatch(/height:\s*100d?vh/);
  expect(root).toMatch(/display:\s*flex/);
  expect(root).toMatch(/flex-direction:\s*column/);
  expect(rule('desktop-status')).toMatch(/height:\s*var\(--h-row\)/);
  const screen = rule('desktop-screen');
  expect(screen).toMatch(/flex:\s*1\b/);
  expect(screen).toMatch(/min-height:\s*0/);
  expect(screen).toMatch(/overflow:\s*hidden/);
});
