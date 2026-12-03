import { formatDay } from '../../lib/date';

/** Monday-first week columns of a year; `null` pads days outside it. */
export function yearWeeks(year: number): (string | null)[][] {
  const first = new Date(year, 0, 1);
  const d = new Date(year, 0, 1 - ((first.getDay() + 6) % 7));
  const weeks: (string | null)[][] = [];
  while (d.getFullYear() <= year) {
    const week: (string | null)[] = [];
    for (let i = 0; i < 7; i++) {
      week.push(d.getFullYear() === year ? formatDay(d) : null);
      d.setDate(d.getDate() + 1);
    }
    weeks.push(week);
  }
  return weeks;
}

/** Month label per week column: set on the column holding the 1st. */
export function monthLabels(weeks: (string | null)[][]): (string | null)[] {
  return weeks.map((week) => {
    const first = week.find((d) => d?.endsWith('-01'));
    return first ? `${Number(first.slice(5, 7))}月` : null;
  });
}

/** Heat level of a day by completed items. */
export function heat(done: number): 0 | 1 | 2 | 3 | 4 {
  if (done <= 0) return 0;
  if (done === 1) return 1;
  if (done <= 3) return 2;
  return done <= 5 ? 3 : 4;
}
