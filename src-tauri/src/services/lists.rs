//! Problem lists (e.g. Hot 100) and progress over them. Progress is derived
//! from tasks: a problem counts as done once any task on it is completed.

use rusqlite::{Connection, Row, params};
use serde::{Deserialize, Serialize};

use super::catalog;
use crate::day::now_utc;
use crate::db;
use crate::error::{AppError, AppResult};

pub const BUILTIN_NAME: &str = "力扣热题 100";
const BUILTIN_DESCRIPTION: &str = "内置题单，离线可用";
/// Set once the built-in list was created, so deleting it is permanent.
const SEEDED_KEY: &str = "builtin_lists_seeded";

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ListSummary {
    pub id: i64,
    pub name: String,
    pub description: String,
    pub total: i64,
    pub done: i64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ListItem {
    pub frontend_id: String,
    pub title: String,
    pub difficulty: Option<String>,
    pub done_count: i64,
    pub last_day: Option<String>,
    /// An unfinished task on this problem exists.
    pub planned: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportItem {
    pub frontend_id: String,
    /// Missing means "take it from the catalog".
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub difficulty: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewList {
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub items: Vec<ImportItem>,
}

const SUMMARY: &str = "
    SELECT l.id, l.name, l.description, COUNT(i.problem_id),
           COALESCE(SUM(EXISTS (
             SELECT 1 FROM tasks t
             WHERE t.problem_id = i.problem_id AND t.deleted_at IS NULL AND t.status = 'done'
           )), 0)
    FROM problem_lists l
    LEFT JOIN problem_list_items i ON i.list_id = l.id";

fn to_summary(r: &Row) -> rusqlite::Result<ListSummary> {
    Ok(ListSummary {
        id: r.get(0)?,
        name: r.get(1)?,
        description: r.get(2)?,
        total: r.get(3)?,
        done: r.get(4)?,
    })
}

pub fn list(conn: &Connection) -> AppResult<Vec<ListSummary>> {
    let mut stmt = conn.prepare(&format!("{SUMMARY} GROUP BY l.id ORDER BY l.id"))?;
    let rows = stmt.query_map([], to_summary)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

pub fn get(conn: &Connection, id: i64) -> AppResult<ListSummary> {
    let mut stmt = conn.prepare(&format!("{SUMMARY} WHERE l.id = ?1 GROUP BY l.id"))?;
    let mut rows = stmt.query_map([id], to_summary)?;
    rows.next()
        .transpose()?
        .ok_or(AppError::NotFound("problem list"))
}

/// Problems of a list in their original order, with per-problem progress.
pub fn items(conn: &Connection, list_id: i64) -> AppResult<Vec<ListItem>> {
    let exists: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM problem_lists WHERE id = ?1)",
        [list_id],
        |r| r.get(0),
    )?;
    if !exists {
        return Err(AppError::NotFound("problem list"));
    }
    let mut stmt = conn.prepare(
        "SELECT p.frontend_id, p.title, p.difficulty,
                (SELECT COUNT(*) FROM tasks t
                  WHERE t.problem_id = p.id AND t.deleted_at IS NULL AND t.status = 'done'),
                (SELECT MAX(t.day) FROM tasks t
                  WHERE t.problem_id = p.id AND t.deleted_at IS NULL AND t.status = 'done'),
                EXISTS (SELECT 1 FROM tasks t
                  WHERE t.problem_id = p.id AND t.deleted_at IS NULL AND t.status = 'planned')
         FROM problem_list_items i
         JOIN problems p ON p.id = i.problem_id
         WHERE i.list_id = ?1
         ORDER BY i.position",
    )?;
    let rows = stmt.query_map([list_id], |r| {
        Ok(ListItem {
            frontend_id: r.get(0)?,
            title: r.get(1)?,
            difficulty: r.get(2)?,
            done_count: r.get(3)?,
            last_day: r.get(4)?,
            planned: r.get(5)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

fn valid_difficulty(d: Option<&str>) -> Option<String> {
    d.map(str::trim)
        .filter(|d| matches!(*d, "easy" | "medium" | "hard"))
        .map(str::to_owned)
}

/// Inserts a problem if it is new; an existing problem keeps the user's title.
fn upsert_problem(conn: &Connection, item: &ImportItem, now: &str) -> AppResult<i64> {
    let id = item.frontend_id.trim();
    if id.is_empty() {
        return Err(AppError::Invalid("problem id is required".into()));
    }
    let known = catalog::lookup(conn, id)?;
    let title = match item
        .title
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty())
    {
        Some(t) => t.to_owned(),
        None => known
            .as_ref()
            .map(|p| p.title.clone())
            .ok_or_else(|| AppError::Invalid(format!("unknown problem {id}, title is required")))?,
    };
    let difficulty = valid_difficulty(item.difficulty.as_deref())
        .or_else(|| known.as_ref().and_then(|p| p.difficulty.clone()));
    let tags = known.map(|p| p.tags).unwrap_or_default();
    let tags = serde_json::to_string(&tags).unwrap_or_else(|_| "[]".into());
    Ok(conn.query_row(
        "INSERT INTO problems (frontend_id, title, difficulty, tags, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(frontend_id) DO UPDATE SET difficulty = COALESCE(difficulty, excluded.difficulty)
         RETURNING id",
        params![id, title, difficulty, tags, now],
        |r| r.get(0),
    )?)
}

/// Creates a list from imported problems; duplicates are dropped, order is kept.
/// Fails as a whole if any problem is unknown and has no title.
pub fn create(conn: &mut Connection, input: NewList) -> AppResult<ListSummary> {
    let name = input.name.trim();
    if name.is_empty() {
        return Err(AppError::Invalid("list name is required".into()));
    }
    let tx = conn.transaction()?;
    let taken: bool = tx.query_row(
        "SELECT EXISTS (SELECT 1 FROM problem_lists WHERE name = ?1)",
        [name],
        |r| r.get(0),
    )?;
    if taken {
        return Err(AppError::Invalid(format!("list `{name}` already exists")));
    }
    let now = now_utc();
    tx.execute(
        "INSERT INTO problem_lists (name, description, created_at) VALUES (?1, ?2, ?3)",
        params![name, input.description.trim(), now],
    )?;
    let list_id = tx.last_insert_rowid();
    let mut position: i64 = 0;
    for item in &input.items {
        let problem_id = upsert_problem(&tx, item, &now)?;
        let added = tx.execute(
            "INSERT OR IGNORE INTO problem_list_items (list_id, problem_id, position)
             VALUES (?1, ?2, ?3)",
            params![list_id, problem_id, position],
        )?;
        position += added as i64;
    }
    if position == 0 {
        return Err(AppError::Invalid("list has no problems".into()));
    }
    tx.commit()?;
    get(conn, list_id)
}

pub fn remove(conn: &Connection, id: i64) -> AppResult<()> {
    let changed = conn.execute("DELETE FROM problem_lists WHERE id = ?1", [id])?;
    if changed == 0 {
        return Err(AppError::NotFound("problem list"));
    }
    Ok(())
}

/// Creates the built-in Hot 100 list on first start.
pub fn ensure_builtin(conn: &mut Connection) -> AppResult<()> {
    if db::get_meta(conn, SEEDED_KEY)?.is_some() {
        return Ok(());
    }
    let taken: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM problem_lists WHERE name = ?1)",
        [BUILTIN_NAME],
        |r| r.get(0),
    )?;
    if !taken {
        let items = catalog::builtin_all()
            .iter()
            .map(|p| ImportItem {
                frontend_id: p.frontend_id.clone(),
                title: Some(p.title.clone()),
                difficulty: p.difficulty.clone(),
            })
            .collect();
        create(
            conn,
            NewList {
                name: BUILTIN_NAME.into(),
                description: BUILTIN_DESCRIPTION.into(),
                items,
            },
        )?;
    }
    db::set_meta(conn, SEEDED_KEY, "1")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::open_in_memory;
    use crate::services::tasks::{NewTask, Status, add, set_status};

    fn item(id: &str, title: Option<&str>) -> ImportItem {
        ImportItem {
            frontend_id: id.into(),
            title: title.map(Into::into),
            difficulty: None,
        }
    }

    fn new_list(name: &str, items: Vec<ImportItem>) -> NewList {
        NewList {
            name: name.into(),
            description: String::new(),
            items,
        }
    }

    #[test]
    fn builtin_list_is_seeded_once_and_tracks_progress() {
        let mut conn = open_in_memory().unwrap();
        ensure_builtin(&mut conn).unwrap();
        ensure_builtin(&mut conn).unwrap();
        let lists = list(&conn).unwrap();
        assert_eq!(lists.len(), 1);
        assert_eq!(
            (lists[0].total as usize, lists[0].done),
            (catalog::builtin_all().len(), 0)
        );

        let t = add(&mut conn, NewTask::lc("2026-12-02", "206")).unwrap();
        set_status(&conn, t.id, Status::Done).unwrap();
        add(&mut conn, NewTask::lc("2026-12-02", "146")).unwrap();
        assert_eq!(get(&conn, lists[0].id).unwrap().done, 1);

        let rows = items(&conn, lists[0].id).unwrap();
        let find = |id: &str| rows.iter().find(|i| i.frontend_id == id).unwrap();
        assert_eq!((find("206").done_count, find("206").planned), (1, false));
        assert!(find("146").planned);

        remove(&conn, lists[0].id).unwrap();
        ensure_builtin(&mut conn).unwrap();
        assert!(
            list(&conn).unwrap().is_empty(),
            "a deleted built-in list stays deleted"
        );
    }

    #[test]
    fn import_validates_dedupes_and_rolls_back() {
        let mut conn = open_in_memory().unwrap();
        assert!(create(&mut conn, new_list("x", vec![item("99999", None)])).is_err());
        assert!(list(&conn).unwrap().is_empty(), "failed import rolls back");

        let l = create(
            &mut conn,
            new_list(
                "自选",
                vec![
                    item("206", None),
                    item("206", None),
                    item("99999", Some("自定义题")),
                ],
            ),
        )
        .unwrap();
        assert_eq!(l.total, 2);
        let rows = items(&conn, l.id).unwrap();
        assert_eq!(
            rows.iter()
                .map(|i| i.frontend_id.as_str())
                .collect::<Vec<_>>(),
            ["206", "99999"]
        );

        assert!(create(&mut conn, new_list("自选", vec![item("1", None)])).is_err());
        assert!(create(&mut conn, new_list(" ", vec![item("1", None)])).is_err());
        assert!(create(&mut conn, new_list("空", vec![])).is_err());
        assert!(items(&conn, 999).is_err());
    }
}
