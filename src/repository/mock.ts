import builtinCatalog from '../../resources/catalog/hot100.json';
import { addDays, diffDays, isDay, logicalDay, parseDay } from '../lib/date';
import type {
  CatalogProblem,
  Count,
  DaySummary,
  NewTask,
  ProblemList,
  Repository,
  Review,
  Settings,
  StatsOverview,
  Task,
} from './types';
import { createMockGalaxy } from './mockGalaxy';

const STORAGE_KEY = 'grindlog.mock.v1';
const BUILTIN = builtinCatalog as CatalogProblem[];
const SEARCH_LIMIT = 200;
const DEFAULT_SETTINGS: Settings = {
  dayCutoff: '04:00',
  closeToTray: true,
  quickShortcut: 'Alt+Shift+G',
  backupKeep: 7,
  lastBackupAt: null,
  theme: 'system',
  reminderEnabled: false,
  reminderTime: '21:30',
  halfLifeDays: 30,
};
const THEMES = ['system', 'light', 'dark'] as const;
const STAT_WEEKS = 12;
const TOP_TAGS = 12;
const byCount = (a: Count, b: Count) => b.count - a.count || a.key.localeCompare(b.key);

function tally(keys: Iterable<string>): Count[] {
  const m = new Map<string, number>();
  for (const k of keys) m.set(k, (m.get(k) ?? 0) + 1);
  return [...m].map(([key, count]) => ({ key, count })).sort(byCount);
}
const CUTOFF = /^([01]?\d|2[0-3]):([0-5]\d)$/;
const DESKTOP_ONLY = '浏览器预览不支持该操作，请在桌面端使用';
const BUILTIN_LIST = { name: '力扣热题 100', description: '内置题单，离线可用' };

type SubjectFields = Pick<
  Task,
  'frontendId' | 'title' | 'difficulty' | 'category' | 'subject' | 'point'
>;

interface MockReview {
  id: number;
  kind: Task['kind'];
  key: string;
  fields: SubjectFields;
  dueDay: string;
  doneAt: string | null;
  createdFromTaskId: number | null;
}

interface MockList {
  id: number;
  name: string;
  description: string;
  items: CatalogProblem[];
}

interface State {
  nextId: number;
  tasks: Task[];
  nextReviewId: number;
  reviews: MockReview[];
  nextListId: number;
  lists: MockList[];
  /** The built-in list was created once; deleting it is permanent. */
  listsSeeded: boolean;
  settings: Settings;
}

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

const pickFields = (t: SubjectFields): SubjectFields => ({
  frontendId: t.frontendId,
  title: t.title,
  difficulty: t.difficulty,
  category: t.category,
  subject: t.subject,
  point: t.point,
});

const sameId = (a: string, b: string) => a.trim().toUpperCase() === b.trim().toUpperCase();
const oldestFirst = (a: Task, b: Task) => a.day.localeCompare(b.day) || a.id - b.id;
const newestFirst = (a: Task, b: Task) => -oldestFirst(a, b);

function defaultStorage(): Storage | null {
  return typeof localStorage === 'undefined' ? null : localStorage;
}

function load(storage: Storage | null): State {
  try {
    const raw = storage?.getItem(STORAGE_KEY);
    if (raw) {
      const s = JSON.parse(raw) as Partial<State>;
      return {
        nextId: s.nextId ?? 1,
        tasks: s.tasks ?? [],
        nextReviewId: s.nextReviewId ?? 1,
        reviews: s.reviews ?? [],
        nextListId: s.nextListId ?? 1,
        lists: s.lists ?? [],
        listsSeeded: s.listsSeeded ?? false,
        settings: { ...DEFAULT_SETTINGS, ...s.settings },
      };
    }
  } catch {
    // Corrupt preview data: start fresh.
  }
  return {
    nextId: 1,
    tasks: [],
    nextReviewId: 1,
    reviews: [],
    nextListId: 1,
    lists: [],
    listsSeeded: false,
    settings: { ...DEFAULT_SETTINGS },
  };
}

/**
 * In-memory stand-in for the Rust backend, used for browser preview and tests.
 * Keeps the same semantics: attempt counting, backfill detection, catalog
 * fallback, carry-over, review settling and validation.
 */
