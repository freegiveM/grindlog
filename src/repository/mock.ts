import builtinCatalog from '../../resources/catalog/hot100.json';
import { isDay, logicalDay } from '../lib/date';
import type { CatalogProblem, DaySummary, NewTask, Repository, Task } from './types';

const STORAGE_KEY = 'grindlog.mock.v1';
const BUILTIN = builtinCatalog as CatalogProblem[];
const SEARCH_LIMIT = 200;

interface State {
  nextId: number;
  tasks: Task[];
}

type SubjectFields = Pick<
  Task,
  'frontendId' | 'title' | 'difficulty' | 'category' | 'subject' | 'point'
>;

function required(value: string | undefined, field: string): string {
  const v = value?.trim() ?? '';
  if (!v) throw new Error(`invalid input: ${field} is required`);
  return v;
}

function assertDay(day: string) {
  if (!isDay(day)) throw new Error(`invalid input: day must be YYYY-MM-DD, got \`${day}\``);
}

const subjectKey = (t: SubjectFields) =>
  t.frontendId != null ? `lc:${t.frontendId}` : `bagu:${t.category}|${t.subject}|${t.point}`;

const sameId = (a: string, b: string) => a.trim().toUpperCase() === b.trim().toUpperCase();
const oldestFirst = (a: Task, b: Task) => a.day.localeCompare(b.day) || a.id - b.id;
const newestFirst = (a: Task, b: Task) => -oldestFirst(a, b);

function defaultStorage(): Storage | null {
  return typeof localStorage === 'undefined' ? null : localStorage;
}

function load(storage: Storage | null): State {
  try {
    const raw = storage?.getItem(STORAGE_KEY);
    if (raw) return JSON.parse(raw) as State;
  } catch {
    // Corrupt preview data: start fresh.
  }
  return { nextId: 1, tasks: [] };
}

/**
 * In-memory stand-in for the Rust backend, used for browser preview and tests.
 * Keeps the same semantics: attempt counting, backfill detection, catalog
 * fallback, carry-over and validation.
 */
