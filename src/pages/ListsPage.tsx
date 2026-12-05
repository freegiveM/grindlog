import { useEffect, useState } from 'react';

import { Icon } from '../components/Icon';
import { Segmented, type Option } from '../components/Segmented';
import { ImportListForm } from '../features/lists/ImportListForm';
import { DIFFICULTY_OPTIONS } from '../features/tasks/labels';
import { errorMessage, useToday } from '../features/tasks/useTasks';
import { repo, type NewList, type ProblemList, type ProblemListItem } from '../repository';
import '../styles/lists.css';
import { useSyncVersion } from '../lib/useSyncVersion';

type Filter = 'all' | 'todo' | 'done';

const FILTERS: readonly Option<Filter>[] = [
  { value: 'all', label: '全部' },
  { value: 'todo', label: '未做' },
  { value: 'done', label: '已做' },
];

const EMPTY: Record<Filter, string> = {
  all: '题单是空的',
  todo: '这个题单已经全部完成',
  done: '还没有完成的题',
};

const NOTICE_MS = 2500;

const percent = (done: number, total: number) => (total ? Math.round((done / total) * 100) : 0);

function tileTitle(item: ProblemListItem): string {
  if (item.planned) return '已在计划中';
  if (item.doneCount) return `已完成 ${item.doneCount} 次，上次 ${item.lastDay}；点击加入今日复习`;
  return '点击加入今日计划';
}

export function ListsPage() {
  const today = useToday();
  return today ? <Lists today={today} /> : null;
}

