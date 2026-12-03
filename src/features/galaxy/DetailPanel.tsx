import { Icon } from '../../components/Icon';
import type { GalaxyDetail, GalaxyDim, Task } from '../../repository';
import type { ModelNode } from './model';

const DIM_LABEL: Record<GalaxyDim, string> = {
  bagu_subject: '八股主题',
  bagu_point: '八股知识点',
  lc_pattern: '力扣解法',
};

const taskLabel = (t: Task) =>
  t.kind === 'lc'
    ? `${t.frontendId ?? ''}. ${t.title ?? ''}`
    : [t.subject, t.point].filter(Boolean).join(' · ');

interface Props {
  node: ModelNode;
  /** `null` while loading. */
  detail: GalaxyDetail | null;
  onClose: () => void;
  onHistory: (day: string) => void;
}

export function DetailPanel({ node, detail, onClose, onHistory }: Props) {
  return (
    <aside
      className="galaxy-detail"
      aria-label={`${node.label} 详情`}
      onKeyDown={(e) => e.key === 'Escape' && onClose()}
    >
      <header className="galaxy-detail-head">
        <div>
          <p className="eyebrow">
            {DIM_LABEL[node.dim]} · {node.group}
          </p>
          <h2>{node.label}</h2>
        </div>
        <button className="icon-btn" aria-label="关闭详情" onClick={onClose}>
          <Icon name="close" />
        </button>
      </header>

      {detail ? (
        <>
          <dl className="galaxy-facts">
            <div>
              <dt>练习次数</dt>
              <dd>
                {detail.count}
                <small>
                  初学 {detail.learnCount} · 复习 {detail.reviewCount}
                </small>
              </dd>
            </div>
            <div>
              <dt>首次</dt>
              <dd>{detail.firstDay ?? '—'}</dd>
            </div>
            <div>
              <dt>最近</dt>
              <dd>{detail.lastDay ?? '—'}</dd>
            </div>
            <div>
              <dt>下次复习</dt>
              <dd>{detail.nextReview ?? '未安排'}</dd>
            </div>
          </dl>

          <h3>最近记录</h3>
          {detail.recent.length ? (
            <ul className="galaxy-recent">
              {detail.recent.map((t) => (
                <li key={t.id}>
                  <span className="galaxy-recent-day">{t.day.slice(5)}</span>
                  <span className="galaxy-recent-title">{taskLabel(t)}</span>
                  {t.mode === 'review' && <span className="galaxy-tag">复习</span>}
                </li>
              ))}
            </ul>
          ) : (
            <p className="galaxy-muted">暂无记录</p>
          )}

          {detail.lastDay && (
            <button className="btn" onClick={() => detail.lastDay && onHistory(detail.lastDay)}>
              在历史中查看
            </button>
          )}
        </>
      ) : (
        <p className="galaxy-muted">加载中…</p>
      )}
    </aside>
  );
}
