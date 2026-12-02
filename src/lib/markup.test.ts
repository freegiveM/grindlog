import { describe, expect, it } from 'vitest';

import { hasMarkup } from './markup';

describe('hasMarkup', () => {
  it('treats ordinary notes as plain text', () => {
    expect(hasMarkup('头插法注意 prev，时间 O(n)')).toBe(false);
    expect(hasMarkup('第一行\n第二行：fork 写时复制')).toBe(false);
  });

  it('detects Markdown syntax', () => {
    for (const s of [
      '**重点**',
      '`prev`',
      '```java\nx\n```',
      '# 标题',
      '- 列表',
      '1. 步骤',
      '[链接](https://x)',
      '> 引用',
    ]) {
      expect(hasMarkup(s)).toBe(true);
    }
  });
});
