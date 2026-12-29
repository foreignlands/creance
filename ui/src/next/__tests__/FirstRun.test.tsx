import { readFileSync } from 'node:fs';
import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import { FirstRun } from '../FirstRun';

describe('first-run resume', () => {
  it('provides an expandable local setup guide without a dead button', () => {
    const html = renderToStaticMarkup(
      <FirstRun view={{ resume_step: 'welcome', after_proxy_step: 'setup' }} />,
    );
    expect(html).toContain('<summary>设置遇到问题？查看指南</summary>');
    expect(html).toContain('保留已有磁盘');
    expect(html).not.toContain('<button class="fr__help"');
  });

  it('offers the README and CLI setup prompt before any environment is created', () => {
    const html = renderToStaticMarkup(
      <FirstRun view={{ resume_step: 'welcome', after_proxy_step: 'setup' }} />,
    );
    expect(html).toContain('复制 AI 配置提示词');
    expect(html).toContain('creance agent capabilities');
    const fromRoot = (path: string) => readFileSync(new URL('../../../../' + path, import.meta.url), 'utf8');
    const prompt = fromRoot('ui/src/next/install-prompt.txt').trim();
    expect(fromRoot('README.md')).toContain(prompt);
    expect(html).toContain(prompt);
    expect(prompt).toContain('从源码构建前');
    expect(prompt).toContain('SHA-256');
    expect(prompt).toContain('creance doctor');
    expect(prompt).toContain('agent.md');
    expect(html).toContain('不要索取');
    expect(html).toContain('按需安装');
  });

  it.each(['recovery', 'creating'] as const)('offers only a manual status refresh for %s', (step) => {
    const html = renderToStaticMarkup(
      <FirstRun view={{ resume_step: step, after_proxy_step: step }} />,
    );
    expect(html.match(/<button\b/g)).toHaveLength(1);
    expect(html).toContain('>重新检查</button>');
    expect(html).not.toContain('<input');
    expect(html).not.toContain('fr__step--done');
    if (step === 'recovery') {
      expect(html).toContain('保留');
      expect(html).toContain('备份');
      expect(html).toContain('不要删除');
    } else {
      expect(html).toContain('正在创建环境');
      expect(html).toContain('等待');
    }
  });

  it('keeps initial setup available on a fresh profile', () => {
    const html = renderToStaticMarkup(
      <FirstRun view={{ resume_step: 'welcome', after_proxy_step: 'setup' }} />,
    );
    expect(html).toContain('>开始设置</button>');
    expect(html).not.toContain('>重新检查</button>');
  });
});
