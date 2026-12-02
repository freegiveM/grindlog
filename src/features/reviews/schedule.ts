import { diffDays } from '../../lib/date';
import type { NewTask, Review } from '../../repository';

/** Quick review gaps in days; later rounds suggest longer gaps. */
export const INTERVALS = [1, 3, 7, 15, 30] as const;

/** Suggested gap for the next round, given how often the subject was done. */
export function suggestedInterval(doneCount: number): number {
  const i = Math.min(Math.max(doneCount - 1, 0), INTERVALS.length - 1);
  return INTERVALS[i];
}

export type DueTone = 'overdue' | 'today' | 'later';

export function dueInfo(due: string, today: string): { label: string; tone: DueTone } {
  const d = diffDays(due, today);
  if (d < 0) return { label: `逾期 ${-d} 天`, tone: 'overdue' };
  if (d === 0) return { label: '今天', tone: 'today' };
  if (d === 1) return { label: '明天', tone: 'later' };
  return { label: due.slice(5).replace('-', '/'), tone: 'later' };
}

export function groupReviews(reviews: Review[], today: string): Record<DueTone, Review[]> {
  const groups: Record<DueTone, Review[]> = { overdue: [], today: [], later: [] };
  for (const r of reviews) groups[dueInfo(r.dueDay, today).tone].push(r);
  return groups;
}

/** A planned review task for `day` on the review's problem / topic. */
export function reviewTask(r: Review, day: string): NewTask {
  if (r.kind === 'lc') {
    return {
      kind: 'lc',
      day,
      mode: 'review',
      frontendId: r.frontendId ?? '',
      title: r.title ?? '',
    };
  }
  return {
    kind: 'bagu',
    day,
    mode: 'review',
    category: r.category ?? '',
    subject: r.subject ?? '',
    point: r.point ?? '',
  };
}
