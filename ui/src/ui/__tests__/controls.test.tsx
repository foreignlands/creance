import { renderToStaticMarkup } from 'react-dom/server';
import { expect, it } from 'vitest';
import { Button, IconButton, Input } from '../react';

it('keeps a busy button disabled even when the caller passes disabled=false', () => {
  const html = renderToStaticMarkup(<Button busy disabled={false}>保存</Button>);
  expect(html).toContain('disabled=""');
});

it('preserves the component and caller classes on icon buttons and inputs', () => {
  expect(renderToStaticMarkup(<IconButton className="small">保存</IconButton>))
    .toContain('class="c-icon-button small"');
  expect(renderToStaticMarkup(<Input className="wide" large />))
    .toContain('class="c-field__input c-field__input--lg wide"');
});
