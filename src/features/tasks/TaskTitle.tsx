import type { Task } from '../../repository';

/** `206 反转链表` for problems, `Redis 持久化 · RDB` for topics. */
export function TaskTitle({ task }: { task: Task }) {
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
