import { useEffect, useState } from 'react';

import { Icon } from '../../components/Icon';
import { Markdown } from '../../components/Markdown';
import type { Review } from '../../repository';
import { reviewChips } from '../tasks/labels';
import { TaskTitle } from '../tasks/TaskTitle';
import { dueInfo, INTERVALS, suggestedInterval } from './schedule';

interface Props {
  review: Review;
  today: string;
  onAddToday: () => void;
  onPostpone: () => void;
  /** `null` closes the review without another round. */
  onComplete: (nextInDays: number | null) => void;
  onRemove: () => void;
}

export function ReviewItem({ review, today, onAddToday, onPostpone, onComplete, onRemove }: Props) {
  const [completing, setCompleting] = useState(false);
  const [confirming, setConfirming] = useState(false);
  const due = dueInfo(review.dueDay, today);
  const suggested = suggestedInterval(review.doneCount);

  useEffect(() => {
    if (!confirming) return;
    const timer = setTimeout(() => setConfirming(false), 2500);
    return () => clearTimeout(timer);
  }, [confirming]);

  return (
    <li className="review">
      <span className={`due ${due.tone}`} title={review.dueDay}>
        {due.label}
      </span>

      <div className="task-body">
        <div className="task-title">
          <TaskTitle task={review} />
        </div>
        <div className="task-meta">
          {reviewChips(review).map((c) => (
            <span key={c.label} className={c.tone ? `chip ${c.tone}` : 'chip'}>
              {c.label}
            </span>
          ))}
        </div>
        {review.lastNote && <Markdown className="task-note" source={review.lastNote} />}
      </div>

      <div className="review-actions">
        <button className="btn" title="在今日页加一条复习任务" onClick={onAddToday}>
          加入今日
        </button>
        <button className="btn" title="推迟一天" onClick={onPostpone}>
          推迟
        </button>
        <button
          className="btn btn-primary"
          aria-expanded={completing}
          onClick={() => setCompleting((c) => !c)}
        >
          完成
        </button>
        <button
          className={confirming ? 'btn-confirm' : 'icon-btn danger'}
          aria-label="移出复习"
          title="移出复习"
          onClick={() => (confirming ? onRemove() : setConfirming(true))}
        >
          {confirming ? '确认移出' : <Icon name="trash" size={15} />}
        </button>
      </div>

      {completing && (
        <div className="review-next" role="group" aria-label="下次复习">
          <span>下次复习</span>
          {INTERVALS.map((n) => (
            <button
              key={n}
              type="button"
              className={n === suggested ? 'btn on' : 'btn'}
              title={n === suggested ? '建议间隔' : undefined}
              onClick={() => onComplete(n)}
            >
              {n} 天后
            </button>
          ))}
          <button type="button" className="btn" onClick={() => onComplete(null)}>
            不再复习
          </button>
        </div>
      )}
    </li>
  );
}
