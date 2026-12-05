import { useEffect, useMemo, useRef, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { save } from '@tauri-apps/plugin-dialog';
import { Markdown } from '../components/Markdown';
import { PackManager } from '../features/study/PackManager';
import { StudyLibrary } from '../features/study/StudyLibrary';
import {
  KIND_LABELS,
  nextProgress,
  studyQueue,
  type CardKind,
  type Rating,
  type StudySnapshot,
} from '../features/study/model';
import { inTauri } from '../lib/desktop';
import { useSyncVersion } from '../lib/useSyncVersion';
import { createStudyRepository } from '../repository/study';
import '../styles/study.css';

const study = createStudyRepository(inTauri);
const ratings: [Rating, string][] = [
  ['again', '不熟悉'],
  ['hard', '有点难'],
  ['good', '记住了'],
  ['easy', '很熟悉'],
];

export function StudyPage() {
  const [view, setView] = useState<'study' | 'library' | 'favorites'>('study');
  const [state, setState] = useState<StudySnapshot>({ packs: [], progress: [] });
  const [packId, setPackId] = useState('');
  const [category, setCategory] = useState('');
  const [kind, setKind] = useState('');
  const [search, setSearch] = useState('');
  const [revealed, setRevealed] = useState<string | null>(null);
  const [choice, setChoice] = useState<number | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const [message, setMessage] = useState('');
  const [now, setNow] = useState(Date.now);
  const [completed, setCompleted] = useState(0);
  const file = useRef<HTMLInputElement>(null);
  const syncVersion = useSyncVersion();
  const saving = useRef(false);

  useEffect(() => {
    let alive = true;
    void study.snapshot().then(
      (s) => {
        if (alive) setState(s);
      },
      (e) => {
        if (alive) setError(String(e));
      },
    );
    return () => {
      alive = false;
    };
  }, [syncVersion]);
  useEffect(() => {
    const timer = setInterval(() => setNow(Date.now()), 15_000);
    return () => clearInterval(timer);
  }, []);

  const cards = useMemo(
    () =>
      state.packs
        .filter((p) => !packId || p.id === packId)
        .flatMap((p) => p.cards.map((card) => ({ id: `${p.id}/${card.id}`, card }))),
    [state.packs, packId],
  );
  const categories = [...new Set(cards.map((c) => c.card.category))];
  const filtered = cards.filter(
    ({ card }) =>
      (!category || card.category === category) &&
      (!kind || card.kind === kind) &&
      `${card.question} ${card.answer} ${card.company ?? ''}`
        .toLowerCase()
        .includes(search.toLowerCase()),
  );
  const queue = studyQueue(filtered, state.progress, now);
  const current = queue[0];
  const progress = state.progress.find((p) => p.id === current?.id);
  const showAnswer = !!current && revealed === current.id;
  const due = filtered.filter((c) =>
    state.progress.some((p) => p.id === c.id && p.dueAt <= now),
  ).length;
  const fresh = filtered.filter((c) => !state.progress.some((p) => p.id === c.id)).length;
  const nextDue = state.progress
    .filter((p) => filtered.some((c) => c.id === p.id) && p.dueAt > now)
    .sort((a, b) => a.dueAt - b.dueAt)[0];

  async function favorite(id: string, active: boolean) {
    try {
      const f = await study.favorite(id, active);
      setState((s) => ({
        ...s,
        favorites: [...(s.favorites ?? []).filter((v) => v.id !== id), f],
      }));
    } catch (e) {
      setError(String(e));
    }
  }
  const favoriteEntries = state.packs
    .flatMap((p) => p.cards.map((card) => ({ id: `${p.id}/${card.id}`, card, pack: p })))
    .filter((v) => state.favorites?.some((f) => f.id === v.id && f.active));

  async function grade(rating: Rating) {
    if (!current || saving.current || !showAnswer) return;
    saving.current = true;
    setBusy(true);
    setError('');
    try {
      const p = await study.grade(current.id, rating, progress?.reviewedAt ?? null);
      setState((s) => ({ ...s, progress: [...s.progress.filter((v) => v.id !== p.id), p] }));
      setRevealed(null);
      setChoice(null);
      setCompleted((n) => n + 1);
      setNow(Date.now());
    } catch (e) {
      setError(String(e));
      try {
        setState(await study.snapshot());
      } catch {
        /* Preserve visible data on read failure. */
      }
    } finally {
      saving.current = false;
      setBusy(false);
    }
  }

  async function importFile(input: File) {
    setBusy(true);
    setError('');
    try {
      if (input.size > 256 * 1024) throw new Error('每包最多 256 KiB，请拆分后导入');
      const p = await study.importPack(await input.text());
      setState(await study.snapshot());
      setPackId(p.id);
      setCategory('');
      setKind('');
      setSearch('');
      setRevealed(null);
      setChoice(null);
      setMessage(`已导入 ${p.cards.length} 张卡片，已有复习进度保留`);
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }

  async function exportPack() {
    const pack = state.packs.find((p) => p.id === packId) ?? state.packs[0];
    if (!pack) return;
    try {
      if (inTauri) {
        const path = await save({
          defaultPath: `${pack.id}.json`,
          filters: [{ name: '知识包', extensions: ['json'] }],
        });
        if (path) await invoke('study_export_pack', { id: pack.id, path });
      } else {
        const url = URL.createObjectURL(
          new Blob([JSON.stringify(pack, null, 2)], { type: 'application/json' }),
        );
        const a = document.createElement('a');
        a.href = url;
        a.download = `${pack.id}.json`;
        a.click();
        setTimeout(() => URL.revokeObjectURL(url), 1000);
      }
    } catch (e) {
      setError(String(e));
    }
  }

  return (
    <div className="page study-page">
      <header className="study-heading">
        <div>
          <p className="study-eyebrow">一点一点，积累成自己的知识</p>
          <h1>卡片学习</h1>
        </div>
        <div className="study-toolbar">
          <button className="btn" disabled={busy} onClick={() => file.current?.click()}>
            导入知识包
          </button>
          <button
            className="btn"
            disabled={!state.packs.length || busy}
            onClick={() => void exportPack()}
          >
            导出知识包
          </button>
        </div>
        <input
          ref={file}
          type="file"
          accept=".json,application/json"
          hidden
          onChange={(e) => {
            const f = e.target.files?.[0];
            if (f) void importFile(f);
            e.target.value = '';
          }}
        />
      </header>
      <div className="study-view-switch" role="group" aria-label="卡片模块视图">
        <button aria-pressed={view === 'study'} disabled={busy} onClick={() => setView('study')}>
          学习与复习
        </button>
        <button
          aria-pressed={view === 'library'}
          disabled={busy}
          onClick={() => setView('library')}
        >
          知识库与统计
        </button>
        <button
          aria-pressed={view === 'favorites'}
          disabled={busy}
          onClick={() => setView('favorites')}
        >
          我的收藏 ({favoriteEntries.length})
        </button>
      </div>
      {view === 'favorites' ? (
        <section className="study-favorites" aria-label="收藏卡片">
          <h2>我的收藏 · {favoriteEntries.length} 张</h2>
          {error && <p role="alert">{error}</p>}
          {favoriteEntries.length === 0 && (
            <p>在学习卡片右上角点击「收藏」，即可在这里集中查看。</p>
          )}
          {favoriteEntries.map(({ id, card, pack }) => (
            <article className="library-pack" key={id}>
              <div className="library-pack-top">
                <span>
                  {pack.title} · {card.category}
                </span>
                <button className="btn" onClick={() => void favorite(id, false)}>
                  取消收藏
                </button>
              </div>
              <h3>{card.question}</h3>
              <Markdown source={card.answer} />
              {card.explanation?.map((s) => (
                <details key={s.title}>
                  <summary>{s.title}</summary>
                  <Markdown source={s.content} />
                </details>
              ))}
            </article>
          ))}
        </section>
      ) : view === 'library' ? (
        <>
          {error && (
            <p role="alert" className="study-error">
              {error}
            </p>
          )}
          {message && <p role="status">{message}</p>}
          <PackManager
            packs={state.packs}
            onSaved={async () => setState(await study.snapshot())}
            onError={setError}
          />
          <StudyLibrary
            snapshot={state}
            now={now}
            onImport={() => file.current?.click()}
            onStudy={(id, cat) => {
              setPackId(id);
              setCategory(cat);
              setKind('');
              setSearch('');
              setRevealed(null);
              setChoice(null);
              setView('study');
            }}
          />
        </>
      ) : (
        <>
          <div className="study-session-overview">
            <span>
              已加载 {state.packs.length} 个知识包 · 当前范围 {cards.length} 张卡片 /{' '}
              {categories.length} 个分类
            </span>
            <button className="btn" onClick={() => setView('library')}>
              查看分类与学习进度 →
            </button>
          </div>
          <div className="study-filters">
            <select
              aria-label="知识包"
              value={packId}
              disabled={busy}
              onChange={(e) => {
                setPackId(e.target.value);
                setCategory('');
                setRevealed(null);
                setChoice(null);
              }}
            >
              <option value="">全部知识包</option>
              {state.packs.map((p) => (
                <option key={p.id} value={p.id}>
                  {p.title}
                </option>
              ))}
            </select>
            <select
              aria-label="分类"
              value={category}
              disabled={busy}
              onChange={(e) => {
                setCategory(e.target.value);
                setChoice(null);
                setRevealed(null);
              }}
            >
              <option value="">全部分类</option>
              {categories.map((c) => (
                <option key={c}>{c}</option>
              ))}
            </select>
            <select
              aria-label="题型"
              value={kind}
              disabled={busy}
              onChange={(e) => {
                setKind(e.target.value);
                setChoice(null);
                setRevealed(null);
              }}
            >
              <option value="">全部题型</option>
              {Object.entries(KIND_LABELS).map(([key, label]) => (
                <option key={key} value={key}>
                  {label}
                </option>
              ))}
            </select>
            <input
              aria-label="搜索卡片"
              placeholder="搜索知识点或公司"
              value={search}
              disabled={busy}
              onChange={(e) => {
                setSearch(e.target.value);
                setChoice(null);
                setRevealed(null);
              }}
            />
          </div>
          {error && (
            <p role="alert" className="study-error">
              {error}
            </p>
          )}
          {message && <p role="status">{message}</p>}
          <section className="study-landscape" aria-label="学习卡片">
            <div className="study-summary">
              <span>
                待复习 <strong>{due}</strong>
              </span>
              <span>
                待学习 <strong>{fresh}</strong>
              </span>
              <span>
                本次完成 <strong>{completed}</strong>
              </span>
            </div>
            <article className="study-card" key={current?.id ?? 'empty'}>
              {current ? (
                <>
                  <button
                    className="study-favorite-button btn"
                    aria-pressed={!!state.favorites?.some((f) => f.id === current.id && f.active)}
                    onClick={() =>
                      void favorite(
                        current.id,
                        !state.favorites?.some((f) => f.id === current.id && f.active),
                      )
                    }
                  >
                    {state.favorites?.some((f) => f.id === current.id && f.active)
                      ? '★ 已收藏'
                      : '☆ 收藏'}
                  </button>
                  <div className="study-card-meta">
                    <span>
                      {current.card.category} · {KIND_LABELS[current.card.kind as CardKind]}
                    </span>
                    <span>{progress ? `第 ${progress.reviews + 1} 次回想` : '初次见面'}</span>
                  </div>
                  {(current.card.company || current.card.role) && (
                    <p>{[current.card.company, current.card.role].filter(Boolean).join(' · ')}</p>
                  )}
                  <h2>{current.card.question}</h2>
                  {!!current.card.choices?.length && (
                    <div className="study-choices">
                      {current.card.choices.map((c, i) => (
                        <button
                          key={i}
                          disabled={busy || showAnswer}
                          aria-pressed={choice === i}
                          className={showAnswer && i === current.card.correct ? 'correct' : ''}
                          onClick={() => {
                            setChoice(i);
                            setRevealed(current.id);
                          }}
                        >
                          {String.fromCharCode(65 + i)}. {c}
                        </button>
                      ))}
                    </div>
                  )}
                  {showAnswer ? (
                    <div className="study-answer">
                      {choice !== null && (
                        <p role="status">
                          {choice === current.card.correct
                            ? '回答正确，试着再用自己的话讲一遍。'
                            : '再想一想：'}{' '}
                          正确选项 {String.fromCharCode(65 + (current.card.correct ?? 0))}
                        </p>
                      )}
                      <Markdown source={current.card.answer} />
                      {!!current.card.explanation?.length && (
                        <details className="study-explanation" key={`explanation:${current.id}`}>
                          <summary>展开详细讲解 · 原理、例子与追问</summary>
                          {current.card.explanation.map((section) => (
                            <section className="study-explanation-section" key={section.title}>
                              <h3>{section.title}</h3>
                              <Markdown source={section.content} />
                            </section>
                          ))}
                        </details>
                      )}
                      {current.card.sources.length > 0 && (
                        <details key={`sources:${current.id}`}>
                          <summary>核对原文 · 具体章节</summary>
                          <Markdown
                            source={current.card.sources
                              .map(
                                (url, i) =>
                                  `- [${(current.card.sourceNames?.[i] ?? `参考原文 ${i + 1}`).replace(/[[\]<>\\]/g, '')}](${url})`,
                              )
                              .join('\n')}
                          />
                        </details>
                      )}
                    </div>
                  ) : (
                    <button className="study-reveal" onClick={() => setRevealed(current.id)}>
                      先回想一下，再查看答案 <span>↓</span>
                    </button>
                  )}
                </>
              ) : (
                <div className="study-finished">
                  <span>✦</span>
                  <h2>{filtered.length ? '这一轮，先到这里' : '没有符合条件的卡片'}</h2>
                  <p>
                    {nextDue
                      ? `下次复习：${new Date(nextDue.dueAt).toLocaleString('zh-CN')}`
                      : '可以换个分类，或导入自己的知识包。'}
                  </p>
                </div>
              )}
            </article>
            {current && (
              <div className="study-ratings">
                {ratings.map(([rating, label]) => {
                  const p = nextProgress(current.id, progress, rating, now);
                  return (
                    <button
                      key={rating}
                      disabled={!showAnswer || busy}
                      onClick={() => void grade(rating)}
                    >
                      <strong>{label}</strong>
                      <small>
                        {p.intervalDays
                          ? `${p.intervalDays} 天后`
                          : rating === 'again'
                            ? '1 分钟后'
                            : '10 分钟后'}
                      </small>
                    </button>
                  );
                })}
              </div>
            )}
            <p className="study-hint">先回忆，再看答案。按真实熟悉度安排下一次复习。</p>
          </section>
          <p className="study-footnote">
            {inTauri
              ? '学习进度自动保存到本地；开启设置中的同步后，会加密同步知识包和进度。完整备份请使用设置中的数据导出。'
              : '浏览器预览：卡片进度保存在此浏览器，与桌面数据独立。'}{' '}
            参考资料不代表真实公司面试记录。
          </p>
        </>
      )}
    </div>
  );
}
