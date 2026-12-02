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

  it('keeps one open review per subject and settles it on completion', async () => {
    const repo = createMockRepository(null, () => new Date(2026, 10, 1, 12));
    const t = await repo.tasks.add({ ...lc, day: '2026-11-01', done: true });

    const r = await repo.reviews.schedule(t.id, '2026-11-04');
    expect(r).toMatchObject({ frontendId: '206', doneCount: 1, lastDay: '2026-11-01' });
    expect((await repo.tasks.list('2026-11-01'))[0].reviewDue).toBe('2026-11-04');

    expect((await repo.reviews.schedule(t.id, '2026-11-08')).id).toBe(r.id);
    expect(await repo.reviews.list()).toHaveLength(1);

    const later = await repo.tasks.add({ ...lc, day: '2026-11-08' });
    await repo.tasks.setStatus(later.id, 'done');
    expect(await repo.reviews.list()).toEqual([]);
  });

  it('queues the next review round', async () => {
    const repo = createMockRepository(null, () => new Date(2026, 10, 1, 12));
    const t = await repo.tasks.add({ ...lc, day: '2026-11-01' });
    const r = await repo.reviews.schedule(t.id, '2026-11-02');

    await repo.reviews.complete(r.id, '2026-11-09');
    const [next] = await repo.reviews.list();
    expect(next.dueDay).toBe('2026-11-09');
    await expect(repo.reviews.complete(r.id, null)).rejects.toThrow();

    await repo.reviews.remove(next.id);
    expect(await repo.reviews.list()).toEqual([]);
  });
});
