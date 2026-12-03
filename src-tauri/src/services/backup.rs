//! Database snapshots: one per day on startup, plus manual and pre-import
//! ones, pruned to the newest `backup_keep` files. `VACUUM INTO` writes a
//! consistent copy while the database stays open.

use std::fs;
use std::path::{Path, PathBuf};

use chrono::Local;
use rusqlite::Connection;
use serde::Serialize;

use super::settings;
use crate::day::now_utc;
use crate::db;
use crate::error::{AppError, AppResult};

const PREFIX: &str = "grindlog-";
const EXT: &str = ".db";
pub const LAST_BACKUP_KEY: &str = "last_backup_at";
pub const LAST_BACKUP_DAY_KEY: &str = "last_backup_day";

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupInfo {
    pub name: String,
    pub path: String,
    pub size: u64,
}

/// Writes `grindlog-YYYYMMDD-HHMMSS[-tag].db` into `dir`, then prunes old files.
pub fn snapshot(conn: &Connection, dir: &Path, tag: Option<&str>) -> AppResult<PathBuf> {
    fs::create_dir_all(dir)?;
    let stamp = Local::now().format("%Y%m%d-%H%M%S");
    let base = match tag {
        Some(tag) => format!("{PREFIX}{stamp}-{tag}"),
        None => format!("{PREFIX}{stamp}"),
    };
    let mut path = dir.join(format!("{base}{EXT}"));
    let mut n = 1;
    while path.exists() {
        n += 1;
        path = dir.join(format!("{base}-{n}{EXT}"));
    }
    let target = path
        .to_str()
        .ok_or_else(|| AppError::Invalid("backup path is not valid UTF-8".into()))?;
    conn.execute("VACUUM INTO ?1", [target])?;
    db::set_meta(conn, LAST_BACKUP_KEY, &now_utc())?;
    prune(dir, settings::backup_keep(conn)?)?;
    Ok(path)
}

/// Startup backup: at most one per logical day.
pub fn daily(conn: &Connection, dir: &Path) -> AppResult<Option<PathBuf>> {
    let today = super::today(conn)?;
    if db::get_meta(conn, LAST_BACKUP_DAY_KEY)?.as_deref() == Some(today.as_str()) {
        return Ok(None);
    }
    let path = snapshot(conn, dir, None)?;
    db::set_meta(conn, LAST_BACKUP_DAY_KEY, &today)?;
    Ok(Some(path))
}

/// Backup files in `dir`, newest first.
pub fn list(dir: &Path) -> AppResult<Vec<BackupInfo>> {
    if !dir.exists() {
        return Ok(Vec::new());
    }
    let mut found = Vec::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if !(name.starts_with(PREFIX) && name.ends_with(EXT)) {
            continue;
        }
        found.push(BackupInfo {
            path: entry.path().to_string_lossy().into_owned(),
            size: entry.metadata()?.len(),
            name,
        });
    }
    found.sort_by(|a, b| b.name.cmp(&a.name));
    Ok(found)
}

fn prune(dir: &Path, keep: usize) -> AppResult<()> {
    for old in list(dir)?.into_iter().skip(keep) {
        fs::remove_file(&old.path)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::open_in_memory;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("grindlog-test-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn daily_backup_runs_once_and_old_files_are_pruned() {
        let conn = open_in_memory().unwrap();
        let dir = temp_dir("backup");
        assert!(daily(&conn, &dir).unwrap().is_some());
        assert!(daily(&conn, &dir).unwrap().is_none(), "once per day");
        assert!(db::get_meta(&conn, LAST_BACKUP_KEY).unwrap().is_some());

        db::set_meta(&conn, settings::BACKUP_KEEP_KEY, "2").unwrap();
        for _ in 0..3 {
            snapshot(&conn, &dir, Some("manual")).unwrap();
        }
        let files = list(&dir).unwrap();
        assert_eq!(files.len(), 2);

        let copy = Connection::open(&files[0].path).unwrap();
        let version: String = copy
            .query_row(
                "SELECT value FROM meta WHERE key = 'schema_version'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(version, crate::db::migrations::SCHEMA_VERSION.to_string());
        drop(copy);
        fs::remove_dir_all(&dir).unwrap();
    }
}
