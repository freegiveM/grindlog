import { useEffect, useState } from 'react';

import { Icon } from '../../components/Icon';
import type { Task, TaskEdit } from '../../repository';
import { taskChips } from './labels';
import { TaskEditor } from './TaskEditor';

interface Props {
  task: Task;
  onToggle: () => void;
  onUpdate: (edit: TaskEdit) => Promise<boolean>;
  onRemove: () => void;
}

function TaskTitle({ task }: { task: Task }) {
  if (task.kind === 'lc') {
    return (
      <>
        <span className="mono num">{task.frontendId}</span>
        {task.title}
      </>
    );
  }
  return (
    <>
      <span className="cat">{task.category}</span>
      {task.subject}
      {task.point && <span className="point"> · {task.point}</span>}
    </>
  );
}

export function TaskItem({ task, onToggle, onUpdate, onRemove }: Props) {
  const [editing, setEditing] = useState(false);
  const [confirming, setConfirming] = useState(false);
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
          task.note && <p className="task-note">{task.note}</p>
        )}
      </div>

      {!editing && (
        <div className="task-actions">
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
        </div>
      )}
    </li>
  );
}
