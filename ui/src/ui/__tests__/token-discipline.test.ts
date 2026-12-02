// DESIGN-SPEC-0.10 §3 规则落实：组件 CSS 里出现 token 之外的颜色字面量
// 即失败。豁免：tokens.css 自身（定义处）、透明关键字、currentColor、
// xterm 画布渲染需要的 inherit。
import { readFileSync, readdirSync, statSync } from 'node:fs';
import { join, relative } from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';

const srcRoot = fileURLToPath(new URL('../../', import.meta.url));

function* walk(dir: string): Generator<string> {
  for (const entry of readdirSync(dir)) {
    const p = join(dir, entry);
    if (statSync(p).isDirectory()) {
      if (!entry.startsWith('__') && !WHITELIST_DIRS.has(entry)) yield* walk(p);
    } else if (entry.endsWith('.css')) {
      yield p;
    }
  }
}

// 颜色字面量形态：hex、rgb()/rgba()、hsl()/hsla()、少量命名色。
// 命名色后不许跟连字符/词字符——white-space 这类属性名是误报（STRICT-REVIEW §4.2）。
const COLOR_LITERAL =
  /#[0-9a-fA-F]{3,8}\b|\brgba?\s*\(|\bhsla?\s*\(|\b(white|black|red|green|blue|yellow|orange|gray|grey)\b(?![-\w])/g;

// tokens-modern.css 是待评审的现代化提案层（只新增 token），同属定义处。
const WHITELIST_FILES = new Set(['tokens.css', 'tokens-modern.css']);
// legacy/ 是阶段 0 原样迁移的旧界面，已在替换流程上（DESIGN-SPEC §2 的
// 反模式清单就是它的罪状）——新规只管新组件，扫它是误伤。
const WHITELIST_DIRS = new Set(['legacy']);
// 逐行豁免：在行尾注释里写 token-ok 的，视为有意为之（应极少）。
const WHITELIST_MARK = 'token-ok';

describe('token discipline: no off-token color literals in component css', () => {
  const offenders: string[] = [];
  for (const file of walk(srcRoot)) {
    const base = file.split('/').pop() ?? '';
    if (WHITELIST_FILES.has(base)) continue;
    const lines = readFileSync(file, 'utf8').split('\n');
    lines.forEach((line, i) => {
      if (line.includes(WHITELIST_MARK)) return;
      // 去掉注释内容再匹配，避免注释里的示例误伤
      const code = line.replace(/\/\*.*?\*\//g, '');
      const hits = code.match(COLOR_LITERAL);
      if (hits) {
        offenders.push(`${relative(srcRoot, file)}:${i + 1}: ${hits.join(',')}`);
      }
    });
  }
  it('no component css uses off-token colors', () => {
    expect(offenders, '\n' + offenders.join('\n')).toEqual([]);
  });
});
