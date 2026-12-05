import { useEffect, useState } from 'react';

import { Icon } from '../components/Icon';
import { ReviewItem } from '../features/reviews/ReviewItem';
import { groupReviews, reviewTask, type DueTone } from '../features/reviews/schedule';
import { errorMessage, useToday } from '../features/tasks/useTasks';
import { addDays } from '../lib/date';
import { repo, type Review } from '../repository';
import '../styles/review.css';
import { useSyncVersion } from '../lib/useSyncVersion';

const NOTICE_MS = 2500;

const GROUPS: { tone: DueTone; title: string }[] = [
  { tone: 'overdue', title: '已逾期' },
  { tone: 'today', title: '今天' },
  { tone: 'later', title: '接下来' },
];

export function ReviewPage() {
  const today = useToday();
  return today ? <Reviews today={today} /> : null;
}

function Reviews({ today }: { today: string }) {
  const [reviews, setReviews] = useState<Review[] | null>(null);
  const [version, setVersion] = useState(0);
  const synced = useSyncVersion();
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  useEffect(() => {
    let alive = true;
    repo.reviews.list().then(
      (list) => alive && setReviews(list),
      (e) => alive && setError(errorMessage(e)),
    );
    return () => {
      alive = false;
    };
  }, [version, synced]);

  useEffect(() => {
    if (!notice) return;
    const timer = setTimeout(() => setNotice(null), NOTICE_MS);
    return () => clearTimeout(timer);
  }, [notice]);

  /** Runs a change, then reloads the queue and confirms with `message`. */
  async function run(op: () => Promise<unknown>, message: string) {
    try {
      await op();
      setNotice(message);
      setVersion((v) => v + 1);
    } catch (e) {
      setError(errorMessage(e));
    }
  }

  if (!reviews) return null;

  const groups = groupReviews(reviews, today);
  const dueNow = [...groups.overdue, ...groups.today];

  return (
    <div className="page">
      <header className="day-header">
        <div>
          <p className="eyebrow">复习</p>
          <h1>{dueNow.length ? `今天要复习 ${dueNow.length} 项` : '今天没有到期的复习'}</h1>
        </div>
        {dueNow.length > 0 && (
          <button
            className="btn"
            onClick={() =>
              void run(async () => {
                for (const r of dueNow) await repo.tasks.add(reviewTask(r, today));
              }, `已把 ${dueNow.length} 项加入今日计划`)
            }
          >
            全部加入今日
          </button>
        )}
      </header>

      {reviews.length === 0 ? (
        <div className="review-empty">
          <strong>复习队列是空的</strong>
          在今日页悬停一条记录，点 <Icon name="review" size={13} /> 选择几天后复习。
        </div>
      ) : (
        <div className="review-groups">
          {GROUPS.filter((g) => groups[g.tone].length).map((g) => (
            <section key={g.tone} className="section" aria-label={g.title}>
              <header className="section-head">
                <h2>{g.title}</h2>
                <span className="count">{groups[g.tone].length}</span>
              </header>
              <ul className="task-list">
                {groups[g.tone].map((r) => (
                  <ReviewItem
                    key={r.id}
                    review={r}
                    today={today}
                    onAddToday={() =>
                      void run(() => repo.tasks.add(reviewTask(r, today)), '已加入今日计划')
                    }
                    onPostpone={() =>
                      void run(
                        () =>
                          repo.reviews.reschedule(
                            r.id,
                            addDays(r.dueDay > today ? r.dueDay : today, 1),
                          ),
                        '已推迟一天',
                      )
                    }
                    onComplete={(n) =>
                      void run(
                        () => repo.reviews.complete(r.id, n == null ? null : addDays(today, n)),
                        n == null ? '已完成，不再安排复习' : `已完成，${n} 天后再复习`,
                      )
                    }
                    onRemove={() => void run(() => repo.reviews.remove(r.id), '已移出复习')}
                  />
                ))}
              </ul>
            </section>
          ))}
        </div>
      )}

      {notice && (
        <button className="toast notice" role="status" onClick={() => setNotice(null)}>
          {notice}
        </button>
      )}
      {error && (
        <button className="toast" role="alert" title="点击关闭" onClick={() => setError(null)}>
          {error}
        </button>
      )}
    </div>
  );
}
