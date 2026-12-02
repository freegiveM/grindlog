import { describe, expect, it } from 'vitest';

import { parseImport } from './parseImport';

const ids = (text: string) => {
  const r = parseImport(text);
  return r.ok ? r.items.map((i) => i.frontendId) : r.error;
};

describe('parseImport', () => {
  it('reads one problem per line, id rows and comments', () => {
    const r = parseImport(
      '206. 反转链表\n146 LRU 缓存\n\n# 链表专题\n1, 2，3\nlcr 001 两数相除\n206',
    );
    expect(r.ok && r.items).toEqual([
      { frontendId: '206', title: '反转链表' },
      { frontendId: '146', title: 'LRU 缓存' },
      { frontendId: '1' },
      { frontendId: '2' },
      { frontendId: '3' },
      { frontendId: 'LCR 001', title: '两数相除' },
    ]);
  });

  it('reads JSON arrays and wrapped items', () => {
    expect(ids('[1, "2", {"frontendId": "206"}, {"questionFrontendId": 146}]')).toEqual([
      '1',
      '2',
      '206',
      '146',
    ]);
    const r = parseImport('{"items": [{"id": 42, "title": "接雨水", "difficulty": "Hard"}]}');
    expect(r.ok && r.items).toEqual([{ frontendId: '42', title: '接雨水', difficulty: 'hard' }]);
  });

  it('reports unreadable input', () => {
    expect(ids('')).toBe('请粘贴题目列表');
    expect(ids('206\n反转链表')).toBe('第 2 行无法识别：反转链表');
    expect(ids('[{"title": "x"}]')).toBe('第 1 项缺少题号');
    expect(ids('[1,')).toBe('JSON 格式不正确');
  });
});
