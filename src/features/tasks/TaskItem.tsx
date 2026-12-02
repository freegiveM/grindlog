import { useEffect, useState } from 'react';

import { Icon } from '../../components/Icon';
import { Markdown } from '../../components/Markdown';
import type { Task, TaskEdit } from '../../repository';
import { INTERVALS } from '../reviews/schedule';
import { taskChips } from './labels';
import { TaskEditor } from './TaskEditor';
import { TaskTitle } from './TaskTitle';

/** Gaps offered when queuing a task for review from the Today page. */
const QUICK_INTERVALS = INTERVALS.slice(0, 4);

interface Props {
  task: Task;
  onToggle: () => void;
  onUpdate: (edit: TaskEdit) => Promise<boolean>;
  onRemove: () => void;
  /** Queue the task's subject for review in `days` days. */
  onSchedule: (days: number) => void;
}

export function TaskItem({ task, onToggle, onUpdate, onRemove, onSchedule }: Props) {
  const [editing, setEditing] = useState(false);
  const [confirming, setConfirming] = useState(false);
  const [picking, setPicking] = useState(false);
  const done = task.status === 'done';

  // Delete needs a second click within a short window.
  useEffect(() => {
    if (!confirming) return;
    const timer = setTimeout(() => setConfirming(false), 2500);
    return () => clearTimeout(timer);
  }, [confirming]);

  return (
    <li className={done ? 'task is-done' : 'task'}>
      <button
        type="button"
        className="check"
        role="checkbox"
        aria-checked={done}
        aria-label={done ? '标记为未完成' : '标记为完成'}
        onClick={onToggle}
      >
        <Icon name="check" size={13} />
      </button>

      <div className="task-body">
        <div className="task-title">
          <TaskTitle task={task} />
        </div>
        <div className="task-meta">
          {taskChips(task).map((c) => (
            <span key={c.label} className={c.tone ? `chip ${c.tone}` : 'chip'}>
              {c.label}
            </span>
          ))}
        </div>
        {editing ? (
          <TaskEditor
            task={task}
            onCancel={() => setEditing(false)}
            onSave={async (edit) => {
              if (await onUpdate(edit)) setEditing(false);
            }}
          />
        ) : (
          task.note && <Markdown className="task-note" source={task.note} />
        )}
      </div>

      {!editing && (
        <div className="task-actions">
          {picking ? (
            <div className="review-pick" role="group" aria-label="几天后复习">
              <span className="review-pick-label">复习</span>
              {QUICK_INTERVALS.map((n) => (
                <button
                  key={n}
                  type="button"
                  title={`${n} 天后复习`}
                  onClick={() => {
                    setPicking(false);
                    onSchedule(n);
                  }}
                >
                  +{n}
                </button>
              ))}
              <button
                type="button"
                className="icon-btn"
                aria-label="取消"
                title="取消"
                onClick={() => setPicking(false)}
              >
                <Icon name="close" size={14} />
              </button>
            </div>
          ) : (
            <>
              <button
                type="button"
                className="icon-btn"
                aria-label="加入复习"
                title={task.reviewDue ? `已安排复习（${task.reviewDue}），点击调整` : '加入复习'}
                onClick={() => setPicking(true)}
              >
                <Icon name="review" size={15} />
              </button>
              <button
                type="button"
                className="icon-btn"
                aria-label="编辑"
                title="编辑"
                onClick={() => setEditing(true)}
              >
                <Icon name="edit" size={15} />
              </button>
              <button
                type="button"
                className={confirming ? 'btn-confirm' : 'icon-btn danger'}
                aria-label="删除"
                title="删除"
                onClick={() => (confirming ? onRemove() : setConfirming(true))}
              >
                {confirming ? '确认删除' : <Icon name="trash" size={15} />}
              </button>
            </>
          )}
        </div>
      )}
    </li>
  );
}
