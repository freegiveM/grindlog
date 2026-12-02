import type { RefObject } from 'react';

import type { Kind, Task } from '../../repository';
import { AddTaskForm } from './AddTaskForm';
import { TaskItem } from './TaskItem';
import type { TaskActions } from './useTasks';

const EMPTY: Record<Kind, string> = {
  lc: '还没有题目，在下方添加今天要刷的题',
  bagu: '还没有知识点，在下方添加今天要看的内容',
};

interface Props {
  title: string;
  kind: Kind;
  day: string;
  tasks: Task[];
  actions: TaskActions;
  inputRef?: RefObject<HTMLInputElement | null>;
}

export function TaskSection({ title, kind, day, tasks, actions, inputRef }: Props) {
  const done = tasks.filter((t) => t.status === 'done').length;

  return (
    <section className="section" aria-label={title}>
      <header className="section-head">
        <h2>{title}</h2>
        <span className="count">
          {done} / {tasks.length}
        </span>
      </header>
      {tasks.length ? (
        <ul className="task-list">
          {tasks.map((t) => (
            <TaskItem
              key={t.id}
              task={t}
              onToggle={() => actions.toggle(t)}
              onUpdate={(edit) => actions.update(t.id, edit)}
              onRemove={() => actions.remove(t.id)}
              onSchedule={(days) => void actions.scheduleReview(t, days)}
            />
          ))}
        </ul>
      ) : (
        <p className="empty">{EMPTY[kind]}</p>
      )}
      <AddTaskForm kind={kind} day={day} onAdd={actions.add} inputRef={inputRef} />
    </section>
  );
}
