import { describe, expect, it } from 'vitest';

import type { Review } from '../../repository';
import { dueInfo, groupReviews, reviewTask, suggestedInterval } from './schedule';

const review = (over: Partial<Review>): Review => ({
  id: 1,
  kind: 'lc',
  frontendId: '206',
  title: '反转链表',
  difficulty: 'easy',
  category: null,
  subject: null,
  point: null,
  dueDay: '2026-12-02',
  doneAt: null,
  createdFromTaskId: 1,
  lastDay: null,
  doneCount: 0,
  lastNote: '',
  ...over,
});

describe('review scheduling', () => {
  it('suggests longer gaps as a subject is repeated', () => {
    expect([0, 1, 2, 3, 4, 9].map(suggestedInterval)).toEqual([1, 1, 3, 7, 15, 30]);
  });

  it('labels due days relative to today', () => {
    expect(dueInfo('2026-11-30', '2026-12-02')).toEqual({ label: '逾期 2 天', tone: 'overdue' });
    expect(dueInfo('2026-12-02', '2026-12-02').label).toBe('今天');
    expect(dueInfo('2026-12-03', '2026-12-02').label).toBe('明天');
    expect(dueInfo('2026-12-15', '2026-12-02').label).toBe('12/15');
  });

  it('groups reviews and builds review tasks', () => {
    const g = groupReviews(
      [
        review({ id: 1, dueDay: '2026-12-01' }),
        review({ id: 2 }),
        review({ id: 3, dueDay: '2026-12-09' }),
      ],
      '2026-12-02',
    );
    expect([g.overdue, g.today, g.later].map((l) => l.map((r) => r.id))).toEqual([[1], [2], [3]]);

    expect(reviewTask(review({}), '2026-12-02')).toEqual({
      kind: 'lc',
      day: '2026-12-02',
      mode: 'review',
      frontendId: '206',
      title: '反转链表',
    });
    const bagu = review({
      kind: 'bagu',
      frontendId: null,
      title: null,
      category: 'Redis',
      subject: '持久化',
      point: 'RDB',
    });
    expect(reviewTask(bagu, '2026-12-02')).toMatchObject({
      kind: 'bagu',
      category: 'Redis',
      point: 'RDB',
    });
  });
});
