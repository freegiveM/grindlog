-- Knowledge packs and review state are independent encrypted sync entities.
CREATE TABLE study_packs (id TEXT PRIMARY KEY, data TEXT NOT NULL CHECK(json_valid(data)));
CREATE TABLE study_progress (id TEXT PRIMARY KEY, data TEXT NOT NULL CHECK(json_valid(data)));

CREATE TRIGGER study_packs_key BEFORE UPDATE OF id ON study_packs
WHEN NEW.id != OLD.id BEGIN SELECT RAISE(ABORT, 'immutable study pack id'); END;
CREATE TRIGGER study_progress_key BEFORE UPDATE OF id ON study_progress
WHEN NEW.id != OLD.id BEGIN SELECT RAISE(ABORT, 'immutable study progress id'); END;

CREATE TRIGGER study_packs_insert AFTER INSERT ON study_packs
WHEN (SELECT value FROM sync_local WHERE key = 'capture') = '1'
BEGIN
  DELETE FROM sync_outbox WHERE entity = 'study_pack' AND key = NEW.id;
  INSERT INTO sync_outbox (entity, key, op, changed_at)
  VALUES ('study_pack', NEW.id, 'upsert', strftime('%Y-%m-%dT%H:%M:%fZ','now'));
END;

CREATE TRIGGER study_packs_update AFTER UPDATE ON study_packs
WHEN (SELECT value FROM sync_local WHERE key = 'capture') = '1' AND NEW.data IS NOT OLD.data
BEGIN
  DELETE FROM sync_outbox WHERE entity = 'study_pack' AND key = NEW.id;
  INSERT INTO sync_outbox (entity, key, op, changed_at)
  VALUES ('study_pack', NEW.id, 'upsert', strftime('%Y-%m-%dT%H:%M:%fZ','now'));
END;

CREATE TRIGGER study_packs_delete AFTER DELETE ON study_packs
WHEN (SELECT value FROM sync_local WHERE key = 'capture') = '1'
BEGIN
  DELETE FROM sync_outbox WHERE entity = 'study_pack' AND key = OLD.id;
  INSERT INTO sync_outbox (entity, key, op, changed_at)
  VALUES ('study_pack', OLD.id, 'delete', strftime('%Y-%m-%dT%H:%M:%fZ','now'));
END;

CREATE TRIGGER study_progress_insert AFTER INSERT ON study_progress
WHEN (SELECT value FROM sync_local WHERE key = 'capture') = '1'
BEGIN
  DELETE FROM sync_outbox WHERE entity = 'study_progress' AND key = NEW.id;
  INSERT INTO sync_outbox (entity, key, op, changed_at)
  VALUES ('study_progress', NEW.id, 'upsert', strftime('%Y-%m-%dT%H:%M:%fZ','now'));
END;

CREATE TRIGGER study_progress_update AFTER UPDATE ON study_progress
WHEN (SELECT value FROM sync_local WHERE key = 'capture') = '1' AND NEW.data IS NOT OLD.data
BEGIN
  DELETE FROM sync_outbox WHERE entity = 'study_progress' AND key = NEW.id;
  INSERT INTO sync_outbox (entity, key, op, changed_at)
  VALUES ('study_progress', NEW.id, 'upsert', strftime('%Y-%m-%dT%H:%M:%fZ','now'));
END;

CREATE TRIGGER study_progress_delete AFTER DELETE ON study_progress
WHEN (SELECT value FROM sync_local WHERE key = 'capture') = '1'
BEGIN
  DELETE FROM sync_outbox WHERE entity = 'study_progress' AND key = OLD.id;
  INSERT INTO sync_outbox (entity, key, op, changed_at)
  VALUES ('study_progress', OLD.id, 'delete', strftime('%Y-%m-%dT%H:%M:%fZ','now'));
END;

-- Revisit rows that an older client skipped as unknown entity types.
UPDATE sync_local SET value = '0' WHERE key = 'cursor';
