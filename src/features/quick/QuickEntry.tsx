import { useState, type RefObject } from 'react';

import type { NewTask } from '../../repository';
import { parseQuickEntry, type QuickEntry as Entry } from './parse';

interface Props {
  day: string;
  onAdd: (input: NewTask) => Promise<boolean>;
  inputRef?: RefObject<HTMLInputElement | null>;
  autoFocus?: boolean;
}

const PLACEHOLDER =
  '快速打卡：206 二刷 15min 独立 头插法   ·   Redis 持久化 RDB 复习：fork 写时复制';

/** Human-readable echo of what Enter will record. */
function describe(e: Entry): string {
  const parts = [
    e.kind === 'lc'
      ? `力扣 ${e.frontendId}`
      : ['八股', e.category, e.subject, e.point].filter(Boolean).join(' · '),
    e.done ? '记为完成' : '加入计划',
  ];
  if (e.mode === 'review') parts.push('复习');
  if (e.durationMin != null) parts.push(`${e.durationMin} min`);
  if (e.independent != null) parts.push(e.independent ? '独立完成' : '看了题解');
  if (e.note) parts.push(`心得：${e.note}`);
  return parts.join(' · ');
}

/** One-line check-in: type, press Enter, done. */
export function QuickEntry({ day, onAdd, inputRef, autoFocus }: Props) {
  const [text, setText] = useState('');
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const parsed = text.trim() ? parseQuickEntry(text) : null;

  async function submit() {
    const result = parseQuickEntry(text);
    if (!result.ok) {
      setError(result.error);
      return;
    }
    setBusy(true);
    const ok = await onAdd({ ...result.entry, day } as NewTask);
    setBusy(false);
    if (ok) setText('');
  }

  const hint = error ?? (parsed?.ok ? `↵ ${describe(parsed.entry)}` : null);

  return (
    <form
      className="quick"
      onSubmit={(e) => {
        e.preventDefault();
        void submit();
      }}
    >
      <span className="quick-prompt" aria-hidden="true">
        ›
      </span>
      <input
        ref={inputRef}
        autoFocus={autoFocus}
        className="quick-input"
        value={text}
        disabled={busy}
        placeholder={PLACEHOLDER}
        aria-label="快速打卡"
        aria-invalid={error ? true : undefined}
        onChange={(e) => {
          setText(e.target.value);
          setError(null);
        }}
        onKeyDown={(e) => {
          if (e.key !== 'Escape') return;
          setText('');
          setError(null);
          e.currentTarget.blur();
        }}
      />
      <button className="btn btn-primary" type="submit" disabled={busy || !text.trim()}>
        记录
      </button>
      {hint && (
        <p className={error ? 'quick-hint error' : 'quick-hint'} role={error ? 'alert' : undefined}>
          {hint}
        </p>
      )}
    </form>
  );
}
