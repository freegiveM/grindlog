import { describe, expect, it } from 'vitest';
import { libraryStatistics } from './statistics';
import { nextProgress, type Pack, type Progress, type StudySnapshot } from './model';

const pack = (id: string): Pack => ({
  id,
  title: id,
  description: '',
  format: 'grindlog-knowledge-pack',
  version: 1,
  cards: [
    { id: 'one', category: 'Java', kind: 'knowledge', question: 'Q', answer: 'A', sources: [] },
    { id: 'two', category: 'Redis', kind: 'scenario', question: 'Q', answer: 'A', sources: [] },
    { id: 'three', category: 'Redis', kind: 'project', question: 'Q', answer: 'A', sources: [] },
  ],
});

describe('knowledge library statistics', () => {
  it('keeps pack-local ids separate, counts due boundaries, and ignores orphaned progress', () => {
    const now = 1700000000000;
    const learned = nextProgress('a/one', undefined, 'good', now);
    const reviewed: Progress = {
      ...nextProgress('a/two', learned, 'again', now - 60000),
      id: 'a/two',
    };
    expect(reviewed.dueAt).toBe(now);
    const snapshot: StudySnapshot = {
      packs: [pack('a'), pack('b')],
      progress: [learned, reviewed, { ...learned, id: 'removed/one', reviews: 100 }],
    };
    const s = libraryStatistics(snapshot, '', now);
    expect(s.totalPacks).toBe(2);
    expect(s.summary).toMatchObject({
      total: 6,
      learned: 2,
      unseen: 4,
      due: 1,
      waiting: 1,
      reviewed: 1,
      answers: 3,
      reviewAnswers: 1,
      coverage: 33,
    });
    expect(s.summary.kinds).toEqual({ knowledge: 2, scenario: 2, project: 2, interview: 0 });
    expect(s.categories.find((c) => c.category === 'Redis')).toMatchObject({
      total: 4,
      learned: 1,
      unseen: 3,
      due: 1,
      coverage: 25,
    });
    expect(libraryStatistics(snapshot, 'b', now).summary).toMatchObject({
      total: 3,
      learned: 0,
      due: 0,
      answers: 0,
    });
    expect(libraryStatistics(snapshot, 'a', now).summary).toMatchObject({
      total: 3,
      learned: 2,
      coverage: 67,
    });
    expect(libraryStatistics(snapshot, 'missing', now).selectedPackId).toBe('');
  });

  it('handles empty libraries and zero-attempt imported progress without claiming mastery', () => {
    const empty = libraryStatistics({ packs: [], progress: [] }, '', 0);
    expect(empty.summary).toMatchObject({
      total: 0,
      coverage: 0,
      learned: 0,
      lastReviewedAt: null,
      nextDueAt: null,
    });
    const p = { ...nextProgress('a/one', undefined, 'good', 1000), reviews: 0, streak: 0 };
    expect(
      libraryStatistics({ packs: [pack('a')], progress: [p] }, '', p.dueAt).summary,
    ).toMatchObject({ learned: 0, unseen: 3, due: 0, reviewed: 0 });
  });
});
