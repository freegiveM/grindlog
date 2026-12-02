// Data contracts shared by every Repository implementation.
// Field names mirror the Rust views (camelCase over IPC).

export type Kind = 'lc' | 'bagu';
export type Mode = 'learn' | 'review';
export type Status = 'planned' | 'done' | 'skipped';
export type Difficulty = 'easy' | 'medium' | 'hard';

export interface Task {
  id: number;
  day: string;
  kind: Kind;
  mode: Mode;
  status: Status;
  source: 'planned' | 'backfill';
  sortOrder: number;
  completedAt: string | null;
  frontendId: string | null;
  title: string | null;
  difficulty: Difficulty | null;
  category: string | null;
  subject: string | null;
  point: string | null;
  attemptNo: number;
  durationMin: number | null;
  independent: boolean | null;
  note: string;
  /** Original day of a task that was carried over. */
  carriedFrom: string | null;
}

export type Subject =
  /** An empty `title` is filled from the problem catalog. */
  | { kind: 'lc'; frontendId: string; title?: string; difficulty?: Difficulty | null }
  | { kind: 'bagu'; category: string; subject: string; point?: string };

export type NewTask = Subject & {
  day: string;
  mode?: Mode;
  note?: string;
  /** Record as already completed (quick check-in / backfill). */
  done?: boolean;
  durationMin?: number | null;
  independent?: boolean | null;
};

export interface TaskEdit {
  mode: Mode;
  note: string;
  durationMin: number | null;
  independent: boolean | null;
}

export interface CatalogProblem {
  frontendId: string;
  title: string;
  difficulty: Difficulty | null;
  tags: string[];
}

export interface DaySummary {
  day: string;
  total: number;
  done: number;
  /** At least one completed task was backfilled. */
  backfill: boolean;
}

export interface TaskRepository {
  list(day: string): Promise<Task[]>;
  add(input: NewTask): Promise<Task>;
  update(id: number, edit: TaskEdit): Promise<Task>;
  setStatus(id: number, status: Status): Promise<Task>;
  remove(id: number): Promise<void>;
  /** Unfinished tasks scheduled before `day`. */
  overdueCount(day: string): Promise<number>;
  /** Moves unfinished earlier tasks onto `day`; resolves to how many moved. */
  carryOver(day: string): Promise<number>;
}

export interface CatalogRepository {
  lookup(frontendId: string): Promise<CatalogProblem | null>;
  search(query: string, limit?: number): Promise<CatalogProblem[]>;
}

export interface HistoryRepository {
  /** Per-day totals of a month (`YYYY-MM`); days without tasks are omitted. */
  month(month: string): Promise<DaySummary[]>;
  search(query: string): Promise<Task[]>;
  /** Every record of the same problem / topic, oldest first. */
  related(taskId: number): Promise<Task[]>;
}

/** Split by domain; new domains (reviews, insights…) are added as fields. */
export interface Repository {
  today(): Promise<string>;
  tasks: TaskRepository;
  catalog: CatalogRepository;
  history: HistoryRepository;
}
