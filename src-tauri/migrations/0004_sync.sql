-- Grindlog schema v4: multi-device sync. See docs/sync.md.
--
-- * Rows owned by a device get a stable `uid` (UUIDv7). It is filled by an
--   AFTER INSERT trigger, so existing INSERT statements stay unchanged.
-- * Sync keys (problem number, topic triple, alias, uid) are immutable;
--   renaming a topic is done by merging.
-- * Triggers record each real change of a synced row in `sync_outbox`, only
--   while `sync_local.capture = '1'`: off until sync is enabled, and switched
--   off inside the transaction that applies remote rows (no echo).
-- * Outbox writes use DELETE + INSERT, never `INSERT OR REPLACE`: an outer
--   `INSERT OR IGNORE` would override the trigger's conflict policy.
-- * `sync_*` tables are device-local and never exported.

-- ---------------------------------------------------------------- tables

CREATE TABLE sync_local (
  key   TEXT PRIMARY KEY,
  value TEXT NOT NULL
);
INSERT INTO sync_local (key, value) VALUES ('capture', '0');

CREATE TABLE sync_outbox (
  entity     TEXT NOT NULL,
  key        TEXT NOT NULL,
  op         TEXT NOT NULL CHECK (op IN ('upsert', 'delete')),
  changed_at TEXT NOT NULL,
  PRIMARY KEY (entity, key)
) WITHOUT ROWID;
CREATE INDEX idx_sync_outbox_changed ON sync_outbox(changed_at);

CREATE TABLE sync_rows (
  entity     TEXT NOT NULL,
  key        TEXT NOT NULL,
  version    TEXT NOT NULL,
  server_seq INTEGER NOT NULL,
  PRIMARY KEY (entity, key)
) WITHOUT ROWID;

CREATE TABLE sync_pending (
  rid        TEXT PRIMARY KEY,
  seq        INTEGER NOT NULL,
  body       BLOB NOT NULL,
  reason     TEXT NOT NULL,
  created_at TEXT NOT NULL
);

-- ------------------------------------------------------- uid + backfill
-- UUIDv7: 48-bit unix ms, version 7, 12 random bits, variant 10xx, 62 random bits.

ALTER TABLE tasks ADD COLUMN uid TEXT;
ALTER TABLE attempts ADD COLUMN uid TEXT;
ALTER TABLE reviews ADD COLUMN uid TEXT;
ALTER TABLE problem_lists ADD COLUMN uid TEXT;

UPDATE tasks SET uid = printf('%s-%s-7%s-%s%s-%s',
  substr(printf('%012x', CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER)), 1, 8),
  substr(printf('%012x', CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER)), 9, 4),
  substr(lower(hex(randomblob(2))), 2), substr('89ab', 1 + (random() & 3), 1),
  substr(lower(hex(randomblob(2))), 2), lower(hex(randomblob(6))))
WHERE uid IS NULL;
UPDATE attempts SET uid = printf('%s-%s-7%s-%s%s-%s',
  substr(printf('%012x', CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER)), 1, 8),
  substr(printf('%012x', CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER)), 9, 4),
  substr(lower(hex(randomblob(2))), 2), substr('89ab', 1 + (random() & 3), 1),
  substr(lower(hex(randomblob(2))), 2), lower(hex(randomblob(6))))
WHERE uid IS NULL;
UPDATE reviews SET uid = printf('%s-%s-7%s-%s%s-%s',
  substr(printf('%012x', CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER)), 1, 8),
  substr(printf('%012x', CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER)), 9, 4),
  substr(lower(hex(randomblob(2))), 2), substr('89ab', 1 + (random() & 3), 1),
  substr(lower(hex(randomblob(2))), 2), lower(hex(randomblob(6))))
WHERE uid IS NULL;
UPDATE problem_lists SET uid = printf('%s-%s-7%s-%s%s-%s',
  substr(printf('%012x', CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER)), 1, 8),
  substr(printf('%012x', CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER)), 9, 4),
  substr(lower(hex(randomblob(2))), 2), substr('89ab', 1 + (random() & 3), 1),
  substr(lower(hex(randomblob(2))), 2), lower(hex(randomblob(6))))
