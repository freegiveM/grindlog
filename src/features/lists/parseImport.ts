import type { Difficulty, ImportItem } from '../../repository';

export type ImportResult = { ok: true; items: ImportItem[] } | { ok: false; error: string };

const DIFFICULTIES: Record<string, Difficulty> = {
  easy: 'easy',
  medium: 'medium',
  hard: 'hard',
  简单: 'easy',
  中等: 'medium',
  困难: 'hard',
};

/** `206. 反转链表`, `146 LRU 缓存`, `LCR 001 两数相除`, `206`. */
const ENTRY = /^((?:LCR\s*)?\d{1,4})(?:[.:：、\s]*(\D.*))?$/i;
/** `1, 2, 3` or `1 2 3`. */
const ID_ROW = /^[\d\s,，、]+$/;

const normId = (id: string) => id.trim().replace(/\s+/g, ' ').toUpperCase();

function finish(items: ImportItem[]): ImportResult {
  const seen = new Set<string>();
  const unique: ImportItem[] = [];
  for (const item of items) {
    if (!item.frontendId) return { ok: false, error: '存在空题号' };
    if (seen.has(item.frontendId)) continue;
    seen.add(item.frontendId);
    unique.push(item);
  }
  return unique.length ? { ok: true, items: unique } : { ok: false, error: '没有识别到题号' };
}

function fromJson(text: string): ImportResult {
  let data: unknown;
  try {
    data = JSON.parse(text);
  } catch {
    return { ok: false, error: 'JSON 格式不正确' };
  }
  const nested =
    data && typeof data === 'object' && !Array.isArray(data)
      ? (data as { items?: unknown }).items
      : data;
  if (!Array.isArray(nested)) return { ok: false, error: 'JSON 需为数组，或包含 items 数组' };

  const items: ImportItem[] = [];
  for (const [i, raw] of nested.entries()) {
    if (typeof raw === 'number' || typeof raw === 'string') {
      items.push({ frontendId: normId(String(raw)) });
      continue;
    }
    const o = raw && typeof raw === 'object' ? (raw as Record<string, unknown>) : {};
    const id = o.frontendId ?? o.questionFrontendId ?? o.id;
    if (typeof id !== 'string' && typeof id !== 'number') {
      return { ok: false, error: `第 ${i + 1} 项缺少题号` };
    }
    const title = typeof o.title === 'string' ? o.title.trim() : '';
    const difficulty =
      typeof o.difficulty === 'string'
        ? DIFFICULTIES[o.difficulty.trim().toLowerCase()]
        : undefined;
    items.push({
      frontendId: normId(String(id)),
      ...(title ? { title } : {}),
      ...(difficulty ? { difficulty } : {}),
    });
  }
  return finish(items);
}

function fromText(text: string): ImportResult {
  const items: ImportItem[] = [];
  for (const [i, raw] of text.split(/\r?\n/).entries()) {
    const line = raw.trim();
    if (!line || line.startsWith('#')) continue;
    if (ID_ROW.test(line)) {
      for (const id of line.split(/[\s,，、]+/).filter(Boolean)) items.push({ frontendId: id });
      continue;
    }
    const m = ENTRY.exec(line);
    if (!m) return { ok: false, error: `第 ${i + 1} 行无法识别：${line}` };
    const title = m[2]?.trim();
    items.push({ frontendId: normId(m[1]), ...(title ? { title } : {}) });
  }
  return finish(items);
}

/**
 * Pasted problem list. Either one problem per line (`206. 反转链表`, a bare
 * id, or `1, 2, 3`), or JSON: an array of ids / `{ frontendId, title?, difficulty? }`,
 * optionally wrapped as `{ items: [...] }`. Lines starting with `#` are comments.
 */
export function parseImport(text: string): ImportResult {
  const t = text.trim();
  if (!t) return { ok: false, error: '请粘贴题目列表' };
  return t.startsWith('[') || t.startsWith('{') ? fromJson(t) : fromText(t);
}
