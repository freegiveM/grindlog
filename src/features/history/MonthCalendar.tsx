import { Icon } from '../../components/Icon';
import type { DaySummary } from '../../repository';
import { level, monthCells, monthLabel } from './month';

const WEEK = ['一', '二', '三', '四', '五', '六', '日'];

interface Props {
  month: string;
  today: string;
  selected: string;
  summaries: DaySummary[];
  onSelect: (day: string) => void;
  onShift: (months: number) => void;
}

function dayTitle(day: string, s?: DaySummary): string {
  if (!s) return `${day} · 无记录`;
  const parts = [`${day} · 完成 ${s.done} / ${s.total}`];
  if (s.backfill) parts.push('含补记');
  return parts.join(' · ');
}

/** Month heat map; the darker a day, the more was completed. */
export function MonthCalendar({ month, today, selected, summaries, onSelect, onShift }: Props) {
  const byDay = new Map(summaries.map((s) => [s.day, s]));

  return (
    <section className="section cal" aria-label="月历">
      <header className="cal-head">
        <button className="icon-btn" aria-label="上个月" onClick={() => onShift(-1)}>
          <Icon name="chevronLeft" />
        </button>
        <h2>{monthLabel(month)}</h2>
        <button className="icon-btn" aria-label="下个月" onClick={() => onShift(1)}>
          <Icon name="chevronRight" />
        </button>
      </header>

      <div className="cal-grid">
        {WEEK.map((w) => (
          <span key={w} className="cal-week">
            {w}
          </span>
        ))}
        {monthCells(month).map((day, i) => {
          if (!day) return <span key={`pad-${i}`} />;
          const s = byDay.get(day);
          const cls = [
            'cal-day',
            `l${level(s?.done ?? 0)}`,
            s && s.done === 0 && 'has-plan',
            day === today && 'is-today',
            day > today && 'is-future',
          ]
            .filter(Boolean)
            .join(' ');
          return (
            <button
              key={day}
              type="button"
              className={cls}
              aria-pressed={day === selected}
              title={dayTitle(day, s)}
              onClick={() => onSelect(day)}
            >
              {Number(day.slice(8))}
              {s?.backfill && <i className="cal-dot" />}
            </button>
          );
        })}
      </div>

      <footer className="cal-legend" aria-hidden="true">
        少 <i className="l0" />
        <i className="l1" />
        <i className="l2" />
        <i className="l3" /> 多<span className="spacer" />
        <i className="cal-dot static" /> 补记
      </footer>
    </section>
  );
}
