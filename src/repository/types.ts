// Data contracts shared by every Repository implementation.
// Field names mirror the Rust `TaskView` (camelCase over IPC).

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
}

export type Subject =
  | { kind: 'lc'; frontendId: string; title: string; difficulty?: Difficulty | null }
  | { kind: 'bagu'; category: string; subject: string; point?: string };

export type NewTask = Subject & {
  day: string;
  mode?: Mode;
  note?: string;
  /** Record as already completed (quick check-in / backfill). */
  done?: boolean;
};

export interface TaskEdit {
  mode: Mode;
  note: string;
  durationMin: number | null;
  independent: boolean | null;
}

export interface TaskRepository {
  list(day: string): Promise<Task[]>;
  add(input: NewTask): Promise<Task>;
  update(id: number, edit: TaskEdit): Promise<Task>;
  setStatus(id: number, status: Status): Promise<Task>;
  remove(id: number): Promise<void>;
}

/** Split by domain; new domains (history, reviews, insights…) are added as fields. */
export interface Repository {
  today(): Promise<string>;
  tasks: TaskRepository;
}
