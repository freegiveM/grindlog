// Local logical-day helpers (`YYYY-MM-DD`). The backend is authoritative for
// "today"; these are used for navigation, labels and the browser mock.

const DAY_MS = 86_400_000;
const WEEKDAYS = ['周日', '周一', '周二', '周三', '周四', '周五', '周六'];

const pad = (n: number) => String(n).padStart(2, '0');

export const isDay = (s: string) => /^\d{4}-\d{2}-\d{2}$/.test(s);

export function formatDay(d: Date): string {
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
}

export function parseDay(day: string): Date {
  const [y, m, d] = day.split('-').map(Number);
  return new Date(y, m - 1, d);
}

export function addDays(day: string, n: number): string {
  const d = parseDay(day);
  d.setDate(d.getDate() + n);
  return formatDay(d);
}

/** Whole days from `base` to `day` (negative = past). */
export function diffDays(day: string, base: string): number {
  return Math.round((parseDay(day).getTime() - parseDay(base).getTime()) / DAY_MS);
}

/** A local time earlier than `cutoff` (HH:MM) belongs to the previous day. */
export function logicalDay(now: Date, cutoff = '04:00'): string {
  const [h, m] = cutoff.split(':').map(Number);
  const d = new Date(now);
  if (now.getHours() * 60 + now.getMinutes() < h * 60 + m) d.setDate(d.getDate() - 1);
  return formatDay(d);
}

export function dayLabel(day: string): string {
  const d = parseDay(day);
  return `${d.getMonth() + 1}月${d.getDate()}日 ${WEEKDAYS[d.getDay()]}`;
}
