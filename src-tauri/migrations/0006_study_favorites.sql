-- Favorites have independent sync rows, so grading cannot overwrite them.
CREATE TABLE study_favorites (id TEXT PRIMARY KEY, data TEXT NOT NULL CHECK(json_valid(data)));
CREATE TRIGGER study_favorites_key BEFORE UPDATE OF id ON study_favorites
WHEN NEW.id != OLD.id BEGIN SELECT RAISE(ABORT, 'immutable favorite id'); END;

CREATE TRIGGER study_favorites_insert AFTER INSERT ON study_favorites
WHEN (SELECT value FROM sync_local WHERE key='capture')='1'
BEGIN
DELETE FROM sync_outbox WHERE entity='study_favorite' AND key=NEW.id;
INSERT INTO sync_outbox(entity,key,op,changed_at) VALUES ('study_favorite',NEW.id,'upsert',strftime('%Y-%m-%dT%H:%M:%fZ','now'));
END;

CREATE TRIGGER study_favorites_update AFTER UPDATE ON study_favorites
WHEN (SELECT value FROM sync_local WHERE key='capture')='1' AND NEW.data IS NOT OLD.data
BEGIN
DELETE FROM sync_outbox WHERE entity='study_favorite' AND key=NEW.id;
INSERT INTO sync_outbox(entity,key,op,changed_at) VALUES ('study_favorite',NEW.id,'upsert',strftime('%Y-%m-%dT%H:%M:%fZ','now'));
END;

CREATE TRIGGER study_favorites_delete AFTER DELETE ON study_favorites
WHEN (SELECT value FROM sync_local WHERE key='capture')='1'
BEGIN
DELETE FROM sync_outbox WHERE entity='study_favorite' AND key=OLD.id;
INSERT INTO sync_outbox(entity,key,op,changed_at) VALUES ('study_favorite',OLD.id,'delete',strftime('%Y-%m-%dT%H:%M:%fZ','now'));
END;

UPDATE sync_local SET value='0' WHERE key='cursor';
