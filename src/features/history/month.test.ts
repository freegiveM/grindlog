import { describe, expect, it } from 'vitest';

import { level, monthCells, monthLabel, shiftMonth } from './month';

describe('month helpers', () => {
  it('pads a month to whole Monday-first weeks', () => {
    // 2026-12-01 is a Tuesday.
    const cells = monthCells('2026-12');
    expect(cells[0]).toBeNull();
    expect(cells[1]).toBe('2026-12-01');
    expect(cells.length % 7).toBe(0);
    expect(cells.filter(Boolean)).toHaveLength(31);
  });

  it('shifts across years', () => {
    expect(shiftMonth('2026-12', 1)).toBe('2027-01');
    expect(shiftMonth('2026-01', -1)).toBe('2025-12');
    expect(monthLabel('2026-03')).toBe('2026年3月');
  });

  it('buckets activity', () => {
    expect([0, 1, 3, 9].map(level)).toEqual([0, 1, 2, 3]);
  });
});