export function createMockRepository(
  storage: Storage | null = defaultStorage(),
  now: () => Date = () => new Date(),
): Repository {
  const state = load(storage);
  const save = () => storage?.setItem(STORAGE_KEY, JSON.stringify(state));

  if (!state.listsSeeded) {
    state.lists.push({ id: state.nextListId++, ...BUILTIN_LIST, items: structuredClone(BUILTIN) });
    state.listsSeeded = true;
  }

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

  function reviewDue(t: Task): string | null {
    const key = subjectKey(t);
    const due = state.reviews
      .filter((r) => !r.doneAt && r.key === key)
      .map((r) => r.dueDay)
      .sort();
    return due[0] ?? null;
  }

  /** Detached copy with derived fields filled in. */
  const out = (t: Task): Task => ({ ...structuredClone(t), reviewDue: reviewDue(t) });

  function reviewView(r: MockReview): Review {
    const same = state.tasks.filter((t) => subjectKey(t) === r.key).sort(oldestFirst);
    const done = same.filter((t) => t.status === 'done');
    const noted = same.filter((t) => t.note);
    return {
      id: r.id,
      kind: r.kind,
      ...structuredClone(r.fields),
      dueDay: r.dueDay,
      doneAt: r.doneAt,
      createdFromTaskId: r.createdFromTaskId,
      lastDay: done.length ? done[done.length - 1].day : null,
      doneCount: done.length,
      lastNote: noted.length ? noted[noted.length - 1].note : '',
    };
  }

  function openReview(id: number): MockReview {
    const review = state.reviews.find((r) => r.id === id && !r.doneAt);
    if (!review) throw new Error('review not found');
    return review;
  }

  /** Finishing a subject on or after its due day settles the open review. */
  function settle(t: Task) {
    if (t.status !== 'done') return;
    const key = subjectKey(t);
    for (const r of state.reviews) {
      if (!r.doneAt && r.key === key && t.day >= r.dueDay) r.doneAt = now().toISOString();
    }
  }

  const doneOn = (frontendId: string) =>
    state.tasks.filter(
      (t) => t.frontendId != null && sameId(t.frontendId, frontendId) && t.status === 'done',
    );

  function listSummary(l: MockList): ProblemList {
    return {
      id: l.id,
      name: l.name,
      description: l.description,
      total: l.items.length,
      done: l.items.filter((p) => doneOn(p.frontendId).length > 0).length,
    };
  }

  function findList(id: number): MockList {
    const list = state.lists.find((l) => l.id === id);
    if (!list) throw new Error('problem list not found');
    return list;
  }

  const today = () => logicalDay(now(), state.settings.dayCutoff);

  function daySummaries(prefix: string): DaySummary[] {
    const days = new Map<string, DaySummary>();
    for (const t of state.tasks) {
      if (!t.day.startsWith(`${prefix}-`)) continue;
      const d = days.get(t.day) ?? { day: t.day, total: 0, done: 0, backfill: false };
      d.total++;
      if (t.status === 'done') {
        d.done++;
        d.backfill ||= t.source === 'backfill';
      }
      days.set(t.day, d);
    }
    return [...days.values()].sort((a, b) => a.day.localeCompare(b.day));
  }

  function overview(): StatsOverview {
    const t = today();
    const done = state.tasks.filter((x) => x.status === 'done');
    const allDays = [...new Set(done.map((x) => x.day))].sort();
    let best = 0;
    let run = 0;
    let prev: string | null = null;
    for (const d of allDays.filter((d) => d <= t)) {
      run = prev && diffDays(d, prev) === 1 ? run + 1 : 1;
      best = Math.max(best, run);
      prev = d;
    }
    const set = new Set(allDays);
    let current = 0;
    for (let d = set.has(t) ? t : addDays(t, -1); set.has(d); d = addDays(d, -1)) current++;

    const start = addDays(t, -((parseDay(t).getDay() + 6) % 7) - 7 * (STAT_WEEKS - 1));
    const weekly = Array.from({ length: STAT_WEEKS }, (_, i) => ({
      weekStart: addDays(start, 7 * i),
      lc: 0,
      bagu: 0,
    }));
    for (const x of done) {
      const week = weekly[Math.floor(diffDays(x.day, start) / 7)];
      if (x.day >= start && week) week[x.kind]++;
    }

    const solved = new Map<string, Task>();
    for (const x of done) if (x.kind === 'lc' && x.frontendId) solved.set(x.frontendId, x);
    const topics = new Set(done.filter((x) => x.kind === 'bagu').map((x) => subjectKey(x)));
    const tags = [...solved.keys()].flatMap(
      (id) => BUILTIN.find((p) => sameId(p.frontendId, id))?.tags ?? [],
    );
    return {
      currentStreak: current,
      bestStreak: best,
      activeDays: allDays.length,
      doneTotal: done.length,
      problemsSolved: solved.size,
      topicsStudied: topics.size,
      byDifficulty: tally([...solved.values()].map((x) => x.difficulty ?? 'unknown')),
      byTag: tally(tags).slice(0, TOP_TAGS),
      byCategory: tally(done.filter((x) => x.kind === 'bagu').map((x) => x.category ?? '')),
      weekly,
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
    return out(task);
  }

  return {
    today: async () => today(),

    tasks: {
      async list(day) {
        assertDay(day);
        return state.tasks
          .filter((t) => t.day === day)
          .sort((a, b) => a.sortOrder - b.sortOrder || a.id - b.id)
          .map(out);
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
          for (const r of state.reviews) {
            if (r.key === key) r.fields = { ...r.fields, title: fields.title };
          }
        }

        const sameDay = state.tasks.filter((t) => t.day === input.day);
        const task: Task = {
          id: state.nextId++,
          day: input.day,
          kind: input.kind,
          mode: input.mode ?? 'learn',
          status: input.done ? 'done' : 'planned',
          source: input.day < today() ? 'backfill' : 'planned',
          sortOrder: Math.max(0, ...sameDay.map((t) => t.sortOrder)) + 1,
          completedAt: input.done ? stamp : null,
          ...fields,
          attemptNo: state.tasks.filter((t) => subjectKey(t) === key).length + 1,
          durationMin: input.durationMin ?? null,
          independent: input.independent ?? null,
          note: input.note?.trim() ?? '',
          carriedFrom: null,
          reviewDue: null,
        };
        state.tasks.push(task);
        settle(task);
        save();
        return out(task);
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
          settle(t);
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
        return daySummaries(month);
      },

      async search(query) {
        const q = query.trim();
        if (!q) return [];
        const needle = q.toLowerCase();
        const has = (s: string | null) => !!s && s.toLowerCase().includes(needle);
        return state.tasks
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
          .slice(0, SEARCH_LIMIT)
          .map(out);
      },

      async related(taskId) {
        const key = subjectKey(find(taskId));
        return state.tasks
          .filter((t) => subjectKey(t) === key)
          .sort(oldestFirst)
          .map(out);
      },
    },

    lists: {
      async list() {
        return state.lists.map(listSummary);
      },

      async items(listId) {
        return findList(listId).items.map((p) => {
          const done = doneOn(p.frontendId).sort(oldestFirst);
          return {
            frontendId: p.frontendId,
            title: lookup(p.frontendId)?.title ?? p.title,
            difficulty: p.difficulty,
            doneCount: done.length,
            lastDay: done.length ? done[done.length - 1].day : null,
            planned: state.tasks.some(
              (t) =>
                t.frontendId != null &&
                sameId(t.frontendId, p.frontendId) &&
                t.status === 'planned',
            ),
          };
        });
      },

      async create(input) {
        const name = required(input.name, 'list name');
        if (state.lists.some((l) => l.name === name)) {
          throw new Error(`invalid input: list \`${name}\` already exists`);
        }
        const items: CatalogProblem[] = [];
        for (const item of input.items) {
          const frontendId = required(item.frontendId, 'problem id');
          if (items.some((p) => sameId(p.frontendId, frontendId))) continue;
          const known = lookup(frontendId);
          const title = item.title?.trim() || known?.title;
          if (!title) {
            throw new Error(`invalid input: unknown problem ${frontendId}, title is required`);
          }
          items.push({
            frontendId,
            title,
            difficulty: item.difficulty ?? known?.difficulty ?? null,
            tags: known?.tags ?? [],
          });
        }
        if (!items.length) throw new Error('invalid input: list has no problems');
        const list = {
          id: state.nextListId++,
          name,
          description: input.description?.trim() ?? '',
          items,
        };
        state.lists.push(list);
        save();
        return listSummary(list);
      },

      async remove(id) {
        findList(id);
        state.lists = state.lists.filter((l) => l.id !== id);
        save();
      },
    },

    galaxy: createMockGalaxy(
      () => state.tasks,
      () => state.settings.halfLifeDays,
      now,
    ),

    stats: {
      async overview() {
        return overview();
      },

      async year(year) {
        if (!Number.isInteger(year) || year < 1970 || year > 9999) {
          throw new Error(`invalid input: year out of range: ${year}`);
        }
        return daySummaries(String(year));
      },
    },

    settings: {
      async get() {
        return { ...state.settings };
      },

      async update(patch) {
        const next = { ...state.settings };
        if (patch.dayCutoff != null) {
          const m = CUTOFF.exec(patch.dayCutoff.trim());
          if (!m)
            throw new Error(`invalid input: day cutoff must be HH:MM, got \`${patch.dayCutoff}\``);
          next.dayCutoff = `${m[1].padStart(2, '0')}:${m[2]}`;
        }
        if (patch.closeToTray != null) next.closeToTray = patch.closeToTray;
        if (patch.quickShortcut != null) {
          next.quickShortcut = required(patch.quickShortcut, 'shortcut');
        }
        if (patch.backupKeep != null) {
          const n = patch.backupKeep;
          if (!Number.isInteger(n) || n < 1 || n > 100) {
            throw new Error('invalid input: backup count must be between 1 and 100');
          }
          next.backupKeep = n;
        }
        if (patch.theme != null) {
          if (!THEMES.includes(patch.theme)) {
            throw new Error(`invalid input: unknown theme \`${patch.theme}\``);
          }
          next.theme = patch.theme;
        }
        if (patch.reminderEnabled != null) next.reminderEnabled = patch.reminderEnabled;
        if (patch.reminderTime != null) {
          const m = CUTOFF.exec(patch.reminderTime.trim());
          if (!m) throw new Error(`invalid input: reminder time must be HH:MM`);
          next.reminderTime = `${m[1].padStart(2, '0')}:${m[2]}`;
        }
        if (patch.halfLifeDays != null) {
          const d = patch.halfLifeDays;
          if (!Number.isFinite(d) || d < 1 || d > 3650) {
            throw new Error('invalid input: half-life must be between 1 and 3650 days');
          }
          next.halfLifeDays = d;
        }
        state.settings = next;
        save();
        return { ...next };
      },

      async info() {
        return null;
      },

      async llmStatus() {
        return null;
      },
      async testReminder() {
        throw new Error(DESKTOP_ONLY);
      },
    },

    data: {
      async backups() {
        return [];
      },
      async backupNow() {
        throw new Error(DESKTOP_ONLY);
      },
      async exportTo() {
        throw new Error(DESKTOP_ONLY);
      },
      async exportCsv() {
        throw new Error(DESKTOP_ONLY);
      },
      async exportMarkdown() {
        throw new Error(DESKTOP_ONLY);
      },
      async importFrom() {
        throw new Error(DESKTOP_ONLY);
      },
    },

    sync: {
      async status() {
        return {
          stage: 'off',
          serverUrl: null,
          deviceId: null,
          deviceName: null,
          lastSyncAt: null,
          lastError: null,
          pending: 0,
        };
      },
      async connect() {
        throw new Error(DESKTOP_ONLY);
      },
      async createKey() {
        throw new Error(DESKTOP_ONLY);
      },
      async unlock() {
        throw new Error(DESKTOP_ONLY);
      },
      async syncNow() {
        throw new Error(DESKTOP_ONLY);
      },
      async addDevice() {
        throw new Error(DESKTOP_ONLY);
      },
      async disable() {
        throw new Error(DESKTOP_ONLY);
      },
    },

    reviews: {
      async list() {
        return state.reviews
          .filter((r) => !r.doneAt)
          .sort((a, b) => a.dueDay.localeCompare(b.dueDay) || a.id - b.id)
          .map(reviewView);
      },

      async schedule(taskId, dueDay) {
        assertDay(dueDay);
        const task = find(taskId);
        const key = subjectKey(task);
        let review = state.reviews.find((r) => !r.doneAt && r.key === key);
        if (review) {
          review.dueDay = dueDay;
        } else {
          review = {
            id: state.nextReviewId++,
            kind: task.kind,
            key,
            fields: pickFields(task),
            dueDay,
            doneAt: null,
            createdFromTaskId: task.id,
          };
          state.reviews.push(review);
        }
        save();
        return reviewView(review);
      },

      async reschedule(id, dueDay) {
        assertDay(dueDay);
        const review = openReview(id);
        review.dueDay = dueDay;
        save();
        return reviewView(review);
      },

      async complete(id, nextDue) {
        if (nextDue != null) assertDay(nextDue);
        const review = openReview(id);
        review.doneAt = now().toISOString();
        if (nextDue != null) {
          state.reviews.push({
            ...structuredClone(review),
            id: state.nextReviewId++,
            dueDay: nextDue,
            doneAt: null,
          });
        }
        save();
      },

      async remove(id) {
        if (!state.reviews.some((r) => r.id === id)) throw new Error('review not found');
        state.reviews = state.reviews.filter((r) => r.id !== id);
        save();
      },
    },
  };
}
