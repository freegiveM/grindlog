export interface Bar {
  key: string;
  label: string;
  count: number;
  tone?: string;
}

/** Horizontal bars scaled to the largest count. */
export function BarList({ items, empty }: { items: Bar[]; empty: string }) {
  if (!items.length) return <p className="empty">{empty}</p>;
  const max = Math.max(...items.map((i) => i.count), 1);
  return (
    <ul className="bars">
      {items.map((i) => (
        <li key={i.key}>
          <span className="bar-label" title={i.label}>
            {i.label}
          </span>
          <span className="bar-track">
            <span
              className={i.tone ? `bar-fill ${i.tone}` : 'bar-fill'}
              style={{ width: `${(i.count / max) * 100}%` }}
            />
          </span>
          <span className="bar-count">{i.count}</span>
        </li>
      ))}
    </ul>
  );
}
