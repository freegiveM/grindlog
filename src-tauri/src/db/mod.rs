//! SQLite connection setup and schema migrations.

pub(crate) mod migrations;
#[cfg(test)]
mod sync_triggers;

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use chrono::Local;
use rusqlite::Connection;

use crate::error::{AppError, AppResult};

const SIDECARS: [&str; 3] = ["", "-wal", "-shm"];

/// Open (or create) the app database safely:
/// 1. keep a raw copy of the files as found in `backups/preopen/`;
/// 2. refuse to treat a non-empty database that shows no schema as new
///    (e.g. a stale or mismatched `-wal`), instead of rebuilding over it;
/// 3. snapshot before pending migrations;
/// 4. fold the WAL into the main file once migrations are done.
pub fn open(path: &Path) -> AppResult<Connection> {
    let dir = path.parent().unwrap_or(Path::new("."));
    fs::create_dir_all(dir)?;
    let backups = dir.join("backups");
    let had_data = file_len(path) > 0 || file_len(&sidecar(path, "-wal")) > 0;
    if had_data && let Err(e) = preserve_raw(path, &backups.join("preopen")) {
        eprintln!("grindlog: could not copy database files before open: {e}");
    }

    // Inspect before any pragma: switching to WAL rewrites the file header.
    let mut conn = Connection::open(path)?;
    let start = migrations::current_version(&conn)?;
    if start == 0 && had_data {
        return Err(AppError::DataSafety(format!(
            "数据文件不是空的，但读不到任何 Grindlog 数据（{}）。\n\
             这通常是 data.db 和 data.db-wal 对不上。为了不覆盖你的记录，Grindlog 没有继续启动。",
            path.display()
        )));
    }
    pragmas(&conn)?;
    if start > 0 && start < migrations::SCHEMA_VERSION {
        pre_migration_backup(&conn, &backups, start)?;
    }
    migrations::migrate(&mut conn)?;
    checkpoint(&conn)?;
    Ok(conn)
}

/// Extra connection to an already opened and migrated database.
pub fn connect(path: &Path) -> AppResult<Connection> {
    let conn = Connection::open(path)?;
    pragmas(&conn)?;
    Ok(conn)
}

/// In-memory database with the full schema, for tests.
#[cfg(test)]
pub fn open_in_memory() -> AppResult<Connection> {
    let mut conn = Connection::open_in_memory()?;
    pragmas(&conn)?;
    migrations::migrate(&mut conn)?;
    Ok(conn)
}

/// Copy everything in the WAL into the main file and truncate the WAL.
pub fn checkpoint(conn: &Connection) -> AppResult<()> {
    let busy: i64 = conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| r.get(0))?;
    if busy != 0 {
        eprintln!("grindlog: checkpoint incomplete, database busy");
    }
    Ok(())
}

fn pragmas(conn: &Connection) -> AppResult<()> {
    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA foreign_keys = ON;
         PRAGMA busy_timeout = 5000;",
    )?;
    Ok(())
}

fn pre_migration_backup(conn: &Connection, dir: &Path, from: i64) -> AppResult<PathBuf> {
    fs::create_dir_all(dir)?;
    let stamp = Local::now().format("%Y%m%d-%H%M%S");
    let target = dir.join(format!("grindlog-{stamp}-pre-migrate-v{from}.db"));
    let s = target
        .to_str()
        .ok_or_else(|| AppError::Invalid("backup path is not valid UTF-8".into()))?;
    conn.execute("VACUUM INTO ?1", [s])?;
    Ok(target)
}

/// Byte-for-byte copy of `data.db`, `-wal`, `-shm` as they are right now.
fn preserve_raw(path: &Path, dest: &Path) -> std::io::Result<()> {
    fs::create_dir_all(dest)?;
    let name = path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    for suffix in SIDECARS {
        let src = sidecar(path, suffix);
        let dst = dest.join(format!("{name}{suffix}"));
        if src.exists() {
            fs::copy(&src, &dst)?;
        } else if dst.exists() {
            fs::remove_file(&dst)?;
        }
    }
    Ok(())
}

fn sidecar(path: &Path, suffix: &str) -> PathBuf {
    let mut s = OsString::from(path.as_os_str());
    s.push(suffix);
    PathBuf::from(s)
}

fn file_len(path: &Path) -> u64 {
    fs::metadata(path).map(|m| m.len()).unwrap_or(0)
}

/// Read a `meta` value.
pub fn get_meta(conn: &Connection, key: &str) -> AppResult<Option<String>> {
    use rusqlite::OptionalExtension;
    Ok(conn
        .query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get(0))
        .optional()?)
}

/// Insert or overwrite a `meta` value.
pub fn set_meta(conn: &Connection, key: &str, value: &str) -> AppResult<()> {
    conn.execute(
        "INSERT INTO meta (key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        [key, value],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("grindlog-db-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn fresh_file_is_migrated_and_checkpointed() {
        let dir = temp("fresh");
        let p = dir.join("data.db");
        let conn = open(&p).unwrap();
        assert_eq!(
            migrations::current_version(&conn).unwrap(),
            migrations::SCHEMA_VERSION
        );
        assert_eq!(file_len(&sidecar(&p, "-wal")), 0, "WAL folded into data.db");
        assert!(file_len(&p) > 4096);
        drop(conn);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn data_survives_reopen_and_raw_copy_is_kept() {
        let dir = temp("reopen");
        let p = dir.join("data.db");
        let conn = open(&p).unwrap();
        set_meta(&conn, "probe", "kept").unwrap();
        drop(conn);
        let conn = open(&p).unwrap();
        assert_eq!(get_meta(&conn, "probe").unwrap().as_deref(), Some("kept"));
        assert!(dir.join("backups/preopen/data.db").exists());
        drop(conn);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn refuses_non_empty_file_without_schema_and_leaves_it_untouched() {
        let dir = temp("shell");
        let p = dir.join("data.db");
        Connection::open(&p)
            .unwrap()
            .execute_batch("PRAGMA user_version = 7;")
            .unwrap();
        let before = fs::read(&p).unwrap();
        assert!(!before.is_empty());
        assert!(matches!(open(&p), Err(AppError::DataSafety(_))));
        assert_eq!(fs::read(&p).unwrap(), before, "file must not be rewritten");
        let _ = fs::remove_dir_all(&dir);
    }
}
