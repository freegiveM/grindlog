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
  /** Due day of the open review of this problem / topic. */
  reviewDue: string | null;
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

/** A problem / topic queued for review on `dueDay`. */
export interface Review {
  id: number;
  kind: Kind;
  frontendId: string | null;
  title: string | null;
  difficulty: Difficulty | null;
  category: string | null;
  subject: string | null;
  point: string | null;
  dueDay: string;
  doneAt: string | null;
  createdFromTaskId: number | null;
  /** Latest day the subject was completed. */
  lastDay: string | null;
  doneCount: number;
  /** Most recent non-empty note on the subject. */
  lastNote: string;
}

/** A problem list with progress: `done` problems have a completed task. */
export interface ProblemList {
  id: number;
  name: string;
  description: string;
  total: number;
  done: number;
}

export interface ProblemListItem {
  frontendId: string;
  title: string;
  difficulty: Difficulty | null;
  doneCount: number;
  lastDay: string | null;
  /** An unfinished task on this problem exists. */
  planned: boolean;
}

/** A missing `title` is filled from the catalog. */
export interface ImportItem {
  frontendId: string;
  title?: string;
  difficulty?: Difficulty | null;
}

export interface NewList {
  name: string;
  description?: string;
  items: ImportItem[];
}

export interface Count {
  key: string;
  count: number;
}

export interface WeekCount {
  /** Monday of the week. */
  weekStart: string;
  lc: number;
  bagu: number;
}

export interface StatsOverview {
  /** Consecutive check-in days ending today (or yesterday while today is open). */
  currentStreak: number;
  bestStreak: number;
  activeDays: number;
  doneTotal: number;
  problemsSolved: number;
  topicsStudied: number;
  /** Distinct solved problems per difficulty (`unknown` when unset). */
  byDifficulty: Count[];
  /** Distinct solved problems per catalog tag, top first. */
  byTag: Count[];
  /** Completed interview-prep records per category. */
  byCategory: Count[];
  /** Last 12 weeks, oldest first. */
  weekly: WeekCount[];
}

export type Theme = 'system' | 'light' | 'dark';

export interface Settings {
  /** `HH:MM`; earlier times count as the previous day. */
  dayCutoff: string;
  closeToTray: boolean;
  quickShortcut: string;
  backupKeep: number;
  lastBackupAt: string | null;
  theme: Theme;
  reminderEnabled: boolean;
  /** `HH:MM`, local time. */
  reminderTime: string;
  /** Half-life of the galaxy frequency score, in days. */
  halfLifeDays: number;
}

export type SettingsPatch = Partial<Omit<Settings, 'lastBackupAt'>>;

export type LlmState = 'disabled' | 'unconfigured' | 'ready';

/** Read-only, from environment / .env; never contains the API key. */
export interface LlmStatus {
  state: LlmState;
  baseUrl: string;
  model: string;
  maxCallsPerDay: number;
  callsToday: number;
}

/** Desktop only. */
export interface AppInfo {
  version: string;
  dbFile: string;
  backupDir: string;
}

export interface BackupInfo {
  name: string;
  path: string;
  size: number;
}

