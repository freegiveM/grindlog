import { describe, expect, it } from 'vitest';

import { addDays, diffDays, logicalDay } from './date';

describe('date', () => {
  it('counts time before the cutoff as the previous day', () => {
    expect(logicalDay(new Date(2026, 11, 3, 1, 30))).toBe('2026-12-02');
    expect(logicalDay(new Date(2026, 11, 3, 4, 0))).toBe('2026-12-03');
  });

  it('moves across month and year boundaries', () => {
    expect(addDays('2026-11-30', 1)).toBe('2026-12-01');
    expect(addDays('2026-01-01', -1)).toBe('2025-12-31');
    expect(diffDays('2026-11-29', '2026-12-02')).toBe(-3);
  });
});
