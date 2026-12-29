import {readFileSync} from 'node:fs';
import {inflateSync} from 'node:zlib';
import {expect, it, vi, afterEach} from 'vitest';

const source = (file: string) => readFileSync(new URL('../../' + file, import.meta.url),'utf8');
afterEach(() => vi.unstubAllGlobals());

it('ships one external-script shell with independent sessions, no preloaded desktop or duplicate setup', () => {
  const html = source('index.html');
  for (const key of ['apps','desktop','terminal','network','usage','mcp','log']) {
    expect(html).toContain('id="nav-' + key + '"');
    expect(html).toContain('id="' + key + '-page"');
  }
  for (const id of ['component-check','component-update','component-state','component-detail']) {
    expect(html).toContain('id="' + id + '"');
  }
  expect(html).not.toMatch(/\son\w+=|wiz-|<iframe[^>]+src=|height:\d+px/);
  expect(source('next.html')).not.toContain('next shell static ok');
});

it('keeps first run, workbench and viewer on the same live system palette', async () => {
  const pref = Object.assign(new EventTarget(), {matches:false});
  const root = {dataset:{theme:''}};
  vi.stubGlobal('document',{documentElement:root});
  vi.stubGlobal('matchMedia',() => pref);
  await import('../theme');
  expect(root.dataset.theme).toBe('light');
  pref.matches=true;
  pref.dispatchEvent(new Event('change'));
  expect(root.dataset.theme).toBe('dark');
  for (const path of ['main.ts','next/boot.tsx','desktop.ts']) {
    expect(source('src/'+path)).toMatch(/import ['"]\.\.?\/theme['"]/);
  }
});

it('uses the same wordmark and sidebar dimensions for setup and the workbench', () => {
  for (const file of ['src/next/FirstRun.tsx','index.html','src/design-mock/launcher.tsx']) {
    expect(source(file)).toMatch(/class(?:Name)?="wordmark">Creance</);
  }
  const wordmark = source('src/ui/components/base.css').split('.wordmark::before')[1].split('}')[0];
  expect(wordmark).toContain('creance.png');
  expect(wordmark).not.toContain('border-radius');
  expect(source('index.html')).toMatch(/type="search"[^>]*id="app-search"[^>]*aria-label=/);
  expect(source('index.html').indexOf('id="shortcuts"')).toBeLessThan(source('index.html').indexOf('id="guest-components"'));
  for (const page of ['src/next/first-run.css','src/workbench/launcher.css']) {
    expect(source(page)).toContain('var(--rail-width)');
  }
});

it('uses a local full-bleed product icon on all three web surfaces', async () => {
  const {default: config} = await import('../../vite.config');
  expect(config.server?.fs?.allow).toBeUndefined();
  for (const page of ['index.html','next.html','desktop.html']) {
    expect(source(page)).toContain('rel="icon" type="image/png" href="./src/creance.png"');
  }
});

it('ships full square RGBA icon sizes with no white or clear upper-left corner', () => {
  for (const size of [16,32,48,64,96,128,256,512,1024]) {
    const path = size === 96 ? 'src/creance.png' : '../app/icons/' + (size === 1024 ? 'icon' : size) + '.png';
    const png = readFileSync(new URL('../../' + path, import.meta.url));
    expect(png.readUInt32BE(16)).toBe(size);
    expect(png.readUInt32BE(20)).toBe(size);
    expect([...png.subarray(24,29)]).toEqual([8,6,0,0,0]);
    const data = [];
    for (let i = 8; i < png.length; ) {
      const end = i + 8 + png.readUInt32BE(i);
      if (png.toString('ascii', i+4, i+8) === 'IDAT') data.push(png.subarray(i+8, end));
      i = end + 4;
    }
    // The first pixel has no neighbours, regardless of the PNG filter.
    const [,r,g,b,a] = inflateSync(Buffer.concat(data));
    expect(a).toBe(255);
    expect(Math.min(r,g,b)).toBeLessThan(210);
  }
});
