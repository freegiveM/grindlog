import type { Difficulty, Mode, NewTask } from '../../repository';

type DistributiveOmit<T, K extends PropertyKey> = T extends unknown ? Omit<T, K> : never;

/** A parsed quick-entry line; the caller adds the target `day`. */
export type QuickEntry = DistributiveOmit<NewTask, 'day'>;

export type ParseResult = { ok: true; entry: QuickEntry } | { ok: false; error: string };

interface Flags {
  mode?: Mode;
  done: boolean;
  durationMin?: number;
  independent?: boolean;
  difficulty?: Difficulty;
}

const CN_DIGITS = '零一二三四五六七八九十';
const LC_ID = /^((?:LCR\s*)?\d{1,4})(?=\s|$)/i;

const WORDS: Record<string, (f: Flags) => void> = {
  复习: (f) => (f.mode = 'review'),
  新学: (f) => (f.mode = 'learn'),
  初学: (f) => (f.mode = 'learn'),
  独立: (f) => (f.independent = true),
  独立完成: (f) => (f.independent = true),
  题解: (f) => (f.independent = false),
  看题解: (f) => (f.independent = false),
  看了题解: (f) => (f.independent = false),
  计划: (f) => (f.done = false),
  待做: (f) => (f.done = false),
  简单: (f) => (f.difficulty = 'easy'),
  中等: (f) => (f.difficulty = 'medium'),
  困难: (f) => (f.difficulty = 'hard'),
};

/** Consumes a recognised keyword token; returns false for free text. */
function applyFlag(token: string, f: Flags): boolean {
  const word = WORDS[token.toLowerCase()];
  if (word) {
    word(f);
    return true;
  }
  const minutes = /^(\d+)\s*(?:min|m|分钟|分)$/i.exec(token);
  if (minutes) {
    f.durationMin = Number(minutes[1]);
    return true;
  }
  const nth = /^([一二三四五六七八九十\d]+)刷$/.exec(token);
  if (nth) {
    const n = /^\d+$/.test(nth[1]) ? Number(nth[1]) : CN_DIGITS.indexOf(nth[1]);
    f.mode = n > 1 ? 'review' : 'learn';
    return true;
  }
  return false;
}

function splitFlags(text: string, f: Flags): string[] {
  return text
    .split(/\s+/)
    .filter(Boolean)
    .filter((t) => !applyFlag(t, f));
}

const common = (f: Flags) => ({
  mode: f.mode ?? 'learn',
  done: f.done,
  durationMin: f.durationMin ?? null,
  independent: f.independent ?? null,
});

/**
 * One-line entry. Recorded as done unless it contains `计划` / `待做`.
 *
 * - 力扣：`206 二刷 15min 独立 头插法注意 prev` — the title comes from the catalog,
 *   unrecognised words become the note.
 * - 八股：`Redis 持久化 RDB 与 AOF 复习：fork 写时复制` — category, subject, point;
 *   the note follows `:` / `：`.
 */
export function parseQuickEntry(line: string): ParseResult {
  const text = line.trim();
  if (!text) return { ok: false, error: '请输入内容' };
  const flags: Flags = { done: true };

  const id = LC_ID.exec(text);
  if (id) {
    const note = splitFlags(text.slice(id[0].length), flags).join(' ');
    return {
      ok: true,
      entry: {
        kind: 'lc',
        frontendId: id[1].replace(/\s+/g, ' ').toUpperCase(),
        title: '',
        difficulty: flags.difficulty ?? null,
        note,
        ...common(flags),
      },
    };
  }

  const colon = text.search(/[:：]/);
  const head = colon < 0 ? text : text.slice(0, colon);
  const note = colon < 0 ? '' : text.slice(colon + 1).trim();
  const [category, subject, ...point] = splitFlags(head, flags);
  if (!subject) {
    return { ok: false, error: '八股格式：分类 主题 [知识点]，如 “Redis 持久化 RDB”' };
  }
  return {
    ok: true,
    entry: { kind: 'bagu', category, subject, point: point.join(' '), note, ...common(flags) },
  };
}
