import { isDay, logicalDay } from '../lib/date';
import type { NewTask, Repository, Task } from './types';

const STORAGE_KEY = 'grindlog.mock.v1';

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

function subjectFields(input: NewTask): SubjectFields {
  return input.kind === 'lc'
    ? {
        frontendId: required(input.frontendId, 'problem id'),
        title: required(input.title, 'title'),
        difficulty: input.difficulty ?? null,
        category: null,
        subject: null,
        point: null,
      }
    : {
        frontendId: null,
        title: null,
        difficulty: null,
        category: required(input.category, 'category'),
        subject: required(input.subject, 'subject'),
        point: input.point?.trim() ?? '',
      };
}

const subjectKey = (t: SubjectFields) =>
  t.frontendId != null ? `lc:${t.frontendId}` : `bagu:${t.category}|${t.subject}|${t.point}`;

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
 * Keeps the same semantics: attempt counting, backfill detection, validation.
 */
export function createMockRepository(
  storage: Storage | null = defaultStorage(),
  now: () => Date = () => new Date(),
): Repository {
  const state = load(storage);
  const save = () => storage?.setItem(STORAGE_KEY, JSON.stringify(state));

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
          durationMin: null,
          independent: null,
          note: input.note?.trim() ?? '',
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
    },
  };
}
