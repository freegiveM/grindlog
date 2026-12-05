//! Full JSON export / import. The file holds every user table plus settings,
//! so it doubles as a portable backup. Import replaces all current data in a
//! single transaction and checks foreign keys before committing.

use rusqlite::types::{Value as SqlValue, ValueRef};
use rusqlite::{Connection, params_from_iter};
use serde::Serialize;
use serde_json::{Map, Value, json};

use super::{backup, reminder};
use crate::day::now_utc;
use crate::db::{self, migrations::SCHEMA_VERSION};
use crate::error::{AppError, AppResult};

pub const FORMAT: &str = "grindlog-export";
pub const FORMAT_VERSION: i64 = 1;

/// Parent tables first: rows are inserted in this order and deleted in reverse.
const TABLES: &[&str] = &[
    "problems",
    "topics",
    "tasks",
    "attempts",
    "reviews",
    "problem_lists",
    "problem_list_items",
    "topic_aliases",
    "problem_patterns",
    "normalize_log",
    "merge_suggestions",
    "topic_stats",
    "jobs",
    "study_packs",
    "study_progress",
    "study_favorites",
];

/// `meta` keys that describe this database rather than the user's data.
const INTERNAL_META: &[&str] = &[
    "schema_version",
    backup::LAST_BACKUP_KEY,
    backup::LAST_BACKUP_DAY_KEY,
    reminder::LAST_REMINDED_KEY,
];

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportSummary {
    pub tasks: usize,
    pub problems: usize,
    pub reviews: usize,
    pub lists: usize,
}

fn columns(conn: &Connection, table: &str) -> AppResult<Vec<String>> {
    let mut stmt = conn.prepare(&format!("PRAGMA table_info({table})"))?;
    let cols = stmt
        .query_map([], |r| r.get::<_, String>(1))?
        .collect::<Result<_, _>>()?;
    Ok(cols)
}

fn to_json(value: ValueRef) -> Value {
    match value {
        ValueRef::Null | ValueRef::Blob(_) => Value::Null,
        ValueRef::Integer(i) => json!(i),
        ValueRef::Real(f) => json!(f),
        ValueRef::Text(t) => Value::String(String::from_utf8_lossy(t).into_owned()),
    }
}

fn to_sql(value: &Value, table: &str, column: &str) -> AppResult<SqlValue> {
    let unsupported = || AppError::Invalid(format!("{table}.{column}: unsupported value"));
    Ok(match value {
        Value::Null => SqlValue::Null,
        Value::Bool(b) => SqlValue::Integer(i64::from(*b)),
        Value::Number(n) => n
            .as_i64()
            .map(SqlValue::Integer)
            .or_else(|| n.as_f64().map(SqlValue::Real))
            .ok_or_else(unsupported)?,
        Value::String(s) => SqlValue::Text(s.clone()),
        Value::Array(_) | Value::Object(_) => return Err(unsupported()),
    })
}