function Lists({ today }: { today: string }) {
  const [lists, setLists] = useState<ProblemList[] | null>(null);
  const [selected, setSelected] = useState<number | null>(null);
  const [items, setItems] = useState<ProblemListItem[]>([]);
  const [filter, setFilter] = useState<Filter>('all');
  const [importing, setImporting] = useState(false);
  const [confirming, setConfirming] = useState(false);
  const [version, setVersion] = useState(0);
  const synced = useSyncVersion();
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  const active = lists?.find((l) => l.id === selected) ?? lists?.[0] ?? null;
  const activeId = active?.id ?? null;

  useEffect(() => {
    let alive = true;
    repo.lists.list().then(
      (ls) => alive && setLists(ls),
      (e) => alive && setError(errorMessage(e)),
    );
    return () => {
      alive = false;
    };
  }, [version, synced]);

  useEffect(() => {
    if (activeId == null) return;
    let alive = true;
    repo.lists.items(activeId).then(
      (its) => alive && setItems(its),
      (e) => alive && setError(errorMessage(e)),
    );
    return () => {
      alive = false;
    };
  }, [activeId, version, synced]);

  useEffect(() => {
    if (!notice) return;
    const timer = setTimeout(() => setNotice(null), NOTICE_MS);
    return () => clearTimeout(timer);
  }, [notice]);

  useEffect(() => {
    if (!confirming) return;
    const timer = setTimeout(() => setConfirming(false), 2500);
    return () => clearTimeout(timer);
  }, [confirming]);

  /** Runs a change, reloads and confirms with `message`. */
  async function run(op: () => Promise<unknown>, message: string): Promise<boolean> {
    try {
      await op();
      setNotice(message);
      setVersion((v) => v + 1);
      return true;
    } catch (e) {
      setError(errorMessage(e));
      return false;
    }
  }

  async function importList(input: NewList): Promise<boolean> {
    try {
      const created = await repo.lists.create(input);
      setSelected(created.id);
      setImporting(false);
      setNotice(`已导入「${created.name}」，共 ${created.total} 题`);
      setVersion((v) => v + 1);
      return true;
    } catch (e) {
      setError(errorMessage(e));
      return false;
    }
  }

  function plan(item: ProblemListItem) {
    if (item.planned) {
      setNotice(`${item.frontendId} 已在计划中`);
      return;
    }
    void run(
      () =>
        repo.tasks.add({
          kind: 'lc',
          day: today,
          frontendId: item.frontendId,
          title: item.title,
          mode: item.doneCount ? 'review' : 'learn',
        }),
      `已把 ${item.frontendId} ${item.title} 加入今日计划`,
    );
  }

  async function removeActive() {
    if (activeId == null) return;
    if (await run(() => repo.lists.remove(activeId), '已删除题单')) setSelected(null);
    setConfirming(false);
  }

  if (!lists) return null;

  const shown = items.filter((i) =>
    filter === 'all' ? true : filter === 'done' ? i.doneCount > 0 : i.doneCount === 0,
  );
  const byDifficulty = DIFFICULTY_OPTIONS.map((d) => {
    const of = items.filter((i) => i.difficulty === d.value);
    return { ...d, total: of.length, done: of.filter((i) => i.doneCount > 0).length };
  }).filter((d) => d.total > 0);

  return (
    <div className="page">
      <header className="day-header">
        <div>
          <p className="eyebrow">题单</p>
          <h1>刷题进度</h1>
        </div>
        <button className="btn btn-primary" disabled={importing} onClick={() => setImporting(true)}>
          导入题单
        </button>
      </header>

      {importing && <ImportListForm onImport={importList} onCancel={() => setImporting(false)} />}

      {lists.length === 0 ? (
        <div className="lists-empty">
          <strong>还没有题单</strong>
          点右上角「导入题单」，粘贴题号列表或 JSON。
        </div>
      ) : (
        <div className="lists">
          <nav className="list-nav" aria-label="题单列表">
            {lists.map((l) => {
              const p = percent(l.done, l.total);
              return (
                <button
                  key={l.id}
                  type="button"
                  className="list-card"
                  aria-current={l.id === activeId ? 'true' : undefined}
                  onClick={() => {
                    setSelected(l.id);
                    setConfirming(false);
                  }}
                >
                  <span className="list-name">{l.name}</span>
                  <span className="list-bar" aria-hidden="true">
                    <span style={{ width: `${p}%` }} />
                  </span>
                  <span className="list-count">
                    {l.done} / {l.total} · {p}%
                  </span>
                </button>
              );
            })}
          </nav>

          {active && (
            <section className="section list-detail" aria-label={active.name}>
              <header className="section-head">
                <div>
                  <h2>{active.name}</h2>
                  {active.description && <p className="list-desc">{active.description}</p>}
                </div>
                <button
                  type="button"
                  className={confirming ? 'btn-confirm' : 'icon-btn danger'}
                  aria-label="删除题单"
                  title="删除题单（不影响已有记录）"
                  onClick={() => (confirming ? void removeActive() : setConfirming(true))}
                >
                  {confirming ? '确认删除' : <Icon name="trash" size={15} />}
                </button>
              </header>

              <div className="list-stats">
                {byDifficulty.map((d) => (
                  <span key={d.value} className={`chip ${d.value}`}>
                    {d.label} {d.done}/{d.total}
                  </span>
                ))}
                <span className="spacer" />
                <Segmented label="筛选" value={filter} options={FILTERS} onChange={setFilter} />
              </div>

              {shown.length ? (
                <ul className="tiles">
                  {shown.map((item) => (
                    <li key={item.frontendId}>
                      <button
                        type="button"
                        className={['tile', item.doneCount > 0 && 'done', item.planned && 'planned']
                          .filter(Boolean)
                          .join(' ')}
                        title={tileTitle(item)}
                        onClick={() => plan(item)}
                      >
                        <span className="mono tile-id">{item.frontendId}</span>
                        <span className="tile-title">{item.title}</span>
                        {item.difficulty && <i className={`tile-dot ${item.difficulty}`} />}
                      </button>
                    </li>
                  ))}
                </ul>
              ) : (
                <p className="empty">{EMPTY[filter]}</p>
              )}
              <p className="list-hint">
                点击题目加入今日计划，做过的题会以复习方式加入 · 实心表示已完成，虚线表示已在计划中
              </p>
            </section>
          )}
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
