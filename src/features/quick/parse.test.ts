import { describe, expect, it } from 'vitest';

import { parseQuickEntry } from './parse';

describe('parseQuickEntry', () => {
  it('parses a LeetCode line with flags and a free-text note', () => {
    const r = parseQuickEntry('206 二刷 15min 独立 头插法注意 prev');
    expect(r).toEqual({
      ok: true,
      entry: {
        kind: 'lc',
        frontendId: '206',
        title: '',
        difficulty: null,
        note: '头插法注意 prev',
        mode: 'review',
        done: true,
        durationMin: 15,
        independent: true,
      },
    });
    expect(parseQuickEntry('lcr 140 计划')).toMatchObject({
      entry: { frontendId: 'LCR 140', done: false, mode: 'learn' },
    });
  });

  it('parses a bagu line with point and note after the colon', () => {
    expect(parseQuickEntry('Redis 持久化 RDB 与 AOF 复习：fork 写时复制')).toMatchObject({
      ok: true,
      entry: {
        kind: 'bagu',
        category: 'Redis',
        subject: '持久化',
        point: 'RDB 与 AOF',
        note: 'fork 写时复制',
        mode: 'review',
      },
    });
    expect(parseQuickEntry('Redis')).toMatchObject({ ok: false });
  });
});
