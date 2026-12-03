import type { DaySummary } from '../../repository';
import { heat, monthLabels, yearWeeks } from './year';

const WEEKDAYS = ['一', '', '三', '', '五', '', '日'];
const CELL = 12;
const GAP = 3;

interface Props {
  year: number;
  today: string;
  summaries: DaySummary[];
  onPick: (day: string) => void;
}

export function YearHeatmap({ year, today, summaries, onPick }: Props) {
  const byDay = new Map(summaries.map((s) => [s.day, s]));
  const weeks = yearWeeks(year);
  const labels = monthLabels(weeks);
  const columns = { gridTemplateColumns: `repeat(${weeks.length}, ${CELL}px)`, gap: GAP };

  return (
    <div className="year-scroll">
      <div className="year">
        <span />
        <div className="year-months" style={columns}>
          {labels.map((l, i) => (
            <span key={i}>{l}</span>
          ))}
        </div>
        <div className="year-weekdays">
          {WEEKDAYS.map((w, i) => (
            <span key={i}>{w}</span>
          ))}
        </div>
        <div className="year-grid" style={columns}>
          {weeks.map((week, wi) =>
            week.map((day, di) => {
              if (!day) return <span key={`${wi}-${di}`} className="cell empty-cell" />;
              const s = byDay.get(day);
              const title = s ? `${day} · 完成 ${s.done} / ${s.total}` : `${day} · 无记录`;
              return (
                <button
                  key={day}
                  type="button"
                  className={`cell h${heat(s?.done ?? 0)}${day === today ? ' is-today' : ''}${day > today ? ' is-future' : ''}`}
                  title={title}
                  aria-label={title}
                  onClick={() => onPick(day)}
                />
              );
            }),
          )}
        </div>
      </div>
      <div className="year-legend" aria-hidden="true">
        少{' '}
        {[0, 1, 2, 3, 4].map((n) => (
          <i key={n} className={`cell h${n}`} />
        ))}{' '}
        多
      </div>
    </div>
  );
}
