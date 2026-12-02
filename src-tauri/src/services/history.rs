//! Read-only views over past records: month calendar, search, per-subject history.

use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;

use super::tasks::{SELECT_VIEW, TaskView, to_view};
use crate::day::parse_day;
use crate::error::{AppError, AppResult};

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DaySummary {
    pub day: String,
    pub total: i64,
    pub done: i64,
    pub backfill: bool,
}

/// Per-day totals for a month (`YYYY-MM`); days without tasks are omitted.
pub fn month(conn: &Connection, month: &str) -> AppResult<Vec<DaySummary>> {
    parse_day(&format!("{month}-01"))?;
    by_prefix(conn, month)
}

/// Per-day totals of days starting with `prefix` (`YYYY` or `YYYY-MM`).
pub(crate) fn by_prefix(conn: &Connection, prefix: &str) -> AppResult<Vec<DaySummary>> {
    let mut stmt = conn.prepare(
        "SELECT day, COUNT(*), SUM(status = 'done'), MAX(source = 'backfill' AND status = 'done')
         FROM tasks
         WHERE deleted_at IS NULL AND day LIKE ?1 || '-%'
         GROUP BY day ORDER BY day",
    )?;
    let rows = stmt.query_map([prefix], |r| {
        Ok(DaySummary {
            day: r.get(0)?,
            total: r.get(1)?,
            done: r.get(2)?,
            backfill: r.get(3)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Exact problem id, or substring of title / category / subject / point / note.
pub fn search(conn: &Connection, query: &str) -> AppResult<Vec<TaskView>> {
    let q = query.trim();
    if q.is_empty() {
        return Ok(Vec::new());
    }
    let mut stmt = conn.prepare(&format!(
        "{SELECT_VIEW} AND (p.frontend_id = ?1 COLLATE NOCASE
            OR p.title LIKE ?2 OR tp.category LIKE ?2 OR tp.subject LIKE ?2
            OR tp.point LIKE ?2 OR a.note LIKE ?2)
         ORDER BY t.day DESC, t.id DESC LIMIT 200"
    ))?;
    let rows = stmt.query_map(params![q, format!("%{q}%")], to_view)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Every record of the same problem / topic as `task_id`, oldest first.
pub fn related(conn: &Connection, task_id: i64) -> AppResult<Vec<TaskView>> {
    let (problem_id, topic_id): (Option<i64>, Option<i64>) = conn
        .query_row(
            "SELECT problem_id, topic_id FROM tasks WHERE id = ?1",
            [task_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?
        .ok_or(AppError::NotFound("task"))?;
    let mut stmt = conn.prepare(&format!(
        "{SELECT_VIEW} AND t.problem_id IS ?1 AND t.topic_id IS ?2 ORDER BY t.day, t.id"
    ))?;
    let rows = stmt.query_map(params![problem_id, topic_id], to_view)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::open_in_memory;
    use crate::services::tasks::{NewTask, Status, add, set_status};

    #[test]
    fn month_search_and_related() {
        let mut conn = open_in_memory().unwrap();
        let a = add(&mut conn, NewTask::lc("2026-11-03", "206")).unwrap();
        set_status(&conn, a.id, Status::Done).unwrap();
        add(&mut conn, NewTask::lc("2026-11-03", "146")).unwrap();
        add(&mut conn, NewTask::lc("2026-11-20", "206")).unwrap();

        let days = month(&conn, "2026-11").unwrap();
        assert_eq!(days.len(), 2);
        assert_eq!(
            (days[0].total, days[0].done, days[0].backfill),
            (2, 1, true)
        );

        assert_eq!(search(&conn, "反转").unwrap().len(), 2);
        let history = related(&conn, a.id).unwrap();
        assert_eq!(
            history.iter().map(|t| t.attempt_no).collect::<Vec<_>>(),
            [1, 2]
        );
    }
}
