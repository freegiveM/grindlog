import { addDays, parseDay } from '../../lib/date';

/** Monday and Sunday of the week containing `day`. */
export function weekOf(day: string): { start: string; end: string } {
  const start = addDays(day, -((parseDay(day).getDay() + 6) % 7));
  return { start, end: addDays(start, 6) };
}