export function createMockRepository(
  storage: Storage | null = defaultStorage(),
  now: () => Date = () => new Date(),
): Repository {
  const state = load(storage);
  const save = () => storage?.setItem(STORAGE_KEY, JSON.stringify(state));

  /** Problems the user entered win over the built-in list. */
  function ownProblems(): CatalogProblem[] {
    const seen = new Map<string, CatalogProblem>();
    for (const t of state.tasks) {
      if (!t.frontendId || !t.title || seen.has(t.frontendId)) continue;
      seen.set(t.frontendId, {
        frontendId: t.frontendId,
        title: t.title,
        difficulty: t.difficulty,
        tags: [],
      });
    }
    return [...seen.values()];
  }

  function lookup(frontendId: string): CatalogProblem | null {
    const match = (p: CatalogProblem) => sameId(p.frontendId, frontendId);
    return ownProblems().find(match) ?? BUILTIN.find(match) ?? null;
  }

  function subjectFields(input: NewTask): SubjectFields {
    if (input.kind === 'bagu') {
      return {
        frontendId: null,
        title: null,
        difficulty: null,
        category: required(input.category, 'category'),
        subject: required(input.subject, 'subject'),
        point: input.point?.trim() ?? '',
      };
    }
    const frontendId = required(input.frontendId, 'problem id');
    const known = lookup(frontendId);
    const title = input.title?.trim() || known?.title;
    if (!title) throw new Error(`invalid input: unknown problem ${frontendId}, title is required`);
    return {
      frontendId,
      title,
      difficulty: input.difficulty ?? known?.difficulty ?? null,
      category: null,
      subject: null,
      point: null,
    };
  }

  function find(id: number): Task {
    const task = state.tasks.find((t) => t.id === id);
    if (!task) throw new Error('task not found');
    return task;
  }

  function mutate(id: number, change: (t: Task) => void): Task {
    const task = find(id);
    change(task);
    save();
    return structuredClone(task);
  }

  return {
    today: async () => logicalDay(now()),

    tasks: {
      async list(day) {
        assertDay(day);
        return structuredClone(
          state.tasks
            .filter((t) => t.day === day)
            .sort((a, b) => a.sortOrder - b.sortOrder || a.id - b.id),
        );
      },

      async add(input) {
        assertDay(input.day);
        if (input.durationMin != null && input.durationMin < 0) {
          throw new Error('invalid input: duration must not be negative');
        }
        const fields = subjectFields(input);
        const key = subjectKey(fields);
        const stamp = now().toISOString();

        // Problems are shared entities: re-entering a problem updates its title everywhere.
        if (fields.frontendId != null) {
          for (const t of state.tasks) {
            if (t.frontendId !== fields.frontendId) continue;
            t.title = fields.title;
            t.difficulty = fields.difficulty ?? t.difficulty;
          }
        }

        const sameDay = state.tasks.filter((t) => t.day === input.day);
        const task: Task = {
          id: state.nextId++,
          day: input.day,
          kind: input.kind,
          mode: input.mode ?? 'learn',
          status: input.done ? 'done' : 'planned',
          source: input.day < logicalDay(now()) ? 'backfill' : 'planned',
          sortOrder: Math.max(0, ...sameDay.map((t) => t.sortOrder)) + 1,
          completedAt: input.done ? stamp : null,
          ...fields,
          attemptNo: state.tasks.filter((t) => subjectKey(t) === key).length + 1,
          durationMin: input.durationMin ?? null,
          independent: input.independent ?? null,
          note: input.note?.trim() ?? '',
          carriedFrom: null,
        };
        state.tasks.push(task);
        save();
        return structuredClone(task);
      },

      async update(id, edit) {
        if (edit.durationMin != null && edit.durationMin < 0) {
          throw new Error('invalid input: duration must not be negative');
        }
        return mutate(id, (t) => {
          t.mode = edit.mode;
          t.note = edit.note.trim();
          t.durationMin = edit.durationMin;
          t.independent = edit.independent;
        });
      },

      async setStatus(id, status) {
        return mutate(id, (t) => {
          t.status = status;
          t.completedAt = status === 'done' ? now().toISOString() : null;
        });
      },

      async remove(id) {
        find(id);
        state.tasks = state.tasks.filter((t) => t.id !== id);
        save();
      },

      async overdueCount(day) {
        assertDay(day);
        return state.tasks.filter((t) => t.status === 'planned' && t.day < day).length;
      },

      async carryOver(day) {
        assertDay(day);
        const base = Math.max(
          0,
          ...state.tasks.filter((t) => t.day === day).map((t) => t.sortOrder),
        );
        let moved = 0;
        for (const t of state.tasks) {
          if (t.status !== 'planned' || t.day >= day) continue;
          t.carriedFrom ??= t.day;
          t.day = day;
          t.sortOrder += base;
          moved++;
        }
        save();
        return moved;
      },
    },

    catalog: {
      async lookup(frontendId) {
        return structuredClone(lookup(frontendId));
      },

      async search(query, limit = 8) {
        const q = query.trim().toLowerCase();
        if (!q) return [];
        const own = ownProblems();
        const all = [
          ...own,
          ...BUILTIN.filter((p) => !own.some((o) => o.frontendId === p.frontendId)),
        ];
        return structuredClone(
          all
            .filter(
              (p) => p.frontendId.toLowerCase().startsWith(q) || p.title.toLowerCase().includes(q),
            )
            .slice(0, limit),
        );
      },
    },

    history: {
      async month(month) {
        assertDay(`${month}-01`);
        const days = new Map<string, DaySummary>();
        for (const t of state.tasks) {
          if (!t.day.startsWith(`${month}-`)) continue;
          const d = days.get(t.day) ?? { day: t.day, total: 0, done: 0, backfill: false };
          d.total++;
          if (t.status === 'done') {
            d.done++;
            d.backfill ||= t.source === 'backfill';
          }
          days.set(t.day, d);
        }
        return [...days.values()].sort((a, b) => a.day.localeCompare(b.day));
      },

      async search(query) {
        const q = query.trim();
        if (!q) return [];
        const needle = q.toLowerCase();
        const has = (s: string | null) => !!s && s.toLowerCase().includes(needle);
        return structuredClone(
          state.tasks
            .filter(
              (t) =>
                (t.frontendId != null && sameId(t.frontendId, q)) ||
                has(t.title) ||
                has(t.category) ||
                has(t.subject) ||
                has(t.point) ||
                has(t.note),
            )
            .sort(newestFirst)
            .slice(0, SEARCH_LIMIT),
        );
      },

      async related(taskId) {
        const key = subjectKey(find(taskId));
        return structuredClone(state.tasks.filter((t) => subjectKey(t) === key).sort(oldestFirst));
      },
    },
  };
}
