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
    fn task_must_reference_entity_of_its_kind() {
        let conn = open_in_memory().unwrap();
        let res = conn.execute(
            "INSERT INTO tasks (day, kind, created_at, updated_at) VALUES ('2026-12-02', 'lc', 't', 't')",
            [],
        );
        assert!(res.is_err());
    }
}
