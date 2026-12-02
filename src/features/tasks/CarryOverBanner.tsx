import { useEffect, useState } from 'react';

import { Icon } from '../../components/Icon';
import { repo } from '../../repository';

interface Props {
  day: string;
  onMoved: () => void;
  onError: (e: unknown) => void;
}

/** Offers to move unfinished tasks of earlier days onto `day`. */
export function CarryOverBanner({ day, onMoved, onError }: Props) {
  const [count, setCount] = useState(0);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    let alive = true;
    repo.tasks.overdueCount(day).then(
      (n) => alive && setCount(n),
      () => alive && setCount(0),
    );
    return () => {
      alive = false;
    };
  }, [day]);

  async function move() {
    setBusy(true);
    try {
      await repo.tasks.carryOver(day);
      setCount(0);
      onMoved();
    } catch (e) {
      onError(e);
    } finally {
      setBusy(false);
    }
  }

  if (!count) return null;

  return (
    <div className="carry" role="status">
      <span>
        之前还有 <strong>{count}</strong> 项计划没完成
      </span>
      <span className="spacer" />
      <button className="btn" disabled={busy} onClick={() => void move()}>
        顺延到今天
      </button>
      <button
        className="icon-btn"
        aria-label="暂不处理"
        title="暂不处理"
        onClick={() => setCount(0)}
      >
        <Icon name="close" size={15} />
      </button>
    </div>
  );
}
