import type { Status, Task } from '../../repository';
import { taskChips } from '../tasks/labels';
import { TaskTitle } from '../tasks/TaskTitle';

const STATUS: Record<Status, string> = { planned: '未完成', done: '已完成', skipped: '已跳过' };

interface Props {
  tasks: Task[];
  empty?: string;
  /** Show each record's date (search results, related records). */
  showDay?: boolean;
  activeId?: number;
  onPick?: (task: Task) => void;
}

/** Read-only list of records; clicking one hands it to `onPick`. */
export function RecordList({ tasks, empty = '没有记录', showDay, activeId, onPick }: Props) {
  if (!tasks.length) return <p className="empty">{empty}</p>;

  return (
    <ul className="record-list">
      {tasks.map((t) => (
        <li key={t.id}>
          <button
            type="button"
            className={t.id === activeId ? 'record is-active' : 'record'}
            onClick={() => onPick?.(t)}
          >
            <span className={`record-status ${t.status}`} title={STATUS[t.status]} />
            <span className="record-body">
              <span className="task-title">
                <TaskTitle task={t} />
              </span>
              <span className="task-meta">
                {taskChips(t).map((c) => (
                  <span key={c.label} className={c.tone ? `chip ${c.tone}` : 'chip'}>
                    {c.label}
                  </span>
                ))}
              </span>
              {t.note && <span className="task-note">{t.note}</span>}
            </span>
            {showDay && <span className="record-day mono">{t.day}</span>}
          </button>
        </li>
      ))}
    </ul>
  );
}
