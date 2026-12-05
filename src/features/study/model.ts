import { strToU8 } from 'fflate';

export type Rating = 'again' | 'hard' | 'good' | 'easy';
export type CardKind = 'knowledge' | 'scenario' | 'project' | 'interview';
export interface ExplanationSection {
  title: string;
  content: string;
}
export interface Card {
  id: string;
  category: string;
  kind: CardKind;
  question: string;
  answer: string;
  sources: string[];
  sourceNames?: string[];
  explanation?: ExplanationSection[];
  company?: string | null;
  role?: string | null;
  choices?: string[];
  correct?: number | null;
}
export interface Pack {
  format: 'grindlog-knowledge-pack';
  version: 1;
  contentRevision?: number;
  id: string;
  title: string;
  description: string;
  cards: Card[];
}
export interface Progress {
  id: string;
  reviews: number;
  streak: number;
  lapses: number;
  ease: number;
  intervalDays: number;
  dueAt: number;
  reviewedAt: number;
}
export interface StudySnapshot {
  packs: Pack[];
  progress: Progress[];
  favorites?: Favorite[];
}
export interface Favorite {
  id: string;
  active: boolean;
  updatedAt: number;
}
export function validateFavorite(f: Favorite): void {
  const parts = f?.id?.split('/') ?? [];
  if (
    parts.length !== 2 ||
    !parts.every(validId) ||
    typeof f.active !== 'boolean' ||
    !Number.isSafeInteger(f.updatedAt) ||
    f.updatedAt < 0 ||
    f.updatedAt > 4102444800000
  )
    throw new Error('收藏记录无效');
}
export interface StudyRepository {
  snapshot(): Promise<StudySnapshot>;
  importPack(text: string): Promise<Pack>;
  grade(id: string, rating: Rating, expected: number | null): Promise<Progress>;
  favorite(id: string, active: boolean): Promise<Favorite>;
}

export const KIND_LABELS: Record<CardKind, string> = {
  knowledge: '核心八股',
  scenario: '场景设计',
  project: '项目追问',
  interview: '面经',
};
const validId = (s: unknown): s is string =>
  typeof s === 'string' && /^[a-zA-Z0-9_.-]{1,96}$/.test(s);

