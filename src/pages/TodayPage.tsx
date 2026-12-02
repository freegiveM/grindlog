import { useRef, useState } from 'react';

import type { PageProps } from '../app/nav';
import { Icon } from '../components/Icon';
import { QuickEntry } from '../features/quick/QuickEntry';
import { CarryOverBanner } from '../features/tasks/CarryOverBanner';
import { TaskSection } from '../features/tasks/TaskSection';
import { useDayTasks, useToday } from '../features/tasks/useTasks';
import { addDays, dayLabel, diffDays } from '../lib/date';
import { useHotkeys } from '../lib/useHotkeys';
import '../styles/today.css';

function eyebrow(offset: number): string {
  if (offset === 0) return '今天';
  return offset < 0 ? `补记 · ${-offset} 天前` : `计划 · ${offset} 天后`;
}

export function TodayPage({ initialDay, focusQuick }: PageProps) {
  const today = useToday();
  const [picked, setPicked] = useState<string | null>(initialDay ?? null);
  const day = picked ?? today;
  const { tasks, error, clearError, fail, reload, ...actions } = useDayTasks(day);
  const lcInput = useRef<HTMLInputElement>(null);
  const quickInput = useRef<HTMLInputElement>(null);

  const shift = (n: number) => {
    if (!day) return;
    const next = addDays(day, n);
    setPicked(next === today ? null : next);
  };

  useHotkeys({
    ArrowLeft: () => shift(-1),
    ArrowRight: () => shift(1),
    t: () => setPicked(null),
    n: () => lcInput.current?.focus(),
    q: () => quickInput.current?.focus(),
  });

  if (!day || !today) return null;

  const offset = diffDays(day, today);
  const done = tasks.filter((t) => t.status === 'done').length;
  const percent = tasks.length ? Math.round((done / tasks.length) * 100) : 0;

  return (
    <div className="page">
      <header className="day-header">
        <div>
          <p className="eyebrow">{eyebrow(offset)}</p>
          <h1>{dayLabel(day)}</h1>
        </div>
        <div className="day-nav">
          <button
            className="icon-btn"
            aria-label="前一天"
            title="前一天 (←)"
            onClick={() => shift(-1)}
          >
            <Icon name="chevronLeft" />
          </button>
          <button
            className="btn"
            disabled={offset === 0}
            title="回到今天 (T)"
            onClick={() => setPicked(null)}
          >
            今天
          </button>
          <button
            className="icon-btn"
            aria-label="后一天"
            title="后一天 (→)"
            onClick={() => shift(1)}
          >
            <Icon name="chevronRight" />
          </button>
        </div>
      </header>

      <div className="summary">
        <span className={done ? 'stamp on' : 'stamp'}>{done ? '已打卡' : '未打卡'}</span>
        <span className="summary-text">
          {tasks.length ? `完成 ${done} / ${tasks.length}` : '还没有安排任务'}
        </span>
        <div
          className="progress"
          role="progressbar"
          aria-valuenow={percent}
          aria-valuemin={0}
          aria-valuemax={100}
        >
          <div style={{ width: `${percent}%` }} />
        </div>
      </div>

      {offset === 0 && <CarryOverBanner day={day} onMoved={reload} onError={fail} />}

      <QuickEntry day={day} onAdd={actions.add} inputRef={quickInput} autoFocus={focusQuick} />

      <div className="sections">
        <TaskSection
          title="力扣"
          kind="lc"
          day={day}
          tasks={tasks.filter((t) => t.kind === 'lc')}
          actions={actions}
          inputRef={lcInput}
        />
        <TaskSection
          title="八股"
          kind="bagu"
          day={day}
          tasks={tasks.filter((t) => t.kind === 'bagu')}
          actions={actions}
        />
      </div>

      <p className="hints">
        <kbd>Q</kbd> 快速打卡 · <kbd>N</kbd> 新建 · <kbd>←</kbd> <kbd>→</kbd> 切换日期 ·{' '}
        <kbd>T</kbd> 回到今天 · 编辑时 <kbd>Ctrl</kbd>+<kbd>Enter</kbd> 保存
      </p>

      {error && (
        <button className="toast" role="alert" title="点击关闭" onClick={clearError}>
          {error}
        </button>
      )}
    </div>
  );
}
