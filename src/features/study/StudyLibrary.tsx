import { useMemo, useState } from 'react';
import { KIND_LABELS, type StudySnapshot } from './model';
import { libraryStatistics } from './statistics';
import '../../styles/study-library.css';

interface Props {
  snapshot: StudySnapshot;
  now: number;
  onStudy: (packId: string, category: string) => void;
  onImport: () => void;
}
const date = (ms: number | null) =>
  ms == null
    ? '—'
    : new Date(ms).toLocaleString('zh-CN', {
        month: 'numeric',
        day: 'numeric',
        hour: '2-digit',
        minute: '2-digit',
      });

export function StudyLibrary({ snapshot, now, onStudy, onImport }: Props) {
  const [packId, setPackId] = useState('');
  const [query, setQuery] = useState('');
  const stats = useMemo(() => libraryStatistics(snapshot, packId, now), [snapshot, packId, now]);
  const s = stats.summary;
  const categories = stats.categories.filter((c) =>
    c.category.toLowerCase().includes(query.trim().toLowerCase()),
  );
  return (
    <section className="study-library" aria-label="知识库与学习统计">
      <div className="library-intro">
        <div>
          <p className="study-eyebrow">看清积累，再安排下一次学习</p>
          <h2>知识库与学习统计</h2>
          <p>
            已加载 {stats.totalPacks} 个知识包 · 共 {stats.totalCards} 张卡片
          </p>
        </div>
        <button className="btn btn-primary" onClick={onImport}>
          添加知识包
        </button>
      </div>
      <div className="library-toolbar">
        <label>
          统计范围{' '}
          <select
            aria-label="统计知识包"
            value={stats.selectedPackId}
            onChange={(e) => setPackId(e.target.value)}
          >
            <option value="">全部知识包</option>
            {stats.packs.map((p) => (
              <option key={p.id} value={p.id}>
                {p.title}
              </option>
            ))}
          </select>
        </label>
        <span>
          {stats.categories.length} 个分类 · 学习覆盖率 {s.coverage}%
        </span>
      </div>
      <dl className="library-metrics">
        <div>
          <dt>卡片总量</dt>
          <dd>
            {s.total}
            <small> 张</small>
          </dd>
          <p>知识、场景与项目问答</p>
        </div>
        <div>
          <dt>已学卡片</dt>
          <dd>
            {s.learned}
            <small> / {s.total}</small>
          </dd>
          <p>至少作答过一次</p>
        </div>
        <div>
          <dt>待学新卡</dt>
          <dd>{s.unseen}</dd>
          <p>尚未完成首次作答</p>
        </div>
        <div className={s.due ? 'has-due' : ''}>
          <dt>到期复习</dt>
          <dd>{s.due}</dd>
          <p>{s.waiting} 张未到期</p>
        </div>
        <div>
          <dt>已复习卡片</dt>
          <dd>{s.reviewed}</dd>
          <p>累计作答至少两次</p>
        </div>
        <div>
          <dt>累计作答</dt>
          <dd>
            {s.answers}
            <small> 次</small>
          </dd>
          <p>其中复习作答 {s.reviewAnswers} 次</p>
        </div>
      </dl>
      <div className="library-type-row" aria-label="题型数量">
        {Object.entries(KIND_LABELS).map(([key, label]) => (
          <span key={key}>
            {label}
            <strong>{s.kinds[key as keyof typeof s.kinds]}</strong>
          </span>
        ))}
      </div>
      <section className="library-section" aria-label="分类学习情况">
        <div className="library-section-title">
          <h3>分类学习情况</h3>
          <input
            aria-label="筛选统计分类"
            placeholder="查找分类，如 Redis"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
          />
        </div>
        {categories.length ? (
          <div className="library-table-wrap">
            <table className="library-table">
              <caption>按分类查看知识与题目数量、学习和复习情况</caption>
              <thead>
                <tr>
                  <th scope="col">分类与题型</th>
                  <th scope="col">卡片数</th>
                  <th scope="col">已学 / 未学</th>
                  <th scope="col">学习覆盖率</th>
                  <th scope="col">到期 / 未到期</th>
                  <th scope="col">复习作答</th>
                  <th scope="col">继续学习</th>
                </tr>
              </thead>
              <tbody>
                {categories.map((c) => (
                  <tr key={c.category}>
                    <th scope="row">
                      <strong>{c.category}</strong>
                      <span className="library-kind-description">
                        {Object.entries(KIND_LABELS)
                          .filter(([key]) => c.kinds[key as keyof typeof c.kinds] > 0)
                          .map(([key, label]) => `${label} ${c.kinds[key as keyof typeof c.kinds]}`)
                          .join(' · ')}
                      </span>
                    </th>
                    <td>{c.total}</td>
                    <td>
                      {c.learned} / {c.unseen}
                    </td>
                    <td>
                      <div className="library-coverage">
                        <progress
                          aria-label={`${c.category}学习覆盖率`}
                          max={100}
                          value={c.coverage}
                        />
                        <span>{c.coverage}%</span>
                      </div>
                    </td>
                    <td>
                      <span className={c.due ? 'library-due' : ''}>{c.due}</span> / {c.waiting}
                    </td>
                    <td>{c.reviewAnswers} 次</td>
                    <td>
                      <button
                        className="btn"
                        onClick={() => onStudy(stats.selectedPackId, c.category)}
                      >
                        {c.due ? '去复习' : c.unseen ? '去学习' : '复习安排'}
                      </button>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        ) : (
          <div className="library-empty">
            {snapshot.packs.length
              ? '没有匹配的分类，试试其他关键词。'
              : '还没有知识包，导入后即可查看分类与进度。'}
          </div>
        )}
      </section>
      <section className="library-section" aria-label="已加载知识包">
        <div className="library-section-title">
          <h3>已加载知识包</h3>
          <span>内容和进度分别保存，更新题包不重置学习记录</span>
        </div>
        <div className="library-pack-grid">
          {stats.packs.map((p) => (
            <article
              className={`library-pack ${stats.selectedPackId === p.id ? 'selected' : ''}`}
              key={p.id}
            >
              <div className="library-pack-top">
                <h4>{p.title}</h4>
                <span>{p.total} 张</span>
              </div>
              <p>
                {p.categories} 个分类 · 已学 {p.learned} 张 · 到期 {p.due} 张
              </p>
              <progress aria-label={`${p.title}学习覆盖率`} max={100} value={p.coverage} />
              <div className="library-pack-bottom">
                <span>学习覆盖率 {p.coverage}%</span>
                <button className="btn" onClick={() => setPackId(p.id)}>
                  查看统计
                </button>
                <button className="btn" onClick={() => onStudy(p.id, '')}>
                  开始学习
                </button>
              </div>
            </article>
          ))}
        </div>
      </section>
      <p className="library-stat-note">
        已学表示至少作答一次，不等于已经掌握。复习作答按每张卡片累计次数减去首次学习计算，包含重新学习；未加载卡片的历史进度不计入。不同知识包中的相似题目分别计数。
      </p>
      <p className="library-stat-note">
        最近作答：{date(s.lastReviewedAt)} · 下次复习：{date(s.nextDueAt)}
        。当前保存的是卡片最新进度，暂不提供每日作答曲线或学习时长统计。
      </p>
    </section>
  );
}
