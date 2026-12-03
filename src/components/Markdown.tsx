import { useEffect, useMemo, useState, type MouseEvent } from 'react';
import { openUrl } from '@tauri-apps/plugin-opener';

import { inTauri } from '../lib/desktop';
import { hasMarkup } from '../lib/markup';
import '../styles/markdown.css';

type Render = (source: string) => string;

// The renderer (marked + DOMPurify + highlight.js) is a separate chunk,
// loaded the first time a note actually contains Markdown.
let render: Render | null = null;
let loading: Promise<Render> | null = null;

function loadRenderer(): Promise<Render> {
  loading ??= import('../lib/markdown').then((m) => (render = m.renderMarkdown));
  return loading;
}

interface Props {
  source: string;
  className?: string;
}

/** Sanitized Markdown; links open in the system browser instead of the app window. */
export function Markdown({ source, className }: Props) {
  const plain = !hasMarkup(source);
  const [ready, setReady] = useState(() => render !== null);

  useEffect(() => {
    if (plain || ready) return;
    let alive = true;
    void loadRenderer().then(() => alive && setReady(true));
    return () => {
      alive = false;
    };
  }, [plain, ready]);

  const html = useMemo(
    () => (!plain && ready && render ? render(source) : null),
    [plain, ready, source],
  );
  const cls = className ? `md ${className}` : 'md';

  if (html == null) return <div className={`${cls} md-plain`}>{source}</div>;

  function onClick(e: MouseEvent<HTMLDivElement>) {
    const link = (e.target as HTMLElement).closest('a');
    if (!link) return;
    e.preventDefault();
    const href = link.getAttribute('href') ?? '';
    if (!/^https?:\/\//i.test(href)) return;
    if (inTauri) void openUrl(href).catch(() => {});
    else window.open(href, '_blank', 'noopener');
  }

  return <div className={cls} onClick={onClick} dangerouslySetInnerHTML={{ __html: html }} />;
}
