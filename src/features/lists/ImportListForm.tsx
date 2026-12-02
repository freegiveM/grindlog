import { useState, type FormEvent } from 'react';

import type { NewList } from '../../repository';
import { parseImport } from './parseImport';

interface Props {
  onImport: (input: NewList) => Promise<boolean>;
  onCancel: () => void;
}

const PLACEHOLDER = `每行一道题，例如：
206. 反转链表
146 LRU 缓存
1, 2, 3
也可以粘贴 JSON：[{"frontendId": "206", "title": "反转链表"}]`;

export function ImportListForm({ onImport, onCancel }: Props) {
  const [name, setName] = useState('');
  const [description, setDescription] = useState('');
  const [text, setText] = useState('');
  const [busy, setBusy] = useState(false);

  const parsed = text.trim() ? parseImport(text) : null;
  const ready = !!name.trim() && !!parsed?.ok && !busy;

  async function submit(e: FormEvent) {
    e.preventDefault();
    if (!ready || !parsed?.ok) return;
    setBusy(true);
    await onImport({ name, description, items: parsed.items });
    setBusy(false);
  }

  return (
    <form
      className="section import-form"
      aria-label="导入题单"
      onSubmit={submit}
      onKeyDown={(e) => e.key === 'Escape' && onCancel()}
    >
      <div className="form-row">
        <input
          className="field grow"
          placeholder="题单名称，如「链表专题」"
          aria-label="题单名称"
          autoFocus
          value={name}
          onChange={(e) => setName(e.target.value)}
        />
        <input
          className="field grow"
          placeholder="说明（可选）"
          aria-label="说明"
          value={description}
          onChange={(e) => setDescription(e.target.value)}
        />
      </div>
      <textarea
        className="field mono"
        rows={7}
        placeholder={PLACEHOLDER}
        aria-label="题目列表"
        value={text}
        onChange={(e) => setText(e.target.value)}
      />
      <div className="form-row">
        <span className={parsed && !parsed.ok ? 'import-hint error' : 'import-hint'}>
          {parsed
            ? parsed.ok
              ? `识别到 ${parsed.items.length} 道题；不在内置题库里的题需要写上题名`
              : parsed.error
            : '题名可省略，内置题库里的题会自动补全'}
        </span>
        <span className="spacer" />
        <button type="button" className="btn" onClick={onCancel}>
          取消
        </button>
        <button type="submit" className="btn btn-primary" disabled={!ready}>
          导入
        </button>
      </div>
    </form>
  );
}
