//! Embedded, forward-only migrations. The applied version is stored in
//! `meta.schema_version`; each migration runs in its own transaction.

use rusqlite::Connection;

use super::{get_meta, set_meta};
use crate::error::{AppError, AppResult};

/// Append new migrations here; never edit an applied one.
const MIGRATIONS: &[(i64, &str)] = &[
    (1, include_str!("../../migrations/0001_init.sql")),
    (
        2,
        include_str!("../../migrations/0002_half_life_default.sql"),
    ),
    (
        3,
        include_str!("../../migrations/0003_normalize_log_undo.sql"),
    ),
    (4, include_str!("../../migrations/0004_sync.sql")),
    (5, include_str!("../../migrations/0005_study.sql")),
    (6, include_str!("../../migrations/0006_study_favorites.sql")),
];

pub const SCHEMA_VERSION: i64 = MIGRATIONS[MIGRATIONS.len() - 1].0;

pub(crate) fn current_version(conn: &Connection) -> AppResult<i64> {
    let has_meta: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'meta')",
        [],
        |r| r.get(0),
    )?;
    if !has_meta {
        return Ok(0);
    }
    Ok(get_meta(conn, "schema_version")?
        .and_then(|v| v.parse().ok())
        .unwrap_or(0))
}

/// Apply all pending migrations and return the resulting schema version.
pub fn migrate(conn: &mut Connection) -> AppResult<i64> {
    let start = current_version(conn)?;
    if start > SCHEMA_VERSION {
        return Err(AppError::Invalid(format!(
            "database schema v{start} is newer than this app (v{SCHEMA_VERSION})"
        )));
    }
    for &(version, sql) in MIGRATIONS.iter().filter(|(v, _)| *v > start) {
        let tx = conn.transaction()?;
        tx.execute_batch(sql)?;
        set_meta(&tx, "schema_version", &version.to_string())?;
        tx.commit()?;
    }
    current_version(conn)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::open_in_memory;

    #[test]
    fn fresh_db_reaches_latest_and_rerun_is_noop() {
        let mut conn = open_in_memory().unwrap();
        assert_eq!(migrate(&mut conn).unwrap(), SCHEMA_VERSION);
        assert_eq!(
            get_meta(&conn, "day_cutoff").unwrap().as_deref(),
            Some("04:00")
        );
    }

    #[test]
    fn refuses_newer_schema() {
        let mut conn = open_in_memory().unwrap();
        set_meta(&conn, "schema_version", &(SCHEMA_VERSION + 1).to_string()).unwrap();
        assert!(migrate(&mut conn).is_err());
    }

    #[test]
    fn v4_backfills_uids_and_starts_with_capture_off() {
        let mut conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
        for &(v, sql) in MIGRATIONS.iter().filter(|(v, _)| *v < 4) {
            conn.execute_batch(sql).unwrap();
            set_meta(&conn, "schema_version", &v.to_string()).unwrap();
        }
        conn.execute_batch(
            "INSERT INTO problems (frontend_id, title, created_at) VALUES ('9001', 'P', 't');
             INSERT INTO tasks (day, kind, problem_id, created_at, updated_at)
               SELECT d, 'lc', (SELECT id FROM problems WHERE frontend_id = '9001'), 't', 't'
               FROM (SELECT '2026-12-01' AS d UNION ALL SELECT '2026-12-02' UNION ALL SELECT '2026-12-03');
             INSERT INTO attempts (task_id, created_at) SELECT id, 't' FROM tasks;
             INSERT INTO reviews (kind, problem_id, due_day)
               SELECT 'lc', id, '2026-12-09' FROM problems WHERE frontend_id = '9001';
             INSERT INTO problem_lists (name, created_at) VALUES ('sync-a', 't'), ('sync-b', 't');",
        )
        .unwrap();

        assert_eq!(migrate(&mut conn).unwrap(), SCHEMA_VERSION);
        for table in ["tasks", "attempts", "reviews", "problem_lists"] {
            let (rows, filled, distinct): (i64, i64, i64) = conn
                .query_row(
                    &format!("SELECT count(*), count(uid), count(DISTINCT uid) FROM {table}"),
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .unwrap();
            assert!(rows > 0, "{table}");
            assert_eq!((filled, distinct), (rows, rows), "{table}");
        }
        let pending: i64 = conn
            .query_row("SELECT count(*) FROM sync_outbox", [], |r| r.get(0))
            .unwrap();
        assert_eq!(pending, 0);
        let capture: String = conn
            .query_row(
                "SELECT value FROM sync_local WHERE key = 'capture'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(capture, "0");
    }

    #[test]
    fn task_must_reference_entity_of_its_kind() {
        let conn = open_in_memory().unwrap();
        let res = conn.execute(
            "INSERT INTO tasks (day, kind, created_at, updated_at) VALUES ('2026-12-02', 'lc', 't', 't')",
            [],
        );
        assert!(res.is_err());
    }
}