pub fn export(conn: &Connection) -> AppResult<Value> {
    let mut tables = Map::new();
    for &table in TABLES {
        let cols = columns(conn, table)?;
        let mut stmt = conn.prepare(&format!("SELECT * FROM {table} ORDER BY rowid"))?;
        let rows = stmt
            .query_map([], |r| {
                let mut row = Map::new();
                for (i, col) in cols.iter().enumerate() {
                    row.insert(col.clone(), to_json(r.get_ref(i)?));
                }
                Ok(Value::Object(row))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        tables.insert(table.into(), Value::Array(rows));
    }

    let mut settings = Map::new();
    let mut stmt = conn.prepare("SELECT key, value FROM meta ORDER BY key")?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
    for row in rows {
        let (key, value) = row?;
        if !INTERNAL_META.contains(&key.as_str()) {
            settings.insert(key, Value::String(value));
        }
    }

    Ok(json!({
        "format": FORMAT,
        "formatVersion": FORMAT_VERSION,
        "schemaVersion": SCHEMA_VERSION,
        "exportedAt": now_utc(),
        "settings": settings,
        "tables": tables,
    }))
}

fn check_header(data: &Value) -> AppResult<&Map<String, Value>> {
    if data.get("format").and_then(Value::as_str) != Some(FORMAT) {
        return Err(AppError::Invalid("not a Grindlog export file".into()));
    }
    let format = data
        .get("formatVersion")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    if !(1..=FORMAT_VERSION).contains(&format) {
        return Err(AppError::Invalid(format!(
            "unsupported export format v{format}"
        )));
    }
    let schema = data
        .get("schemaVersion")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    if schema > SCHEMA_VERSION {
        return Err(AppError::Invalid(format!(
            "export comes from a newer app (schema v{schema}, this app v{SCHEMA_VERSION})"
        )));
    }
    let tables = data
        .get("tables")
        .and_then(Value::as_object)
        .ok_or_else(|| AppError::Invalid("export has no tables".into()))?;
    if let Some(name) = tables.keys().find(|k| !TABLES.contains(&k.as_str())) {
        return Err(AppError::Invalid(format!("unknown table `{name}`")));
    }
    Ok(tables)
}

/// Replaces all data with the export's. Nothing changes if any row is invalid.
pub fn import(conn: &mut Connection, data: &Value) -> AppResult<ImportSummary> {
    let tables = check_header(data)?;
    let tx = conn.transaction()?;
    tx.execute_batch("PRAGMA defer_foreign_keys = ON;")?;
    for &table in TABLES.iter().rev() {
        tx.execute(&format!("DELETE FROM {table}"), [])?;
    }

    for &table in TABLES {
        let Some(rows) = tables.get(table) else {
            continue;
        };
        let rows = rows
            .as_array()
            .ok_or_else(|| AppError::Invalid(format!("`{table}` must be an array")))?;
        let known = columns(&tx, table)?;
        for (i, row) in rows.iter().enumerate() {
            let row = row
                .as_object()
                .ok_or_else(|| AppError::Invalid(format!("{table}[{i}] must be an object")))?;
            let mut cols = Vec::with_capacity(row.len());
            let mut values = Vec::with_capacity(row.len());
            for (col, value) in row {
                // Only real column names reach the SQL text.
                if !known.contains(col) {
                    return Err(AppError::Invalid(format!(
                        "{table}: unknown column `{col}`"
                    )));
                }
                cols.push(format!("\"{col}\""));
                values.push(to_sql(value, table, col)?);
            }
            if cols.is_empty() {
                continue;
            }
            let slots = (1..=cols.len())
                .map(|n| format!("?{n}"))
                .collect::<Vec<_>>()
                .join(", ");
            tx.execute(
                &format!("INSERT INTO {table} ({}) VALUES ({slots})", cols.join(", ")),
                params_from_iter(values),
            )?;
        }
    }

    if let Some(settings) = data.get("settings").and_then(Value::as_object) {
        for (key, value) in settings {
            if let (false, Some(value)) = (INTERNAL_META.contains(&key.as_str()), value.as_str()) {
                db::set_meta(&tx, key, value)?;
            }
        }
    }
    super::study::snapshot(&tx)?;
    tx.commit()?;

    let count = |from: &str| -> AppResult<usize> {
        let n: i64 = conn.query_row(&format!("SELECT COUNT(*) FROM {from}"), [], |r| r.get(0))?;
        Ok(n as usize)
    };
    Ok(ImportSummary {
        tasks: count("tasks WHERE deleted_at IS NULL")?,
        problems: count("problems")?,
        reviews: count("reviews WHERE done_at IS NULL")?,
        lists: count("problem_lists")?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::open_in_memory;
    use crate::services::tasks::{self, NewTask, Status, add, set_status};
    use crate::services::{lists, reviews};

    #[test]
    fn export_import_round_trip() {
        let mut a = open_in_memory().unwrap();
        lists::ensure_builtin(&mut a).unwrap();
        let t = add(&mut a, NewTask::lc("2026-11-01", "206")).unwrap();
        set_status(&a, t.id, Status::Done).unwrap();
        reviews::schedule(&mut a, t.id, "2026-11-04").unwrap();
        db::set_meta(&a, "day_cutoff", "05:00").unwrap();

        let data = export(&a).unwrap();
        let text = serde_json::to_string(&data).unwrap();
        let parsed: Value = serde_json::from_str(&text).unwrap();

        let mut b = open_in_memory().unwrap();
        add(&mut b, NewTask::lc("2026-12-01", "1")).unwrap();
        let summary = import(&mut b, &parsed).unwrap();
        assert_eq!((summary.tasks, summary.reviews, summary.lists), (1, 1, 1));
        assert_eq!(
            tasks::list(&b, "2026-11-01").unwrap()[0]
                .review_due
                .as_deref(),
            Some("2026-11-04")
        );
        assert!(
            tasks::list(&b, "2026-12-01").unwrap().is_empty(),
            "data is replaced"
        );
        assert_eq!(
            db::get_meta(&b, "day_cutoff").unwrap().as_deref(),
            Some("05:00")
        );
        assert_eq!(export(&b).unwrap()["tables"], data["tables"]);
    }

    #[test]
    fn bad_files_are_rejected_without_touching_data() {
        let mut conn = open_in_memory().unwrap();
        add(&mut conn, NewTask::lc("2026-12-01", "1")).unwrap();
        let data = export(&conn).unwrap();

        assert!(import(&mut conn, &json!({ "format": "other" })).is_err());
        let mut newer = data.clone();
        newer["schemaVersion"] = json!(SCHEMA_VERSION + 1);
        assert!(import(&mut conn, &newer).is_err());

        let mut injected = data.clone();
        injected["tables"]["tasks"][0]["id) VALUES (1); DROP TABLE tasks; --"] = json!(1);
        assert!(import(&mut conn, &injected).is_err());

        let mut orphan = data.clone();
        orphan["tables"]["problems"] = json!([]);
        assert!(
            import(&mut conn, &orphan).is_err(),
            "foreign keys are checked"
        );

        assert_eq!(tasks::list(&conn, "2026-12-01").unwrap().len(), 1);
    }
}
