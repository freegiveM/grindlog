import { useEffect, useState } from 'react';

import { save } from '@tauri-apps/plugin-dialog';

import { useNavigate } from '../app/nav';
import { Icon } from '../components/Icon';
import { BarList } from '../features/stats/BarList';
import { weekOf } from '../features/stats/week';
import { YearHeatmap } from '../features/stats/YearHeatmap';
import { inTauri, onInsightsUpdated } from '../lib/desktop';
import { errorMessage, useToday } from '../features/tasks/useTasks';
import { repo, type Count, type DaySummary, type StatsOverview } from '../repository';
import '../styles/stats.css';
import { useSyncVersion } from '../lib/useSyncVersion';

const DIFFICULTY: Record<string, string> = {
  easy: '简单',
  medium: '中等',
  hard: '困难',
  unknown: '未标注',
};

const TAGS: Record<string, string> = {
  array: '数组',
  backtracking: '回溯',
  bfs: '广度优先',
  'binary-search': '二分查找',
  'binary-search-tree': '二叉搜索树',
  'binary-tree': '二叉树',
  'bit-manipulation': '位运算',
  design: '设计',
  dfs: '深度优先',
  'divide-and-conquer': '分治',
  'dynamic-programming': '动态规划',
  graph: '图',
  greedy: '贪心',
  'hash-table': '哈希表',
  heap: '堆',
  'linked-list': '链表',
  math: '数学',
  matrix: '矩阵',
  'monotonic-queue': '单调队列',
  'monotonic-stack': '单调栈',
  'prefix-sum': '前缀和',
  quickselect: '快速选择',
  recursion: '递归',
  simulation: '模拟',
  'sliding-window': '滑动窗口',
  sorting: '排序',
  stack: '栈',
  string: '字符串',
  'topological-sort': '拓扑排序',
  trie: '字典树',
  'two-pointers': '双指针',
  'union-find': '并查集',
};

const bars = (counts: Count[], label: (key: string) => string, tone?: (key: string) => string) =>
  counts.map((c) => ({ key: c.key, label: label(c.key), count: c.count, tone: tone?.(c.key) }));

function Metric({ value, label, unit }: { value: number; label: string; unit?: string }) {
  return (
    <div className="metric">
      <strong>
        {value}
        {unit && <small>{unit}</small>}
      </strong>
      <span>{label}</span>
    </div>
  );
}

export function StatsPage() {
  const today = useToday();
  return today ? <Stats today={today} /> : null;
}