WHERE uid IS NULL;

CREATE UNIQUE INDEX idx_tasks_uid         ON tasks(uid);
CREATE UNIQUE INDEX idx_attempts_uid      ON attempts(uid);
CREATE UNIQUE INDEX idx_reviews_uid       ON reviews(uid);
CREATE UNIQUE INDEX idx_problem_lists_uid ON problem_lists(uid);

-- ------------------------------------------------------ immutable keys

CREATE TRIGGER problems_key_immutable BEFORE UPDATE OF frontend_id ON problems
WHEN OLD.frontend_id IS NOT NEW.frontend_id
BEGIN SELECT RAISE(ABORT, 'problems.frontend_id is immutable'); END;

CREATE TRIGGER topics_key_immutable BEFORE UPDATE OF category, subject, point ON topics
WHEN OLD.category IS NOT NEW.category OR OLD.subject IS NOT NEW.subject OR OLD.point IS NOT NEW.point
BEGIN SELECT RAISE(ABORT, 'topic (category, subject, point) is immutable; merge instead'); END;

CREATE TRIGGER topic_aliases_key_immutable BEFORE UPDATE OF category, alias_key ON topic_aliases
WHEN OLD.category IS NOT NEW.category OR OLD.alias_key IS NOT NEW.alias_key
BEGIN SELECT RAISE(ABORT, 'topic alias key is immutable'); END;

CREATE TRIGGER tasks_uid_immutable BEFORE UPDATE OF uid ON tasks
WHEN OLD.uid IS NOT NULL AND OLD.uid IS NOT NEW.uid
BEGIN SELECT RAISE(ABORT, 'tasks.uid is immutable'); END;

CREATE TRIGGER attempts_uid_immutable BEFORE UPDATE OF uid ON attempts
WHEN OLD.uid IS NOT NULL AND OLD.uid IS NOT NEW.uid
BEGIN SELECT RAISE(ABORT, 'attempts.uid is immutable'); END;

CREATE TRIGGER reviews_uid_immutable BEFORE UPDATE OF uid ON reviews
WHEN OLD.uid IS NOT NULL AND OLD.uid IS NOT NEW.uid
BEGIN SELECT RAISE(ABORT, 'reviews.uid is immutable'); END;

CREATE TRIGGER problem_lists_uid_immutable BEFORE UPDATE OF uid ON problem_lists
WHEN OLD.uid IS NOT NULL AND OLD.uid IS NOT NEW.uid
BEGIN SELECT RAISE(ABORT, 'problem_lists.uid is immutable'); END;

-- ------------------------------------------------------------ problems

