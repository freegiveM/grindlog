import { useEffect, useState } from 'react';

import { useNavigate } from '../app/nav';
import { Icon } from '../components/Icon';
import { MonthCalendar } from '../features/history/MonthCalendar';
import { monthOf, shiftMonth } from '../features/history/month';
import { RecordList } from '../features/history/RecordList';
import { taskName } from '../features/tasks/labels';
import { errorMessage, useToday } from '../features/tasks/useTasks';
import { dayLabel } from '../lib/date';
import { repo, type DaySummary, type Task } from '../repository';
import '../styles/history.css';
import { useSyncVersion } from '../lib/useSyncVersion';

const SEARCH_DELAY_MS = 200;

export function HistoryPage() {
  const today = useToday();
  return today ? <History today={today} /> : null;
}

function History({ today }: { today: string }) {
  const navigate = useNavigate();
  const [month, setMonth] = useState(monthOf(today));
  const synced = useSyncVersion();
  const [selected, setSelected] = useState(today);
  const [summaries, setSummaries] = useState<DaySummary[]>([]);
  const [dayTasks, setDayTasks] = useState<Task[]>([]);
  const [query, setQuery] = useState('');
  const [results, setResults] = useState<Task[] | null>(null);
  const [focus, setFocus] = useState<Task | null>(null);
  const [related, setRelated] = useState<Task[]>([]);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let alive = true;
    repo.history.month(month).then(
      (s) => alive && setSummaries(s),
      (e) => alive && setError(errorMessage(e)),
    );
    return () => {
      alive = false;
    };
  }, [month, synced]);

  useEffect(() => {
    let alive = true;
    repo.tasks.list(selected).then(
      (ts) => alive && setDayTasks(ts),
      (e) => alive && setError(errorMessage(e)),
    );
    return () => {
      alive = false;
    };
  }, [selected, synced]);

  useEffect(() => {
    const q = query.trim();
    let alive = true;
    const timer = setTimeout(() => {
      if (!q) {
        setResults(null);
        return;
      }
      repo.history.search(q).then(
        (r) => alive && setResults(r),
        (e) => alive && setError(errorMessage(e)),
      );
    }, SEARCH_DELAY_MS);
    return () => {
      alive = false;
      clearTimeout(timer);
    };
  }, [query]);

  useEffect(() => {
    if (!focus) return;
    let alive = true;
    repo.history.related(focus.id).then(
      (r) => alive && setRelated(r),
      (e) => alive && setError(errorMessage(e)),
    );
    return () => {
      alive = false;
    };
  }, [focus]);

  /** Shows a day in the calendar and its detail panel. */
  function openDay(day: string) {
    setSelected(day);
    setMonth(monthOf(day));
    setQuery('');
  }

  const activeDays = summaries.filter((s) => s.done > 0).length;
  const doneTotal = summaries.reduce((n, s) => n + s.done, 0);
  const planned = summaries.reduce((n, s) => n + s.total, 0);
  const rate = planned ? Math.round((doneTotal / planned) * 100) : 0;

  return (
    <div className="page">
      <header className="day-header">
        <div>
          <p className="eyebrow">历史</p>
          <h1>回看进度</h1>
        </div>
        <label className="search">
          <Icon name="search" size={15} />
          <input
            className="field"
            type="search"
            placeholder="搜索题号、题名、知识点或心得"
            aria-label="搜索记录"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            onKeyDown={(e) => e.key === 'Escape' && setQuery('')}
          />
        </label>
      </header>

      <div className="history">
        <div className="history-side">
          <MonthCalendar
            month={month}
            today={today}
            selected={selected}
            summaries={summaries}
            onSelect={(day) => {
              openDay(day);
              setFocus(null);
            }}
            onShift={(n) => setMonth((m) => shiftMonth(m, n))}
          />
          <div className="month-stats">
            <div>
              <strong>{activeDays}</strong>
              <span>打卡天数</span>
            </div>
            <div>
              <strong>{doneTotal}</strong>
              <span>完成条目</span>
            </div>
            <div>
              <strong>{rate}%</strong>
              <span>计划完成率</span>
            </div>
          </div>
        </div>

        <div className="history-main">
          {results ? (
            <section className="section" aria-label="搜索结果">
              <header className="section-head">
                <h2>搜索结果</h2>
                <span className="count">{results.length} 条</span>
              </header>
              <RecordList
                tasks={results}
                empty="没有找到相关记录"
                showDay
                activeId={focus?.id}
                onPick={setFocus}
              />
            </section>
          ) : (
            <section className="section" aria-label="当日记录">
              <header className="section-head">
                <h2>{dayLabel(selected)}</h2>
                <button className="btn" onClick={() => navigate('today', selected)}>
                  在今日页编辑
                </button>
              </header>
              <RecordList
                tasks={dayTasks}
                empty="这一天没有记录"
                activeId={focus?.id}
                onPick={setFocus}
              />
            </section>
          )}

          {focus && (
            <section className="section" aria-label="历次记录">
              <header className="section-head">
                <h2>
                  历次记录 <span className="muted">· {taskName(focus)}</span>
                </h2>
                <button
                  className="icon-btn"
                  aria-label="关闭"
                  title="关闭"
                  onClick={() => setFocus(null)}
                >
                  <Icon name="close" size={15} />
                </button>
              </header>
              <RecordList
                tasks={related}
                showDay
                activeId={focus.id}
                onPick={(t) => openDay(t.day)}
              />
            </section>
          )}
        </div>
      </div>

      {error && (
        <button className="toast" role="alert" title="点击关闭" onClick={() => setError(null)}>
          {error}
        </button>
      )}
    </div>
  );
}