function Stats({ today }: { today: string }) {
  const navigate = useNavigate();
  const thisYear = Number(today.slice(0, 4));
  const [year, setYear] = useState(thisYear);
  const [overview, setOverview] = useState<StatsOverview | null>(null);
  const [days, setDays] = useState<DaySummary[]>([]);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  // Bumped when the background worker finishes jobs; reloads data silently.
  const [version, setVersion] = useState(0);
  const synced = useSyncVersion();

  useEffect(() => onInsightsUpdated(() => setVersion((v) => v + 1)), []);

  async function exportWeek() {
    const { start, end } = weekOf(today);
    try {
      const path = await save({
        defaultPath: `grindlog-week-${start}.md`,
        filters: [{ name: 'Markdown', extensions: ['md'] }],
      });
      if (!path) return;
      await repo.data.exportMarkdown(path, start, end);
      setNotice(`已导出 ${start} ~ ${end} 的周回顾`);
    } catch (e) {
      setError(errorMessage(e));
    }
  }

  useEffect(() => {
    let alive = true;
    repo.stats.overview().then(
      (o) => alive && setOverview(o),
      (e) => alive && setError(errorMessage(e)),
    );
    return () => {
      alive = false;
    };
  }, [version, synced]);

  useEffect(() => {
    let alive = true;
    repo.stats.year(year).then(
      (d) => alive && setDays(d),
      (e) => alive && setError(errorMessage(e)),
    );
    return () => {
      alive = false;
    };
  }, [year, version, synced]);

  if (!overview) return null;

  const yearDone = days.reduce((n, d) => n + d.done, 0);
  const yearActive = days.filter((d) => d.done > 0).length;
  const weekMax = Math.max(1, ...overview.weekly.map((w) => w.lc + w.bagu));

  return (
    <div className="page stats">
      <header className="day-header">
        <div>
          <p className="eyebrow">统计</p>
          <h1>
            {overview.currentStreak
              ? `已连续打卡 ${overview.currentStreak} 天`
              : '今天开始新的连续打卡'}
          </h1>
        </div>
        <button
          className="btn"
          disabled={!inTauri}
          title={inTauri ? '把本周记录与心得导出为 Markdown' : '仅桌面端可用'}
          onClick={() => void exportWeek()}
        >
          导出本周回顾
        </button>
      </header>

      <div className="metrics">
        <Metric value={overview.currentStreak} unit="天" label="当前连续" />
        <Metric value={overview.bestStreak} unit="天" label="最长连续" />
        <Metric value={overview.activeDays} unit="天" label="累计打卡" />
        <Metric value={overview.problemsSolved} unit="题" label="力扣题目" />
        <Metric value={overview.topicsStudied} unit="个" label="八股知识点" />
        <Metric value={overview.doneTotal} unit="条" label="完成记录" />
      </div>

      <section className="section" aria-label="年度热力图">
        <header className="section-head">
          <h2>
            {year} 年{' '}
            <span className="muted">
              · {yearActive} 天打卡 · 完成 {yearDone} 条
            </span>
          </h2>
          <div className="day-nav">
            <button className="icon-btn" aria-label="上一年" onClick={() => setYear((y) => y - 1)}>
              <Icon name="chevronLeft" />
            </button>
            <button
              className="icon-btn"
              aria-label="下一年"
              disabled={year >= thisYear}
              onClick={() => setYear((y) => y + 1)}
            >
              <Icon name="chevronRight" />
            </button>
          </div>
        </header>
        <YearHeatmap
          year={year}
          today={today}
          summaries={days}
          onPick={(day) => navigate('today', day)}
        />
      </section>

      <div className="stats-grid">
        <section className="section" aria-label="近 12 周">
          <header className="section-head">
            <h2>近 12 周</h2>
            <span className="legend">
              <i className="dot lc" /> 力扣 <i className="dot bagu" /> 八股
            </span>
          </header>
          <div className="weeks">
            {overview.weekly.map((w) => {
              const total = w.lc + w.bagu;
              return (
                <div
                  key={w.weekStart}
                  className="week"
                  title={`${w.weekStart} 起一周 · 力扣 ${w.lc} · 八股 ${w.bagu}`}
                >
                  <span className="week-total">{total || ''}</span>
                  <div className="week-bar">
                    <span className="seg bagu" style={{ height: `${(w.bagu / weekMax) * 100}%` }} />
                    <span className="seg lc" style={{ height: `${(w.lc / weekMax) * 100}%` }} />
                  </div>
                  <span className="week-label">{w.weekStart.slice(5).replace('-', '/')}</span>
                </div>
              );
            })}
          </div>
        </section>

        <section className="section" aria-label="难度分布">
          <header className="section-head">
            <h2>难度分布</h2>
            <span className="count">按题目去重</span>
          </header>
          <BarList
            items={bars(
              overview.byDifficulty,
              (k) => DIFFICULTY[k] ?? k,
              (k) => k,
            )}
            empty="还没有完成的力扣题"
          />
        </section>

        <section className="section" aria-label="标签分布">
          <header className="section-head">
            <h2>标签 Top {overview.byTag.length || ''}</h2>
            <span className="count">来自内置题库</span>
          </header>
          <BarList
            items={bars(overview.byTag, (k) => TAGS[k] ?? k)}
            empty="完成内置题库里的题后显示"
          />
        </section>

        <section className="section" aria-label="八股分类">
          <header className="section-head">
            <h2>八股分类</h2>
            <span className="count">完成记录数</span>
          </header>
          <BarList items={bars(overview.byCategory, (k) => k)} empty="还没有完成的八股记录" />
        </section>
      </div>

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
