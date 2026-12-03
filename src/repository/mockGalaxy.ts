import type { GalaxyDim, GalaxyNode, GalaxyRepository, Task } from './types';

const WINDOWS = [30, 90];
const DAY_MS = 86_400_000;
const RECENT_LIMIT = 8;
const DIFFICULTY: Record<string, string> = { easy: '简单', medium: '中等', hard: '困难' };

const pad = (n: number) => String(n).padStart(2, '0');
const dayOf = (d: Date) => `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
const daysBetween = (from: string, to: string) =>
  Math.round((Date.parse(`${to}T00:00:00Z`) - Date.parse(`${from}T00:00:00Z`)) / DAY_MS);

interface Ref {
  key: string;
  label: string;
  group: string;
}

function refOf(t: Task, dim: GalaxyDim): Ref | null {
  if (dim === 'lc_pattern') {
    if (t.kind !== 'lc') return null;
    const d = t.difficulty ?? 'unknown';
    return { key: d, label: DIFFICULTY[d] ?? '未标注', group: '力扣' };
  }
  if (t.kind !== 'bagu' || !t.category || !t.subject) return null;
  if (dim === 'bagu_subject') {
    return { key: `${t.category}/${t.subject}`, label: t.subject, group: t.category };
  }
  return {
    key: `${t.category}/${t.subject}/${t.point ?? ''}`,
    label: t.point ? `${t.subject} · ${t.point}` : t.subject,
    group: t.category,
  };
}

/**
 * Browser preview of the galaxy. Same decay formula as the backend; LeetCode
 * stars are grouped by difficulty because the preview has no classifier.
 */
export function createMockGalaxy(
  tasks: () => Task[],
  halfLife: () => number,
  now: () => Date,
): GalaxyRepository {
  return {
    async nodes(dim, windowDays) {
      if (windowDays != null && !WINDOWS.includes(windowDays)) {
        throw new Error(`invalid input: unsupported window: ${windowDays} days`);
      }
      const today = dayOf(now());
      const hl = halfLife();
      const acc = new Map<string, GalaxyNode>();
      for (const t of tasks()) {
        if (t.status !== 'done') continue;
        const ref = refOf(t, dim);
        if (!ref) continue;
        const age = Math.max(0, daysBetween(t.day, today));
        if (windowDays != null && age >= windowDays) continue;
        const w = (t.mode === 'review' ? 1.2 : 1) * 0.5 ** (age / hl);
        const n = acc.get(ref.key) ?? { ...ref, score: 0, count: 0, lastDay: null };
        n.score += w;
        n.count += 1;
        if (!n.lastDay || n.lastDay < t.day) n.lastDay = t.day;
        acc.set(ref.key, n);
      }
      return [...acc.values()].sort((a, b) => b.score - a.score || a.key.localeCompare(b.key));
    },

    async detail(dim, key) {
      const same = tasks().filter((t) => refOf(t, dim)?.key === key);
      const done = same
        .filter((t) => t.status === 'done')
        .sort((a, b) => b.day.localeCompare(a.day) || b.id - a.id);
      const days = done.map((t) => t.day).sort();
      const dues = same.flatMap((t) => (t.reviewDue ? [t.reviewDue] : [])).sort();
      return {
        count: done.length,
        learnCount: done.filter((t) => t.mode === 'learn').length,
        reviewCount: done.filter((t) => t.mode === 'review').length,
        firstDay: days[0] ?? null,
        lastDay: days[days.length - 1] ?? null,
        nextReview: dues[0] ?? null,
        recent: done.slice(0, RECENT_LIMIT),
      };
    },
  };
}
