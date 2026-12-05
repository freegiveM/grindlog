import { useEffect, useMemo, useState } from 'react';

import { useNavigate } from '../app/nav';
import { Segmented } from '../components/Segmented';
import '../features/galaxy/builtin';
import { DetailPanel } from '../features/galaxy/DetailPanel';
import { GalaxyCanvas } from '../features/galaxy/GalaxyCanvas';
import { buildModel, type Entry } from '../features/galaxy/model';
import { DEFAULT_THEME, getTheme } from '../features/galaxy/theme';
import { errorMessage } from '../features/tasks/useTasks';
import { onInsightsUpdated, onSyncUpdated } from '../lib/desktop';
import { repo, type GalaxyDetail, type GalaxyDim } from '../repository';
import '../styles/galaxy.css';

type View = 'all' | 'bagu' | 'lc';
type Grain = 'bagu_subject' | 'bagu_point';
type Win = '30' | '90' | 'all';

const VIEWS = [
  { value: 'all', label: '全部' },
  { value: 'bagu', label: '八股' },
  { value: 'lc', label: '力扣' },
] as const;
const GRAINS = [
  { value: 'bagu_subject', label: '主题' },
  { value: 'bagu_point', label: '知识点' },
] as const;
const WINDOWS = [
  { value: '30', label: '近 30 天' },
  { value: '90', label: '近 90 天' },
  { value: 'all', label: '全部' },
] as const;

const METEORS_KEY = 'grindlog.galaxy.meteors';
const REDUCED = '(prefers-reduced-motion: reduce)';

function dimsOf(view: View, grain: Grain): GalaxyDim[] {
  if (view === 'bagu') return [grain];
  if (view === 'lc') return ['lc_pattern'];
  return [grain, 'lc_pattern'];
}

function readMeteors(): boolean {
  try {
    return localStorage.getItem(METEORS_KEY) !== '0';
  } catch {
    return true;
  }
}

function useReducedMotion(): boolean {
  const [reduced, setReduced] = useState(
    () => typeof matchMedia !== 'undefined' && matchMedia(REDUCED).matches,
  );
  useEffect(() => {
    if (typeof matchMedia === 'undefined') return;
    const m = matchMedia(REDUCED);
    const onChange = () => setReduced(m.matches);
    m.addEventListener('change', onChange);
    return () => m.removeEventListener('change', onChange);
  }, []);
  return reduced;
}

export function GalaxyPage() {
  const navigate = useNavigate();
  const theme = getTheme(DEFAULT_THEME);
  const reduced = useReducedMotion();
  const [view, setView] = useState<View>('all');
  const [grain, setGrain] = useState<Grain>('bagu_subject');
  const [win, setWin] = useState<Win>('90');
  const [entries, setEntries] = useState<Entry[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  // Bumped when the background worker finishes jobs; reloads silently.
  const [version, setVersion] = useState(0);
  const [selected, setSelected] = useState<string | null>(null);
  const [openId, setOpenId] = useState<string | null>(null);
  const [detail, setDetail] = useState<{ id: string; data: GalaxyDetail } | null>(null);
  const [meteors, setMeteors] = useState(readMeteors);

  useEffect(() => onInsightsUpdated(() => setVersion((v) => v + 1)), []);
  useEffect(() => onSyncUpdated(() => setVersion((v) => v + 1)), []);

  useEffect(() => {
    let alive = true;
    const windowDays = win === 'all' ? null : Number(win);
    Promise.all(
      dimsOf(view, grain).map((dim) =>
        repo.galaxy.nodes(dim, windowDays).then((list) => list.map((node) => ({ dim, node }))),
      ),
    ).then(
      (lists) => {
        if (!alive) return;
        setEntries(lists.flat());
        setError(null);
      },
      (e) => alive && setError(errorMessage(e)),
    );
    return () => {
      alive = false;
    };
  }, [view, grain, win, version]);

  const nodes = useMemo(() => buildModel(entries ?? []), [entries]);
  const open = nodes.find((n) => n.id === openId) ?? null;
  const openDim = open?.dim;
  const openKey = open?.key;

  useEffect(() => {
    if (!openId || !openDim || openKey === undefined) return;
    let alive = true;
    repo.galaxy.detail(openDim, openKey).then(
      (data) => alive && setDetail({ id: openId, data }),
      (e) => alive && setError(errorMessage(e)),
    );
    return () => {
      alive = false;
    };
  }, [openId, openDim, openKey, version]);

  const toggleMeteors = () => {
    const next = !meteors;
    setMeteors(next);
    try {
      localStorage.setItem(METEORS_KEY, next ? '1' : '0');
    } catch {
      // Storage unavailable: the choice lasts for this session.
    }
  };

  const title =
    entries === null ? '星图' : nodes.length ? `${nodes.length} 颗星球` : '星空还很安静';

  return (
    <div className={`galaxy ${theme.tokens}`}>
      <header className="galaxy-bar">
        <div>
          <p className="eyebrow">星图</p>
          <h1>{title}</h1>
        </div>
        <div className="galaxy-controls">
          <Segmented label="视图" value={view} options={VIEWS} onChange={setView} />
          {view !== 'lc' && (
            <Segmented label="八股粒度" value={grain} options={GRAINS} onChange={setGrain} />
          )}
          <Segmented label="时间窗" value={win} options={WINDOWS} onChange={setWin} />
          <button
            className="btn"
            aria-pressed={meteors && !reduced}
            disabled={reduced}
            title={reduced ? '系统已开启减少动态效果' : '偶尔划过的流星'}
            onClick={toggleMeteors}
          >
            流星{meteors && !reduced ? '：开' : '：关'}
          </button>
        </div>
      </header>

      {error && (
        <p className="galaxy-error" role="alert">
          {error}
        </p>
      )}

      <div className="galaxy-stage">
        <GalaxyCanvas
          nodes={nodes}
          theme={theme}
          reducedMotion={reduced}
          meteors={meteors}
          selectedId={selected}
          onSelect={(id) => {
            setSelected(id);
            if (id && openId) setOpenId(id);
          }}
          onOpen={(id) => {
            setSelected(id);
            setOpenId(id);
          }}
        />
        {entries !== null && nodes.length === 0 && (
          <div className="galaxy-empty">
            <p>这段时间还没有完成的记录。完成一道题或一个知识点，这里就会亮起一颗星。</p>
          </div>
        )}
        {nodes.length > 0 && (
          <p className="galaxy-hint">拖动星球 · 点击击打 · 双击或 Enter 查看详情</p>
        )}
        {open && (
          <DetailPanel
            node={open}
            detail={detail?.id === open.id ? detail.data : null}
            onClose={() => setOpenId(null)}
            onHistory={(day) => navigate('history', day)}
          />
        )}
      </div>
    </div>
  );
}
