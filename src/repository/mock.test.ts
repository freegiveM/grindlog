import { describe, expect, it } from 'vitest';

import { createMockRepository } from './mock';

describe('MockRepository', () => {
  const lc = { kind: 'lc', frontendId: '206', title: '反转链表' } as const;

  it('mirrors backend task semantics', async () => {
    const repo = createMockRepository(null, () => new Date(2026, 11, 2, 12));

    const first = await repo.tasks.add({ ...lc, day: '2026-12-01' });
    expect(first).toMatchObject({ source: 'backfill', status: 'planned', attemptNo: 1 });

    const second = await repo.tasks.add({ ...lc, day: '2026-12-02', done: true });
    expect(second).toMatchObject({ source: 'planned', status: 'done', attemptNo: 2 });
    expect(second.completedAt).not.toBeNull();

    await repo.tasks.remove(first.id);
    expect(await repo.tasks.list('2026-12-01')).toEqual([]);
  });

  it('rejects invalid input', async () => {
    const repo = createMockRepository(null);
    await expect(repo.tasks.add({ ...lc, frontendId: ' ', day: '2026-12-02' })).rejects.toThrow();
    await expect(repo.tasks.add({ ...lc, day: '2026/12/02' })).rejects.toThrow();
  });
});