/** Validate at the boundary before importing files or accepting remote content. */
export function parsePack(text: string): Pack {
  if (text.length > 256 * 1024) throw new Error('知识包文件过大');
  const p: Pack = JSON.parse(text);
  if (
    !p ||
    p.format !== 'grindlog-knowledge-pack' ||
    p.version !== 1 ||
    (p.contentRevision != null &&
      (!Number.isSafeInteger(p.contentRevision) ||
        p.contentRevision < 1 ||
        p.contentRevision > 1000000)) ||
    !validId(p.id) ||
    typeof p.title !== 'string' ||
    !p.title.trim() ||
    p.title.length > 200 ||
    typeof p.description !== 'string' ||
    p.description.length > 2000 ||
    !Array.isArray(p.cards) ||
    !p.cards.length ||
    p.cards.length > 100
  )
    throw new Error('知识包格式无效');
  const ids = new Set<string>();
  for (const c of p.cards) {
    if (
      !c ||
      !validId(c.id) ||
      ids.has(c.id) ||
      !Object.prototype.hasOwnProperty.call(KIND_LABELS, c.kind) ||
      typeof c.category !== 'string' ||
      !c.category.trim() ||
      c.category.length > 100 ||
      typeof c.question !== 'string' ||
      !c.question.trim() ||
      c.question.length > 2000 ||
      typeof c.answer !== 'string' ||
      !c.answer.trim() ||
      c.answer.length > 8000 ||
      !Array.isArray(c.sources) ||
      c.sources.length > 10 ||
      c.sources.some((s) => typeof s !== 'string' || !/^https:\/\//.test(s) || s.length > 1000) ||
      (c.sourceNames != null &&
        (!Array.isArray(c.sourceNames) ||
          c.sourceNames.length !== c.sources.length ||
          c.sourceNames.some((s) => typeof s !== 'string' || !s.trim() || s.length > 200))) ||
      (c.explanation != null &&
        (!Array.isArray(c.explanation) ||
          c.explanation.length > 8 ||
          c.explanation.some(
            (s) =>
              !s ||
              typeof s.title !== 'string' ||
              !s.title.trim() ||
              s.title.length > 100 ||
              typeof s.content !== 'string' ||
              !s.content.trim() ||
              strToU8(s.content).length > 12000,
          ))) ||
      (c.company != null && (typeof c.company !== 'string' || c.company.length > 200)) ||
      (c.role != null && (typeof c.role !== 'string' || c.role.length > 200))
    )
      throw new Error('卡片字段无效或 id 重复');
    const choices = c.choices ?? [];
    if (
      !Array.isArray(choices) ||
      (choices.length
        ? choices.length < 2 ||
          choices.length > 6 ||
          !Number.isInteger(c.correct) ||
          c.correct! < 0 ||
          c.correct! >= choices.length ||
          choices.some((s) => typeof s !== 'string' || !s.trim() || s.length > 1000)
        : c.correct != null)
    )
      throw new Error('选择题答案无效');
    ids.add(c.id);
  }
  if (strToU8(JSON.stringify(p)).length > 192 * 1024) throw new Error('知识包超过 192 KiB');
  return p;
}

/** Mirrors the Rust scheduler; shared by the browser and the mini program. */
export function nextProgress(
  id: string,
  old: Progress | undefined,
  rating: Rating,
  now: number,
): Progress {
  if (!['again', 'hard', 'good', 'easy'].includes(rating)) throw new Error('无效评分');
  const p: Progress = old
    ? { ...old }
    : {
        id,
        reviews: 0,
        streak: 0,
        lapses: 0,
        ease: 2.5,
        intervalDays: 0,
        dueAt: now,
        reviewedAt: now,
      };
  p.reviews++;
  let minutes = 0;
  if (rating === 'again') {
    p.streak = 0;
    p.lapses++;
    p.ease = Math.max(1.3, p.ease - 0.2);
    p.intervalDays = 0;
    minutes = 1;
  } else if (rating === 'hard') {
    p.ease = Math.max(1.3, p.ease - 0.15);
    p.intervalDays = p.intervalDays ? Math.min(365, Math.ceil(p.intervalDays * 1.2)) : 0;
    minutes = 10;
  } else {
    p.streak++;
    const easy = rating === 'easy';
    p.intervalDays =
      p.streak === 1
        ? easy
          ? 4
          : 1
        : p.streak === 2
          ? easy
            ? 7
            : 3
          : Math.min(
              365,
              Math.max(1, Math.round(Math.max(1, p.intervalDays) * p.ease * (easy ? 1.3 : 1))),
            );
    if (easy) p.ease = Math.min(3, p.ease + 0.15);
  }
  p.reviewedAt = now;
  p.dueAt = now + (p.intervalDays ? p.intervalDays * 86_400_000 : minutes * 60_000);
  return p;
}

export function validateProgress(p: Progress): void {
  const parts = p?.id?.split('/') ?? [];
  if (
    parts.length !== 2 ||
    !parts.every(validId) ||
    ![p.reviews, p.streak, p.lapses, p.intervalDays, p.dueAt, p.reviewedAt].every(
      Number.isSafeInteger,
    ) ||
    p.reviews < 0 ||
    p.reviews > 1_000_000 ||
    p.streak < 0 ||
    p.streak > p.reviews ||
    p.lapses < 0 ||
    p.lapses > p.reviews ||
    p.ease < 1.3 ||
    p.ease > 3 ||
    !Number.isFinite(p.ease) ||
    p.intervalDays < 0 ||
    p.intervalDays > 365 ||
    p.reviewedAt < 0 ||
    p.reviewedAt > 4_102_444_800_000 ||
    p.dueAt < p.reviewedAt ||
    p.dueAt > 4_134_067_200_000
  )
    throw new Error('复习进度无效');
}

export function studyQueue(cards: { id: string; card: Card }[], progress: Progress[], now: number) {
  const known = new Map(progress.map((p) => [p.id, p]));
  return cards
    .filter((c) => !known.has(c.id) || known.get(c.id)!.dueAt <= now)
    .sort((a, b) => (known.get(a.id)?.dueAt ?? Infinity) - (known.get(b.id)?.dueAt ?? Infinity));
}
