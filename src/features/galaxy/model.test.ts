import { describe, expect, it } from 'vitest';

import { buildModel, fitScale, R_MAX, R_MIN, radius } from './model';

const node = (key: string, score: number) => ({
  key,
  label: key,
  group: 'Java',
  score,
  count: 1,
  lastDay: null,
});

describe('galaxy model', () => {
  it('scales the radius by the square root of the score', () => {
    expect(radius(0, 10)).toBe(R_MIN);
    expect(radius(5, 0)).toBe(R_MIN);
    expect(radius(10, 10)).toBe(R_MAX);
    expect(radius(2.5, 10)).toBeCloseTo(R_MIN + (R_MAX - R_MIN) * 0.5);
  });

  it('keys nodes by dimension, largest first', () => {
    const m = buildModel([
      { dim: 'bagu_subject', node: node('Java/AQS', 1) },
      { dim: 'lc_pattern', node: node('动态规划', 4) },
    ]);
    expect(m.map((n) => n.id)).toEqual(['lc_pattern:动态规划', 'bagu_subject:Java/AQS']);
    expect(m[0].r).toBe(R_MAX);
    expect(buildModel([])).toEqual([]);
  });

  it('shrinks crowded skies within a floor', () => {
    const size = { width: 800, height: 600 };
    expect(fitScale([{ r: 20 }], size)).toBe(1);
    const crowded = Array.from({ length: 60 }, () => ({ r: 40 }));
    const s = fitScale(crowded, size);
    expect(s).toBeLessThan(1);
    expect(s).toBeGreaterThanOrEqual(0.4);
    expect(fitScale(crowded, { width: 0, height: 0 })).toBe(1);
  });
});
