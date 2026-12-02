import { describe, expect, it } from 'vitest';

import { heat, monthLabels, yearWeeks } from './year';

describe('year layout', () => {
  it('lays out a year in Monday-first weeks', () => {
    // 2026-01-01 is a Thursday.
    const weeks = yearWeeks(2026);
    expect(weeks[0]).toEqual([
      null,
      null,
      null,
      '2026-01-01',
      '2026-01-02',
      '2026-01-03',
      '2026-01-04',
    ]);
    expect(weeks.every((w) => w.length === 7)).toBe(true);
    expect(weeks.flat().filter(Boolean)).toHaveLength(365);
    expect(weeks[weeks.length - 1]?.includes('2026-12-31')).toBe(true);
    expect(yearWeeks(2024).flat().filter(Boolean)).toHaveLength(366);
  });

  it('labels the week holding each month start', () => {
    const labels = monthLabels(yearWeeks(2026));
    expect(labels[0]).toBe('1月');
    expect(labels.filter(Boolean)).toHaveLength(12);
  });

  it('buckets activity', () => {
    expect([0, 1, 2, 4, 9].map(heat)).toEqual([0, 1, 2, 3, 4]);
  });
});
