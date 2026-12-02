import { useEffect, useState } from 'react';

import { logicalDay } from '../../lib/date';
import { repo, type NewTask, type Task, type TaskEdit } from '../../repository';

const message = (e: unknown) => (e instanceof Error ? e.message : String(e));

/** Today's logical day from the backend (falls back to the local clock). */
export function useToday(): string | null {
  const [today, setToday] = useState<string | null>(null);
  useEffect(() => {
    repo.today().then(setToday, () => setToday(logicalDay(new Date())));
  }, []);
  return today;
}

/** Tasks of one day plus mutations that keep local state in sync. */
export function useDayTasks(day: string | null) {
  const [tasks, setTasks] = useState<Task[]>([]);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!day) return;
    let alive = true;
    repo.tasks.list(day).then(
      (list) => alive && setTasks(list),
      (e) => alive && setError(message(e)),
    );
    return () => {
      alive = false;
    };
  }, [day]);

  /** Runs a repository call; resolves to whether it succeeded. */
  async function run<T>(op: () => Promise<T>, apply: (value: T) => void): Promise<boolean> {
    try {
      apply(await op());
      return true;
    } catch (e) {
      setError(message(e));
      return false;
    }
  }

  const replace = (task: Task) => setTasks((ts) => ts.map((t) => (t.id === task.id ? task : t)));

  return {
    tasks,
    error,
    clearError: () => setError(null),
    add: (input: NewTask) =>
      run(
        () => repo.tasks.add(input),
        (t) => setTasks((ts) => [...ts, t]),
      ),
    update: (id: number, edit: TaskEdit) => run(() => repo.tasks.update(id, edit), replace),
    toggle: (task: Task) =>
      run(
        () => repo.tasks.setStatus(task.id, task.status === 'done' ? 'planned' : 'done'),
        replace,
      ),
    remove: (id: number) =>
      run(
        () => repo.tasks.remove(id),
        () => setTasks((ts) => ts.filter((t) => t.id !== id)),
      ),
  };
}

export type TaskActions = Pick<
  ReturnType<typeof useDayTasks>,
  'add' | 'update' | 'toggle' | 'remove'
>;
