import { describe, expect, it } from 'vitest';
import { filterPalette, type PaletteGroup } from '../react/shell';

const groups: PaletteGroup[] = [
  { label: '动作', items: [{ id: 'a', label: '切换出口节点' }, { id: 'b', label: '打开终端' }] },
  { label: '节点', items: [{ id: 'c', label: '美国-洛杉矶 01', keywords: ['出口'] }] },
  { label: '设置', items: [{ id: 'd', label: 'Settings › Network' }] },
];

describe('filterPalette', () => {
  it('empty query keeps everything', () => {
    expect(filterPalette(groups, '  ').flatMap((g) => g.items.map((i) => i.id))).toEqual(['a', 'b', 'c', 'd']);
  });
  it('matches labels and keywords, drops empty groups', () => {
    const r = filterPalette(groups, '出口');
    expect(r.map((g) => g.label)).toEqual(['动作', '节点']);
    expect(r.flatMap((g) => g.items.map((i) => i.id))).toEqual(['a', 'c']);
  });
  it('is case-insensitive', () => {
    expect(filterPalette(groups, 'network').flatMap((g) => g.items.map((i) => i.id))).toEqual(['d']);
  });
  it('no match yields no groups', () => {
    expect(filterPalette(groups, 'zzz')).toEqual([]);
  });
});