CREATE TRIGGER sync_problems_ai AFTER INSERT ON problems
WHEN (SELECT value FROM sync_local WHERE key = 'capture') = '1'
BEGIN
  DELETE FROM sync_outbox WHERE entity = 'problem' AND key = NEW.frontend_id;
  INSERT INTO sync_outbox (entity, key, op, changed_at)
  VALUES ('problem', NEW.frontend_id, 'upsert', strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
END;

CREATE TRIGGER sync_problems_au AFTER UPDATE ON problems
WHEN (SELECT value FROM sync_local WHERE key = 'capture') = '1'
 AND (OLD.title IS NOT NEW.title OR OLD.difficulty IS NOT NEW.difficulty
      OR OLD.tags IS NOT NEW.tags OR OLD.url IS NOT NEW.url)
BEGIN
  DELETE FROM sync_outbox WHERE entity = 'problem' AND key = NEW.frontend_id;
  INSERT INTO sync_outbox (entity, key, op, changed_at)
  VALUES ('problem', NEW.frontend_id, 'upsert', strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
END;

CREATE TRIGGER sync_problems_ad AFTER DELETE ON problems
WHEN (SELECT value FROM sync_local WHERE key = 'capture') = '1'
BEGIN
  DELETE FROM sync_outbox WHERE entity = 'problem' AND key = OLD.frontend_id;
  INSERT INTO sync_outbox (entity, key, op, changed_at)
  VALUES ('problem', OLD.frontend_id, 'delete', strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
END;

-- -------------------------------------------------------------- topics

CREATE TRIGGER sync_topics_ai AFTER INSERT ON topics
WHEN (SELECT value FROM sync_local WHERE key = 'capture') = '1'
BEGIN
  DELETE FROM sync_outbox WHERE entity = 'topic'
   AND key = NEW.category || char(31) || NEW.subject || char(31) || NEW.point;
  INSERT INTO sync_outbox (entity, key, op, changed_at)
  VALUES ('topic', NEW.category || char(31) || NEW.subject || char(31) || NEW.point,
          'upsert', strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
END;

CREATE TRIGGER sync_topics_au AFTER UPDATE ON topics
WHEN (SELECT value FROM sync_local WHERE key = 'capture') = '1'
 AND OLD.merged_into IS NOT NEW.merged_into
BEGIN
  DELETE FROM sync_outbox WHERE entity = 'topic'
   AND key = NEW.category || char(31) || NEW.subject || char(31) || NEW.point;
  INSERT INTO sync_outbox (entity, key, op, changed_at)
  VALUES ('topic', NEW.category || char(31) || NEW.subject || char(31) || NEW.point,
          'upsert', strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
END;

CREATE TRIGGER sync_topics_ad AFTER DELETE ON topics
WHEN (SELECT value FROM sync_local WHERE key = 'capture') = '1'
BEGIN
  DELETE FROM sync_outbox WHERE entity = 'topic'
   AND key = OLD.category || char(31) || OLD.subject || char(31) || OLD.point;
  INSERT INTO sync_outbox (entity, key, op, changed_at)
  VALUES ('topic', OLD.category || char(31) || OLD.subject || char(31) || OLD.point,
          'delete', strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
END;

-- ------------------------------------------------------- topic_aliases

CREATE TRIGGER sync_aliases_ai AFTER INSERT ON topic_aliases
WHEN (SELECT value FROM sync_local WHERE key = 'capture') = '1'
BEGIN
  DELETE FROM sync_outbox WHERE entity = 'alias' AND key = NEW.category || char(31) || NEW.alias_key;
  INSERT INTO sync_outbox (entity, key, op, changed_at)
  VALUES ('alias', NEW.category || char(31) || NEW.alias_key, 'upsert', strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
END;

CREATE TRIGGER sync_aliases_au AFTER UPDATE ON topic_aliases
WHEN (SELECT value FROM sync_local WHERE key = 'capture') = '1'
 AND (OLD.topic_id IS NOT NEW.topic_id OR OLD.source IS NOT NEW.source)
BEGIN
  DELETE FROM sync_outbox WHERE entity = 'alias' AND key = NEW.category || char(31) || NEW.alias_key;
  INSERT INTO sync_outbox (entity, key, op, changed_at)
  VALUES ('alias', NEW.category || char(31) || NEW.alias_key, 'upsert', strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
END;

CREATE TRIGGER sync_aliases_ad AFTER DELETE ON topic_aliases
WHEN (SELECT value FROM sync_local WHERE key = 'capture') = '1'
BEGIN
  DELETE FROM sync_outbox WHERE entity = 'alias' AND key = OLD.category || char(31) || OLD.alias_key;
  INSERT INTO sync_outbox (entity, key, op, changed_at)
  VALUES ('alias', OLD.category || char(31) || OLD.alias_key, 'delete', strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
END;

-- ---------------------------------------------------- problem_patterns

CREATE TRIGGER sync_patterns_ai AFTER INSERT ON problem_patterns
WHEN (SELECT value FROM sync_local WHERE key = 'capture') = '1'
BEGIN
  DELETE FROM sync_outbox WHERE entity = 'pattern'
   AND key = (SELECT frontend_id FROM problems WHERE id = NEW.problem_id);
  INSERT INTO sync_outbox (entity, key, op, changed_at)
  SELECT 'pattern', frontend_id, 'upsert', strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
    FROM problems WHERE id = NEW.problem_id;
END;

CREATE TRIGGER sync_patterns_au AFTER UPDATE ON problem_patterns
WHEN (SELECT value FROM sync_local WHERE key = 'capture') = '1'
 AND (OLD.primary_pattern IS NOT NEW.primary_pattern OR OLD.secondary_pattern IS NOT NEW.secondary_pattern
      OR OLD.source IS NOT NEW.source OR OLD.confidence IS NOT NEW.confidence
      OR OLD.prompt_version IS NOT NEW.prompt_version)
BEGIN
  DELETE FROM sync_outbox WHERE entity = 'pattern'
   AND key = (SELECT frontend_id FROM problems WHERE id = NEW.problem_id);
  INSERT INTO sync_outbox (entity, key, op, changed_at)
  SELECT 'pattern', frontend_id, 'upsert', strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
    FROM problems WHERE id = NEW.problem_id;
END;

CREATE TRIGGER sync_patterns_ad AFTER DELETE ON problem_patterns
WHEN (SELECT value FROM sync_local WHERE key = 'capture') = '1'
BEGIN
  DELETE FROM sync_outbox WHERE entity = 'pattern'
   AND key = (SELECT frontend_id FROM problems WHERE id = OLD.problem_id);
  INSERT INTO sync_outbox (entity, key, op, changed_at)
  SELECT 'pattern', frontend_id, 'delete', strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
    FROM problems WHERE id = OLD.problem_id;
END;

-- --------------------------------------------------------------- tasks

CREATE TRIGGER sync_tasks_ai AFTER INSERT ON tasks
BEGIN
  UPDATE tasks SET uid = printf('%s-%s-7%s-%s%s-%s',
    substr(printf('%012x', CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER)), 1, 8),
    substr(printf('%012x', CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER)), 9, 4),
    substr(lower(hex(randomblob(2))), 2), substr('89ab', 1 + (random() & 3), 1),
    substr(lower(hex(randomblob(2))), 2), lower(hex(randomblob(6))))
  WHERE id = NEW.id AND uid IS NULL;
  DELETE FROM sync_outbox WHERE entity = 'task'
   AND key = (SELECT uid FROM tasks WHERE id = NEW.id)
   AND (SELECT value FROM sync_local WHERE key = 'capture') = '1';
  INSERT INTO sync_outbox (entity, key, op, changed_at)
  SELECT 'task', uid, 'upsert', strftime('%Y-%m-%dT%H:%M:%fZ', 'now') FROM tasks
   WHERE id = NEW.id AND (SELECT value FROM sync_local WHERE key = 'capture') = '1';
END;

CREATE TRIGGER sync_tasks_au AFTER UPDATE ON tasks
WHEN OLD.uid IS NOT NULL AND (SELECT value FROM sync_local WHERE key = 'capture') = '1'
 AND (OLD.day IS NOT NEW.day OR OLD.kind IS NOT NEW.kind OR OLD.problem_id IS NOT NEW.problem_id
      OR OLD.topic_id IS NOT NEW.topic_id OR OLD.raw_text IS NOT NEW.raw_text OR OLD.mode IS NOT NEW.mode
      OR OLD.status IS NOT NEW.status OR OLD.source IS NOT NEW.source
      OR OLD.carried_from IS NOT NEW.carried_from OR OLD.sort_order IS NOT NEW.sort_order
      OR OLD.completed_at IS NOT NEW.completed_at OR OLD.deleted_at IS NOT NEW.deleted_at)
BEGIN
  DELETE FROM sync_outbox WHERE entity = 'task' AND key = NEW.uid;
  INSERT INTO sync_outbox (entity, key, op, changed_at)
  VALUES ('task', NEW.uid, 'upsert', strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
END;

CREATE TRIGGER sync_tasks_ad AFTER DELETE ON tasks
WHEN OLD.uid IS NOT NULL AND (SELECT value FROM sync_local WHERE key = 'capture') = '1'
BEGIN
  DELETE FROM sync_outbox WHERE entity = 'task' AND key = OLD.uid;
  INSERT INTO sync_outbox (entity, key, op, changed_at)
  VALUES ('task', OLD.uid, 'delete', strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
END;

-- ------------------------------------------------------------ attempts

CREATE TRIGGER sync_attempts_ai AFTER INSERT ON attempts
BEGIN
  UPDATE attempts SET uid = printf('%s-%s-7%s-%s%s-%s',
    substr(printf('%012x', CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER)), 1, 8),
    substr(printf('%012x', CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER)), 9, 4),
    substr(lower(hex(randomblob(2))), 2), substr('89ab', 1 + (random() & 3), 1),
    substr(lower(hex(randomblob(2))), 2), lower(hex(randomblob(6))))
  WHERE id = NEW.id AND uid IS NULL;
  DELETE FROM sync_outbox WHERE entity = 'attempt'
   AND key = (SELECT uid FROM attempts WHERE id = NEW.id)
   AND (SELECT value FROM sync_local WHERE key = 'capture') = '1';
  INSERT INTO sync_outbox (entity, key, op, changed_at)
  SELECT 'attempt', uid, 'upsert', strftime('%Y-%m-%dT%H:%M:%fZ', 'now') FROM attempts
   WHERE id = NEW.id AND (SELECT value FROM sync_local WHERE key = 'capture') = '1';
END;

CREATE TRIGGER sync_attempts_au AFTER UPDATE ON attempts
WHEN OLD.uid IS NOT NULL AND (SELECT value FROM sync_local WHERE key = 'capture') = '1'
 AND (OLD.task_id IS NOT NEW.task_id OR OLD.attempt_no IS NOT NEW.attempt_no
      OR OLD.duration_min IS NOT NEW.duration_min OR OLD.independent IS NOT NEW.independent
      OR OLD.note IS NOT NEW.note)
BEGIN
  DELETE FROM sync_outbox WHERE entity = 'attempt' AND key = NEW.uid;
  INSERT INTO sync_outbox (entity, key, op, changed_at)
  VALUES ('attempt', NEW.uid, 'upsert', strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
END;

CREATE TRIGGER sync_attempts_ad AFTER DELETE ON attempts
WHEN OLD.uid IS NOT NULL AND (SELECT value FROM sync_local WHERE key = 'capture') = '1'
BEGIN
  DELETE FROM sync_outbox WHERE entity = 'attempt' AND key = OLD.uid;
  INSERT INTO sync_outbox (entity, key, op, changed_at)
  VALUES ('attempt', OLD.uid, 'delete', strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
END;

-- ------------------------------------------------------------- reviews

CREATE TRIGGER sync_reviews_ai AFTER INSERT ON reviews
BEGIN
  UPDATE reviews SET uid = printf('%s-%s-7%s-%s%s-%s',
    substr(printf('%012x', CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER)), 1, 8),
    substr(printf('%012x', CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER)), 9, 4),
    substr(lower(hex(randomblob(2))), 2), substr('89ab', 1 + (random() & 3), 1),
    substr(lower(hex(randomblob(2))), 2), lower(hex(randomblob(6))))
  WHERE id = NEW.id AND uid IS NULL;
  DELETE FROM sync_outbox WHERE entity = 'review'
   AND key = (SELECT uid FROM reviews WHERE id = NEW.id)
   AND (SELECT value FROM sync_local WHERE key = 'capture') = '1';
  INSERT INTO sync_outbox (entity, key, op, changed_at)
  SELECT 'review', uid, 'upsert', strftime('%Y-%m-%dT%H:%M:%fZ', 'now') FROM reviews
   WHERE id = NEW.id AND (SELECT value FROM sync_local WHERE key = 'capture') = '1';
END;

CREATE TRIGGER sync_reviews_au AFTER UPDATE ON reviews
WHEN OLD.uid IS NOT NULL AND (SELECT value FROM sync_local WHERE key = 'capture') = '1'
 AND (OLD.kind IS NOT NEW.kind OR OLD.problem_id IS NOT NEW.problem_id OR OLD.topic_id IS NOT NEW.topic_id
      OR OLD.due_day IS NOT NEW.due_day OR OLD.done_at IS NOT NEW.done_at
      OR OLD.created_from_task_id IS NOT NEW.created_from_task_id)
BEGIN
  DELETE FROM sync_outbox WHERE entity = 'review' AND key = NEW.uid;
  INSERT INTO sync_outbox (entity, key, op, changed_at)
  VALUES ('review', NEW.uid, 'upsert', strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
END;

CREATE TRIGGER sync_reviews_ad AFTER DELETE ON reviews
WHEN OLD.uid IS NOT NULL AND (SELECT value FROM sync_local WHERE key = 'capture') = '1'
BEGIN
  DELETE FROM sync_outbox WHERE entity = 'review' AND key = OLD.uid;
  INSERT INTO sync_outbox (entity, key, op, changed_at)
  VALUES ('review', OLD.uid, 'delete', strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
END;

-- ------------------------------------------------------- problem_lists

CREATE TRIGGER sync_lists_ai AFTER INSERT ON problem_lists
BEGIN
  UPDATE problem_lists SET uid = printf('%s-%s-7%s-%s%s-%s',
    substr(printf('%012x', CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER)), 1, 8),
    substr(printf('%012x', CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER)), 9, 4),
    substr(lower(hex(randomblob(2))), 2), substr('89ab', 1 + (random() & 3), 1),
    substr(lower(hex(randomblob(2))), 2), lower(hex(randomblob(6))))
  WHERE id = NEW.id AND uid IS NULL;
  DELETE FROM sync_outbox WHERE entity = 'list'
   AND key = (SELECT uid FROM problem_lists WHERE id = NEW.id)
   AND (SELECT value FROM sync_local WHERE key = 'capture') = '1';
  INSERT INTO sync_outbox (entity, key, op, changed_at)
  SELECT 'list', uid, 'upsert', strftime('%Y-%m-%dT%H:%M:%fZ', 'now') FROM problem_lists
   WHERE id = NEW.id AND (SELECT value FROM sync_local WHERE key = 'capture') = '1';
END;

CREATE TRIGGER sync_lists_au AFTER UPDATE ON problem_lists
WHEN OLD.uid IS NOT NULL AND (SELECT value FROM sync_local WHERE key = 'capture') = '1'
 AND (OLD.name IS NOT NEW.name OR OLD.description IS NOT NEW.description)
BEGIN
  DELETE FROM sync_outbox WHERE entity = 'list' AND key = NEW.uid;
  INSERT INTO sync_outbox (entity, key, op, changed_at)
  VALUES ('list', NEW.uid, 'upsert', strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
END;

CREATE TRIGGER sync_lists_ad AFTER DELETE ON problem_lists
WHEN OLD.uid IS NOT NULL AND (SELECT value FROM sync_local WHERE key = 'capture') = '1'
BEGIN
  DELETE FROM sync_outbox WHERE entity = 'list' AND key = OLD.uid;
  INSERT INTO sync_outbox (entity, key, op, changed_at)
  VALUES ('list', OLD.uid, 'delete', strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
END;

-- -------------------------------------------------- problem_list_items
-- Key: list uid ␟ problem number. When the whole list is deleted the parent
-- row may already be gone; the list tombstone covers its items then.

CREATE TRIGGER sync_list_items_ai AFTER INSERT ON problem_list_items
WHEN (SELECT value FROM sync_local WHERE key = 'capture') = '1'
BEGIN
  DELETE FROM sync_outbox WHERE entity = 'list_item'
   AND key = (SELECT uid FROM problem_lists WHERE id = NEW.list_id) || char(31)
          || (SELECT frontend_id FROM problems WHERE id = NEW.problem_id);
  INSERT INTO sync_outbox (entity, key, op, changed_at)
  SELECT 'list_item', k, 'upsert', strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
    FROM (SELECT (SELECT uid FROM problem_lists WHERE id = NEW.list_id) || char(31)
              || (SELECT frontend_id FROM problems WHERE id = NEW.problem_id) AS k)
   WHERE k IS NOT NULL;
END;

CREATE TRIGGER sync_list_items_au AFTER UPDATE ON problem_list_items
WHEN (SELECT value FROM sync_local WHERE key = 'capture') = '1'
 AND (OLD.list_id IS NOT NEW.list_id OR OLD.problem_id IS NOT NEW.problem_id
      OR OLD.position IS NOT NEW.position)
BEGIN
  DELETE FROM sync_outbox WHERE entity = 'list_item' AND key IN (
    (SELECT uid FROM problem_lists WHERE id = OLD.list_id) || char(31)
      || (SELECT frontend_id FROM problems WHERE id = OLD.problem_id),
    (SELECT uid FROM problem_lists WHERE id = NEW.list_id) || char(31)
      || (SELECT frontend_id FROM problems WHERE id = NEW.problem_id));
  INSERT INTO sync_outbox (entity, key, op, changed_at)
  SELECT 'list_item', k, 'delete', strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
    FROM (SELECT (SELECT uid FROM problem_lists WHERE id = OLD.list_id) || char(31)
              || (SELECT frontend_id FROM problems WHERE id = OLD.problem_id) AS k)
   WHERE k IS NOT NULL
     AND (OLD.list_id IS NOT NEW.list_id OR OLD.problem_id IS NOT NEW.problem_id);
  INSERT INTO sync_outbox (entity, key, op, changed_at)
  SELECT 'list_item', k, 'upsert', strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
    FROM (SELECT (SELECT uid FROM problem_lists WHERE id = NEW.list_id) || char(31)
              || (SELECT frontend_id FROM problems WHERE id = NEW.problem_id) AS k)
   WHERE k IS NOT NULL;
END;

CREATE TRIGGER sync_list_items_ad AFTER DELETE ON problem_list_items
WHEN (SELECT value FROM sync_local WHERE key = 'capture') = '1'
BEGIN
  DELETE FROM sync_outbox WHERE entity = 'list_item'
   AND key = (SELECT uid FROM problem_lists WHERE id = OLD.list_id) || char(31)
          || (SELECT frontend_id FROM problems WHERE id = OLD.problem_id);
  INSERT INTO sync_outbox (entity, key, op, changed_at)
  SELECT 'list_item', k, 'delete', strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
    FROM (SELECT (SELECT uid FROM problem_lists WHERE id = OLD.list_id) || char(31)
              || (SELECT frontend_id FROM problems WHERE id = OLD.problem_id) AS k)
   WHERE k IS NOT NULL;
END;

-- ---------------------------------------------------- settings (meta)
-- Only user settings sync; device state (reminders, backups, LLM counters) stays local.

CREATE TRIGGER sync_meta_ai AFTER INSERT ON meta
WHEN (SELECT value FROM sync_local WHERE key = 'capture') = '1'
 AND NEW.key IN ('day_cutoff', 'checkin_rule', 'half_life_days')
BEGIN
  DELETE FROM sync_outbox WHERE entity = 'setting' AND key = NEW.key;
  INSERT INTO sync_outbox (entity, key, op, changed_at)
  VALUES ('setting', NEW.key, 'upsert', strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
END;

CREATE TRIGGER sync_meta_au AFTER UPDATE ON meta
WHEN (SELECT value FROM sync_local WHERE key = 'capture') = '1'
 AND NEW.key IN ('day_cutoff', 'checkin_rule', 'half_life_days')
 AND OLD.value IS NOT NEW.value
BEGIN
  DELETE FROM sync_outbox WHERE entity = 'setting' AND key = NEW.key;
  INSERT INTO sync_outbox (entity, key, op, changed_at)
  VALUES ('setting', NEW.key, 'upsert', strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
END;

CREATE TRIGGER sync_meta_ad AFTER DELETE ON meta
WHEN (SELECT value FROM sync_local WHERE key = 'capture') = '1'
 AND OLD.key IN ('day_cutoff', 'checkin_rule', 'half_life_days')
BEGIN
  DELETE FROM sync_outbox WHERE entity = 'setting' AND key = OLD.key;
  INSERT INTO sync_outbox (entity, key, op, changed_at)
  VALUES ('setting', OLD.key, 'delete', strftime('%Y-%m-%dT%H:%M:%fZ', 'now'));
END;
