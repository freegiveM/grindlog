import { describe, expect, it } from 'vitest';

import { highlight, resolveLanguage, toHtml } from './markdown';

describe('markdown', () => {
  it('renders inline formatting and line breaks', () => {
    const html = toHtml('**头插法**注意 `prev`\n第二行');
    expect(html).toContain('<strong>头插法</strong>');
    expect(html).toContain('<code>prev</code>');
    expect(html).toContain('<br>');
  });

  it('highlights fenced code by language and alias', () => {
    const html = toHtml('```java\nListNode prev = null;\nreturn prev;\n```');
    expect(html).toContain('class="hljs language-java"');
    expect(html).toContain('<span class="hljs-');
    expect(resolveLanguage('py')).toBe('python');
    expect(resolveLanguage('C++ solution')).toBe('cpp');
    expect(resolveLanguage('brainfuck')).toBeNull();
  });

  it('escapes code in unknown languages', () => {
    expect(highlight('<a href="x">', 'brainfuck')).toEqual({
      html: '&lt;a href=&quot;x&quot;&gt;',
      language: null,
    });
  });
});
