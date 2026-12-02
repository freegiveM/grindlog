-- Grindlog schema v1. See docs/data-model.md.
-- Timestamps: UTC ISO 8601 text. `day` / `due_day`: local logical date YYYY-MM-DD.

CREATE TABLE meta (
  key   TEXT PRIMARY KEY,
  value TEXT NOT NULL
);

CREATE TABLE problems (
  id          INTEGER PRIMARY KEY,
  frontend_id TEXT NOT NULL UNIQUE,
  title       TEXT NOT NULL,
  difficulty  TEXT CHECK (difficulty IN ('easy', 'medium', 'hard')),
  tags        TEXT NOT NULL DEFAULT '[]',
  url         TEXT,
  created_at  TEXT NOT NULL
);

CREATE TABLE topics (
  id          INTEGER PRIMARY KEY,
  category    TEXT NOT NULL,
  subject     TEXT NOT NULL,
  point       TEXT NOT NULL DEFAULT '',
  merged_into INTEGER REFERENCES topics(id),
  created_at  TEXT NOT NULL,
  UNIQUE (category, subject, point)
);

CREATE TABLE tasks (
  id           INTEGER PRIMARY KEY,
  day          TEXT NOT NULL,
  kind         TEXT NOT NULL CHECK (kind IN ('lc', 'bagu')),
  problem_id   INTEGER REFERENCES problems(id),
  topic_id     INTEGER REFERENCES topics(id),
  raw_text     TEXT,
  mode         TEXT NOT NULL DEFAULT 'learn' CHECK (mode IN ('learn', 'review')),
  status       TEXT NOT NULL DEFAULT 'planned' CHECK (status IN ('planned', 'done', 'skipped')),
  source       TEXT NOT NULL DEFAULT 'planned' CHECK (source IN ('planned', 'backfill')),
  carried_from TEXT,
  sort_order   INTEGER NOT NULL DEFAULT 0,
  completed_at TEXT,
  created_at   TEXT NOT NULL,
  updated_at   TEXT NOT NULL,
  deleted_at   TEXT,
  CHECK ((kind = 'lc' AND problem_id IS NOT NULL) OR (kind = 'bagu' AND topic_id IS NOT NULL))
);

CREATE TABLE attempts (
  id           INTEGER PRIMARY KEY,
  task_id      INTEGER NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
  attempt_no   INTEGER NOT NULL DEFAULT 1,
  duration_min INTEGER,
  independent  INTEGER CHECK (independent IN (0, 1)),
  note         TEXT NOT NULL DEFAULT '',
  created_at   TEXT NOT NULL
);

CREATE TABLE reviews (
  id                   INTEGER PRIMARY KEY,
  kind                 TEXT NOT NULL CHECK (kind IN ('lc', 'bagu')),
  problem_id           INTEGER REFERENCES problems(id),
  topic_id             INTEGER REFERENCES topics(id),
  due_day              TEXT NOT NULL,
  done_at              TEXT,
  created_from_task_id INTEGER REFERENCES tasks(id)
);

CREATE TABLE topic_aliases (
  category   TEXT NOT NULL,
  alias_key  TEXT NOT NULL,
  topic_id   INTEGER NOT NULL REFERENCES topics(id),
  source     TEXT NOT NULL CHECK (source IN ('rule', 'llm', 'manual', 'merge')),
  created_at TEXT NOT NULL,
  PRIMARY KEY (category, alias_key)
);

CREATE TABLE problem_patterns (
  problem_id        INTEGER PRIMARY KEY REFERENCES problems(id),
  primary_pattern   TEXT NOT NULL,
  secondary_pattern TEXT,
  source            TEXT NOT NULL CHECK (source IN ('manual', 'catalog', 'llm')),
  confidence        REAL,
  prompt_version    TEXT,
  updated_at        TEXT NOT NULL
);

CREATE TABLE normalize_log (
  id             INTEGER PRIMARY KEY,
  task_id        INTEGER NOT NULL REFERENCES tasks(id),
  raw            TEXT NOT NULL,
  topic_id       INTEGER NOT NULL REFERENCES topics(id),
  decision       TEXT NOT NULL CHECK (decision IN ('reuse', 'create', 'fallback')),
  source         TEXT NOT NULL CHECK (source IN ('rule', 'alias', 'llm')),
  confidence     REAL,
  prompt_version TEXT,
  created_at     TEXT NOT NULL,
  reverted_at    TEXT
);

CREATE TABLE merge_suggestions (
  id             INTEGER PRIMARY KEY,
  keep_topic_id  INTEGER NOT NULL REFERENCES topics(id),
  merge_topic_id INTEGER NOT NULL REFERENCES topics(id),
  similarity     REAL NOT NULL,
  status         TEXT NOT NULL DEFAULT 'pending' CHECK (status IN ('pending', 'accepted', 'dismissed')),
  created_at     TEXT NOT NULL,
  UNIQUE (keep_topic_id, merge_topic_id)
);

CREATE TABLE topic_stats (
  dim        TEXT NOT NULL CHECK (dim IN ('bagu_subject', 'bagu_point', 'lc_pattern')),
  key        TEXT NOT NULL,
  label      TEXT NOT NULL,
  group_name TEXT NOT NULL,
  score      REAL NOT NULL DEFAULT 0,
  count      INTEGER NOT NULL DEFAULT 0,
  last_day   TEXT,
  updated_at TEXT NOT NULL,
  PRIMARY KEY (dim, key)
);

CREATE TABLE jobs (
  id         INTEGER PRIMARY KEY,
  kind       TEXT NOT NULL,
  payload    TEXT NOT NULL DEFAULT '{}',
  input_hash TEXT NOT NULL UNIQUE,
  status     TEXT NOT NULL DEFAULT 'queued' CHECK (status IN ('queued', 'running', 'done', 'failed')),
  attempts   INTEGER NOT NULL DEFAULT 0,
  run_after  TEXT NOT NULL,
  last_error TEXT,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL
);

CREATE TABLE problem_lists (
  id          INTEGER PRIMARY KEY,
  name        TEXT NOT NULL UNIQUE,
  description TEXT NOT NULL DEFAULT '',
  created_at  TEXT NOT NULL
);

CREATE TABLE problem_list_items (
  list_id    INTEGER NOT NULL REFERENCES problem_lists(id) ON DELETE CASCADE,
  problem_id INTEGER NOT NULL REFERENCES problems(id),
  position   INTEGER NOT NULL,
  PRIMARY KEY (list_id, problem_id)
);

CREATE INDEX idx_tasks_day        ON tasks(day) WHERE deleted_at IS NULL;
CREATE INDEX idx_tasks_problem    ON tasks(problem_id);
CREATE INDEX idx_tasks_topic      ON tasks(topic_id);
CREATE INDEX idx_attempts_task    ON attempts(task_id);
CREATE INDEX idx_reviews_due      ON reviews(due_day) WHERE done_at IS NULL;
CREATE INDEX idx_jobs_ready       ON jobs(status, run_after);
CREATE INDEX idx_topic_stats_rank ON topic_stats(dim, score DESC);

INSERT INTO meta (key, value) VALUES
  ('day_cutoff', '04:00'),
  ('checkin_rule', 'any'),
  ('half_life_days', '14');
