import { useRef, useState, type FormEvent, type RefObject } from 'react';

import { Segmented } from '../../components/Segmented';
import { repo, type Difficulty, type Kind, type Mode, type NewTask } from '../../repository';
import { BAGU_CATEGORIES, DIFFICULTY_OPTIONS, MODE_OPTIONS } from './labels';

interface Field {
  name: string;
  placeholder: string;
  className: string;
  required?: boolean;
  list?: string;
}

/** Text inputs per record kind; a new kind only needs a new entry here. */
const FIELDS: Record<Kind, Field[]> = {
  lc: [
    { name: 'frontendId', placeholder: '题号', className: 'field mono w-num', required: true },
    { name: 'title', placeholder: '题名（填题号后自动补全）', className: 'field grow' },
  ],
  bagu: [
    {
      name: 'category',
      placeholder: '分类',
      className: 'field w-cat',
      required: true,
      list: 'bagu-categories',
    },
    { name: 'subject', placeholder: '主题', className: 'field grow', required: true },
    { name: 'point', placeholder: '知识点（可选）', className: 'field grow' },
  ],
};

const blank = (kind: Kind): Record<string, string> =>
  Object.fromEntries(FIELDS[kind].map((f) => [f.name, '']));

interface Props {
  kind: Kind;
  day: string;
  onAdd: (input: NewTask) => Promise<boolean>;
  inputRef?: RefObject<HTMLInputElement | null>;
}

export function AddTaskForm({ kind, day, onAdd, inputRef }: Props) {
  const localRef = useRef<HTMLInputElement>(null);
  const firstRef = inputRef ?? localRef;
  const [values, setValues] = useState(() => blank(kind));
  const [difficulty, setDifficulty] = useState<Difficulty | ''>('');
  const [mode, setMode] = useState<Mode>('learn');
  const [done, setDone] = useState(false);
  const [busy, setBusy] = useState(false);
  const ready = FIELDS[kind].every((f) => !f.required || values[f.name].trim());

  /** Fills title / difficulty from the catalog once a problem id is entered. */
  async function fillFromCatalog() {
    if (kind !== 'lc' || !values.frontendId.trim() || values.title.trim()) return;
    const problem = await repo.catalog.lookup(values.frontendId).catch(() => null);
    if (!problem) return;
    setValues((s) => (s.title.trim() ? s : { ...s, title: problem.title }));
    const known = problem.difficulty;
    if (known) setDifficulty((d) => d || known);
  }

  async function submit(e: FormEvent) {
    e.preventDefault();
    if (!ready || busy) return;
    setBusy(true);
    const v = values;
    const input: NewTask =
      kind === 'lc'
        ? {
            kind,
            day,
            mode,
            done,
            frontendId: v.frontendId,
            title: v.title,
            difficulty: difficulty || null,
          }
        : { kind, day, mode, done, category: v.category, subject: v.subject, point: v.point };
    const ok = await onAdd(input);
    setBusy(false);
    if (!ok) return;
    // Keep the category: consecutive bagu entries usually share it.
    setValues((prev) => ({ ...blank(kind), ...(kind === 'bagu' && { category: prev.category }) }));
    setDifficulty('');
    firstRef.current?.focus();
  }

  return (
    <form className="add-form" onSubmit={submit}>
      <div className="form-row">
        {FIELDS[kind].map((f, i) => (
          <input
            key={f.name}
            ref={i === 0 ? firstRef : undefined}
            className={f.className}
            placeholder={f.placeholder}
            aria-label={f.placeholder}
            list={f.list}
            onBlur={f.name === 'frontendId' ? () => void fillFromCatalog() : undefined}
            value={values[f.name]}
            onChange={(e) => setValues((s) => ({ ...s, [f.name]: e.target.value }))}
          />
        ))}
        {kind === 'lc' && (
          <select
            className="field"
            aria-label="难度"
            value={difficulty}
            onChange={(e) => setDifficulty(e.target.value as Difficulty | '')}
          >
            <option value="">难度</option>
            {DIFFICULTY_OPTIONS.map((o) => (
              <option key={o.value} value={o.value}>
                {o.label}
              </option>
            ))}
          </select>
        )}
      </div>
      <div className="form-row">
        <Segmented label="学习方式" value={mode} options={MODE_OPTIONS} onChange={setMode} />
        <label className="toggle">
          <input type="checkbox" checked={done} onChange={(e) => setDone(e.target.checked)} />
          已完成
        </label>
        <span className="spacer" />
        <button className="btn btn-primary" type="submit" disabled={!ready || busy}>
          添加
        </button>
      </div>
      {kind === 'bagu' && (
        <datalist id="bagu-categories">
          {BAGU_CATEGORIES.map((c) => (
            <option key={c} value={c} />
          ))}
        </datalist>
      )}
    </form>
  );
}
