import type { CardKind, Pack, Progress, StudySnapshot } from './model';

export interface StudyCounts {
  total: number;
  learned: number;
  unseen: number;
  due: number;
  waiting: number;
  reviewed: number;
  answers: number;
  reviewAnswers: number;
  coverage: number;
  lastReviewedAt: number | null;
  nextDueAt: number | null;
  kinds: Record<CardKind, number>;
}
export interface CategoryStats extends StudyCounts {
  category: string;
}
export interface PackStats extends StudyCounts {
  id: string;
  title: string;
  categories: number;
}
export interface LibraryStats {
  totalPacks: number;
  totalCards: number;
  selectedPackId: string;
  summary: StudyCounts;
  categories: CategoryStats[];
  packs: PackStats[];
}

type Entry = { id: string; category: string; kind: CardKind };
const entries = (packs: Pack[]): Entry[] =>
  packs.flatMap((p) =>
    p.cards.map((c) => ({ id: `${p.id}/${c.id}`, category: c.category, kind: c.kind })),
  );

function count(cards: Entry[], progress: Map<string, Progress>, now: number): StudyCounts {
  const result: StudyCounts = {
    total: cards.length,
    learned: 0,
    unseen: 0,
    due: 0,
    waiting: 0,
    reviewed: 0,
    answers: 0,
    reviewAnswers: 0,
    coverage: 0,
    lastReviewedAt: null,
    nextDueAt: null,
    kinds: { knowledge: 0, scenario: 0, project: 0, interview: 0 },
  };
  for (const card of cards) {
    result.kinds[card.kind]++;
    const p = progress.get(card.id);
    if (!p || p.reviews === 0) {
      result.unseen++;
      continue;
    }
    result.learned++;
    result.answers += p.reviews;
    result.reviewAnswers += Math.max(0, p.reviews - 1);
    if (p.reviews >= 2) result.reviewed++;
    if (p.dueAt <= now) result.due++;
    else {
      result.waiting++;
      result.nextDueAt = Math.min(result.nextDueAt ?? Infinity, p.dueAt);
    }
    result.lastReviewedAt = Math.max(result.lastReviewedAt ?? 0, p.reviewedAt);
  }
  result.coverage = cards.length ? Math.round((result.learned / cards.length) * 100) : 0;
  return result;
}

/** Derive only from currently loaded cards. Orphaned progress is retained but never counted. */
export function libraryStatistics(
  snapshot: StudySnapshot,
  selectedPackId: string,
  now: number,
): LibraryStats {
  const progress = new Map(snapshot.progress.map((p) => [p.id, p]));
  const packs = snapshot.packs.map((p) => ({
    id: p.id,
    title: p.title,
    categories: new Set(p.cards.map((c) => c.category)).size,
    ...count(entries([p]), progress, now),
  }));
  const selected = snapshot.packs.some((p) => p.id === selectedPackId) ? selectedPackId : '';
  const cards = entries(snapshot.packs.filter((p) => !selected || p.id === selected));
  const names = [...new Set(cards.map((c) => c.category))];
  return {
    totalPacks: packs.length,
    totalCards: packs.reduce((n, p) => n + p.total, 0),
    selectedPackId: selected,
    summary: count(cards, progress, now),
    packs,
    categories: names.map((category) => ({
      category,
      ...count(
        cards.filter((c) => c.category === category),
        progress,
        now,
      ),
    })),
  };
}