export interface ImportSummary {
  tasks: number;
  problems: number;
  reviews: number;
  lists: number;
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

export interface ReviewRepository {
  /** Open reviews, earliest due first. */
  list(): Promise<Review[]>;
  /** Queues the task's subject for `dueDay`, moving an existing open review. */
  schedule(taskId: number, dueDay: string): Promise<Review>;
  reschedule(id: number, dueDay: string): Promise<Review>;
  /** Closes a review; `nextDue` queues the next round. */
  complete(id: number, nextDue: string | null): Promise<void>;
  remove(id: number): Promise<void>;
}

export interface ListRepository {
  list(): Promise<ProblemList[]>;
  /** Problems of a list in order, with per-problem progress. */
  items(listId: number): Promise<ProblemListItem[]>;
  /** Imports a list; fails as a whole if a problem is unknown and untitled. */
  create(input: NewList): Promise<ProblemList>;
  remove(id: number): Promise<void>;
}

export interface StatsRepository {
  overview(): Promise<StatsOverview>;
  /** Per-day totals of a year; days without tasks are omitted. */
  year(year: number): Promise<DaySummary[]>;
}

export type GalaxyDim = 'bagu_subject' | 'bagu_point' | 'lc_pattern';

/** One star: a bagu subject / point or a LeetCode pattern. */
export interface GalaxyNode {
  key: string;
  label: string;
  /** Colour group: bagu category or pattern family. */
  group: string;
  /** Time-decayed frequency score. */
  score: number;
  count: number;
  lastDay: string | null;
}

export interface GalaxyDetail {
  count: number;
  learnCount: number;
  reviewCount: number;
  firstDay: string | null;
  lastDay: string | null;
  /** Earliest open review of the problems / topics behind the star. */
  nextReview: string | null;
  /** Newest first. */
  recent: Task[];
}

export interface GalaxyRepository {
  /** Largest score first; windowDays is 30, 90 or null for all time. */
  nodes(dim: GalaxyDim, windowDays: number | null): Promise<GalaxyNode[]>;
  detail(dim: GalaxyDim, key: string): Promise<GalaxyDetail>;
}

export interface SettingsRepository {
  get(): Promise<Settings>;
  /** Validates every field first; nothing is saved if one is invalid. */
  update(patch: SettingsPatch): Promise<Settings>;
  /** `null` in the browser preview. */
  info(): Promise<AppInfo | null>;
  /** Sends a sample notification; desktop only. */
  testReminder(): Promise<void>;
  /** `null` in the browser preview, which never calls an LLM. */
  llmStatus(): Promise<LlmStatus | null>;
}

/** Backups and file transfer; desktop only except `backups`. */
export interface DataRepository {
  /** Newest first. */
  backups(): Promise<BackupInfo[]>;
  backupNow(): Promise<BackupInfo[]>;
  exportTo(path: string): Promise<void>;
  exportCsv(path: string): Promise<void>;
  /** Records between `from` and `to` (inclusive); `null` means unbounded. */
  exportMarkdown(path: string, from: string | null, to: string | null): Promise<void>;
  /** Replaces all data with the file's, after an automatic backup. */
  importFrom(path: string): Promise<ImportSummary>;
}

/** Mirrors `sync::engine::Status`. */
export type SyncStage = 'off' | 'needs_create' | 'needs_unlock' | 'on';

export interface SyncStatus {
  stage: SyncStage;
  serverUrl: string | null;
  deviceId: string | null;
  deviceName: string | null;
  lastSyncAt: string | null;
  lastError: string | null;
  /** Local changes not yet uploaded. */
  pending: number;
}

export interface SyncReport {
  pushed: number;
  pulled: number;
  applied: number;
  conflicts: number;
  skipped: number;
}

export interface SyncPairing {
  code: string;
  expiresAt: string;
}

/** Optional E2E-encrypted sync with a self-hosted server; desktop only except `status`. */
export interface SyncRepository {
  status(): Promise<SyncStatus>;
  /** Exchanges an enroll or pairing code; resolves to the next stage. */
  connect(serverUrl: string, code: string, deviceName: string | null): Promise<SyncStage>;
  /** First device; resolves to the recovery code, shown once. */
  createKey(passphrase: string): Promise<string>;
  unlock(passphrase: string): Promise<void>;
  syncNow(): Promise<SyncReport>;
  addDevice(): Promise<SyncPairing>;
  /** Forgets the server and credentials; local data stays. */
  disable(): Promise<void>;
}

/** Split by domain; new domains (insights…) are added as fields. */
export interface Repository {
  today(): Promise<string>;
  tasks: TaskRepository;
  catalog: CatalogRepository;
  history: HistoryRepository;
  reviews: ReviewRepository;
  lists: ListRepository;
  settings: SettingsRepository;
  data: DataRepository;
  stats: StatsRepository;
  galaxy: GalaxyRepository;
  sync: SyncRepository;
}
