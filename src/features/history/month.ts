import { formatDay, parseDay } from '../../lib/date';

/** `2026-12-02` → `2026-12`. */
export const monthOf = (day: string) => day.slice(0, 7);

export function shiftMonth(month: string, n: number): string {
  const [y, m] = month.split('-').map(Number);
  return formatDay(new Date(y, m - 1 + n, 1)).slice(0, 7);
}

export function monthLabel(month: string): string {
  const [y, m] = month.split('-').map(Number);
  return `${y}年${m}月`;
}

/** Calendar cells of a month, Monday first; `null` pads to whole weeks. */
export function monthCells(month: string): (string | null)[] {
  const first = parseDay(`${month}-01`);
  const lead = (first.getDay() + 6) % 7;
  const days = new Date(first.getFullYear(), first.getMonth() + 1, 0).getDate();
  const cells: (string | null)[] = Array.from({ length: lead }, () => null);
  for (let d = 1; d <= days; d++) {
    cells.push(formatDay(new Date(first.getFullYear(), first.getMonth(), d)));
  }
  while (cells.length % 7) cells.push(null);
  return cells;
}

/** Heat level of a day by completed items. */
export function level(done: number): 0 | 1 | 2 | 3 {
  if (done <= 0) return 0;
  if (done <= 2) return 1;
  return done <= 4 ? 2 : 3;
}
