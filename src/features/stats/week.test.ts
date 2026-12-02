import { describe, expect, it } from 'vitest';

import { weekOf } from './week';

describe('weekOf', () => {
  it('spans Monday to Sunday', () => {
    expect(weekOf('2026-12-02')).toEqual({ start: '2026-11-30', end: '2026-12-06' });
    expect(weekOf('2026-11-30')).toEqual({ start: '2026-11-30', end: '2026-12-06' });
    expect(weekOf('2026-12-06')).toEqual({ start: '2026-11-30', end: '2026-12-06' });
  });
});
