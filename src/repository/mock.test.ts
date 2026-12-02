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

  it('seeds Hot 100 once and tracks list progress', async () => {
    const repo = createMockRepository(null, () => new Date(2026, 11, 2, 12));
    const [hot] = await repo.lists.list();
    expect(hot).toMatchObject({ name: '力扣热题 100', done: 0 });
    expect(hot.total).toBeGreaterThan(50);

    await repo.tasks.add({ kind: 'lc', frontendId: '206', day: '2026-12-02', done: true });
    await repo.tasks.add({ kind: 'lc', frontendId: '146', day: '2026-12-02' });
    expect((await repo.lists.list())[0].done).toBe(1);
    const items = await repo.lists.items(hot.id);
    expect(items.find((i) => i.frontendId === '206')).toMatchObject({
      doneCount: 1,
      planned: false,
    });
    expect(items.find((i) => i.frontendId === '146')?.planned).toBe(true);

    await expect(
      repo.lists.create({ name: 'x', items: [{ frontendId: '99999' }] }),
    ).rejects.toThrow();
    const own = await repo.lists.create({
      name: '自选',
      items: [
        { frontendId: '206' },
        { frontendId: '206' },
        { frontendId: '99999', title: '自定义' },
      ],
    });
    expect(own.total).toBe(2);
    await expect(
      repo.lists.create({ name: '自选', items: [{ frontendId: '1' }] }),
    ).rejects.toThrow();

    await repo.lists.remove(hot.id);
    expect((await repo.lists.list()).map((l) => l.name)).toEqual(['自选']);
  });

  it('validates settings and applies the day cutoff', async () => {
    const repo = createMockRepository(null, () => new Date(2026, 11, 3, 4, 30));
    expect(await repo.today()).toBe('2026-12-03');

    await expect(
      repo.settings.update({ dayCutoff: '25:00', closeToTray: false }),
    ).rejects.toThrow();
    expect((await repo.settings.get()).closeToTray).toBe(true);
    await expect(repo.settings.update({ backupKeep: 0 })).rejects.toThrow();

    const s = await repo.settings.update({ dayCutoff: '5:00', quickShortcut: ' Ctrl+Alt+K ' });
    expect(s).toMatchObject({ dayCutoff: '05:00', quickShortcut: 'Ctrl+Alt+K' });
    expect(await repo.today()).toBe('2026-12-02');
    await expect(repo.data.exportTo('x.json')).rejects.toThrow();
  });

  it('computes streaks and distributions', async () => {
    const repo = createMockRepository(null, () => new Date(2026, 10, 6, 12));
    for (const [day, frontendId] of [
      ['2026-11-01', '206'],
      ['2026-11-02', '146'],
      ['2026-11-03', '1'],
      ['2026-11-05', '206'],
    ]) {
      await repo.tasks.add({ kind: 'lc', frontendId, day, done: true });
    }
    await repo.tasks.add({ kind: 'lc', frontendId: '42', day: '2026-11-06' });

    const s = await repo.stats.overview();
    expect(s).toMatchObject({ currentStreak: 1, bestStreak: 3, activeDays: 4, problemsSolved: 3 });
    expect(s.byDifficulty).toEqual([
      { key: 'easy', count: 2 },
      { key: 'medium', count: 1 },
    ]);
    expect(s.byTag.find((c) => c.key === 'linked-list')?.count).toBe(2);
    expect(s.weekly[s.weekly.length - 1]?.weekStart).toBe('2026-11-02');
    expect(s.weekly.reduce((n, w) => n + w.lc, 0)).toBe(4);
    expect(await repo.stats.year(2026)).toHaveLength(5);
    await expect(repo.settings.update({ theme: 'neon' as never })).rejects.toThrow();
  });

  it('stores reminder settings', async () => {
    const repo = createMockRepository(null);
    expect(await repo.settings.get()).toMatchObject({
      reminderEnabled: false,
      reminderTime: '21:30',
    });
    await expect(repo.settings.update({ reminderTime: '9pm' })).rejects.toThrow();
    const s = await repo.settings.update({ reminderEnabled: true, reminderTime: '9:05' });
    expect(s).toMatchObject({ reminderEnabled: true, reminderTime: '09:05' });
    await expect(repo.settings.testReminder()).rejects.toThrow();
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
