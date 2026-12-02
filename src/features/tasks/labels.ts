import type { Option } from '../../components/Segmented';
import type { Difficulty, Mode, Review, Task } from '../../repository';

export const MODE_OPTIONS: readonly Option<Mode>[] = [
  { value: 'learn', label: '新学' },
  { value: 'review', label: '复习' },
];

export const DIFFICULTY_OPTIONS: readonly Option<Difficulty>[] = [
  { value: 'easy', label: '简单' },
  { value: 'medium', label: '中等' },
  { value: 'hard', label: '困难' },
];

const DIFFICULTY_LABEL = Object.fromEntries(
  DIFFICULTY_OPTIONS.map((o) => [o.value, o.label]),
) as Record<Difficulty, string>;

export const BAGU_CATEGORIES = [
  'Java',
  'JVM',
  '并发',
  'Spring',
  'MySQL',
  'Redis',
  'OS',
  '网络',
  '分布式',
  '设计模式',
];

const ORDINAL = ['', '一', '二', '三', '四', '五', '六', '七', '八', '九', '十'];

export interface Chip {
  label: string;
  tone?: Difficulty | 'accent';
}

/** `2026-12-01` → `12/01`. */
export const shortDay = (day: string) => day.slice(5).replace('-', '/');

/** Plain-text name of a task, e.g. for headings. */
export function taskName(t: Task): string {
  return t.kind === 'lc'
    ? `${t.frontendId} ${t.title ?? ''}`.trim()
    : [t.category, t.subject, t.point].filter(Boolean).join(' · ');
}

/** Small metadata tags shown under a task title. */
export function taskChips(t: Task): Chip[] {
  const chips: Chip[] = [];
  if (t.difficulty) chips.push({ label: DIFFICULTY_LABEL[t.difficulty], tone: t.difficulty });
  if (t.attemptNo > 1) {
    chips.push({
      label: t.kind === 'lc' ? `${ORDINAL[t.attemptNo] ?? t.attemptNo}刷` : `第 ${t.attemptNo} 次`,
    });
  }
  if (t.mode === 'review') chips.push({ label: '复习', tone: 'accent' });
  if (t.durationMin != null) chips.push({ label: `${t.durationMin} min` });
  if (t.independent != null) chips.push({ label: t.independent ? '独立完成' : '看了题解' });
  if (t.source === 'backfill') chips.push({ label: '补记' });
  if (t.carriedFrom) chips.push({ label: `顺延自 ${shortDay(t.carriedFrom)}` });
  if (t.reviewDue) chips.push({ label: `待复习 ${shortDay(t.reviewDue)}`, tone: 'accent' });
  return chips;
}

/** Tags shown on a review queue item. */
export function reviewChips(r: Review): Chip[] {
  const chips: Chip[] = [];
  if (r.difficulty) chips.push({ label: DIFFICULTY_LABEL[r.difficulty], tone: r.difficulty });
  chips.push({ label: r.doneCount ? `已完成 ${r.doneCount} 次` : '尚未完成' });
  if (r.lastDay) chips.push({ label: `上次 ${shortDay(r.lastDay)}` });
  return chips;
}
