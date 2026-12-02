//! Review queue: a problem or topic due for another look on a given day.
//! At most one open review exists per subject, and finishing that subject on
//! or after the due day settles it automatically.

use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::Serialize;

use crate::day::{now_utc, parse_day};
use crate::error::{AppError, AppResult};

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewView {
    pub id: i64,
    pub kind: String,
    pub frontend_id: Option<String>,
    pub title: Option<String>,
    pub difficulty: Option<String>,
    pub category: Option<String>,
    pub subject: Option<String>,
    pub point: Option<String>,
    pub due_day: String,
    pub done_at: Option<String>,
    pub created_from_task_id: Option<i64>,
    /// Latest day the subject was completed.
    pub last_day: Option<String>,
    pub done_count: i64,
    /// Most recent non-empty note on the subject.
    pub last_note: String,
}

const SELECT_VIEW: &str = "
    SELECT r.id, r.kind, p.frontend_id, p.title, p.difficulty, tp.category, tp.subject, tp.point,
           r.due_day, r.done_at, r.created_from_task_id,
           (SELECT MAX(t.day) FROM tasks t
             WHERE t.deleted_at IS NULL AND t.status = 'done'
               AND t.problem_id IS r.problem_id AND t.topic_id IS r.topic_id),
           (SELECT COUNT(*) FROM tasks t
             WHERE t.deleted_at IS NULL AND t.status = 'done'
               AND t.problem_id IS r.problem_id AND t.topic_id IS r.topic_id),
           COALESCE((SELECT a.note FROM tasks t JOIN attempts a ON a.task_id = t.id
             WHERE t.deleted_at IS NULL AND a.note <> ''
               AND t.problem_id IS r.problem_id AND t.topic_id IS r.topic_id
             ORDER BY t.day DESC, t.id DESC LIMIT 1), '')
    FROM reviews r
    LEFT JOIN problems p ON p.id = r.problem_id
    LEFT JOIN topics tp ON tp.id = r.topic_id";

fn to_view(r: &Row) -> rusqlite::Result<ReviewView> {
    Ok(ReviewView {
        id: r.get(0)?,
        kind: r.get(1)?,
        frontend_id: r.get(2)?,
        title: r.get(3)?,
        difficulty: r.get(4)?,
        category: r.get(5)?,
        subject: r.get(6)?,
        point: r.get(7)?,
        due_day: r.get(8)?,
        done_at: r.get(9)?,
        created_from_task_id: r.get(10)?,
        last_day: r.get(11)?,
        done_count: r.get(12)?,
        last_note: r.get(13)?,
    })
}

/// Open reviews, earliest due first.
pub fn list(conn: &Connection) -> AppResult<Vec<ReviewView>> {
    let mut stmt = conn.prepare(&format!(
        "{SELECT_VIEW} WHERE r.done_at IS NULL ORDER BY r.due_day, r.id"
    ))?;
    let rows = stmt.query_map([], to_view)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

pub fn get(conn: &Connection, id: i64) -> AppResult<ReviewView> {
    conn.query_row(&format!("{SELECT_VIEW} WHERE r.id = ?1"), [id], to_view)
        .optional()?
        .ok_or(AppError::NotFound("review"))
}

/// Marks the subject of `task_id` for review on `due_day`; an existing open
/// review of the same subject is moved instead of duplicated.
pub fn schedule(conn: &mut Connection, task_id: i64, due_day: &str) -> AppResult<ReviewView> {
    parse_day(due_day)?;
    let tx = conn.transaction()?;
    let (kind, problem_id, topic_id): (String, Option<i64>, Option<i64>) = tx
        .query_row(
            "SELECT kind, problem_id, topic_id FROM tasks WHERE id = ?1 AND deleted_at IS NULL",
            [task_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?
        .ok_or(AppError::NotFound("task"))?;
    let open: Option<i64> = tx
        .query_row(
            "SELECT id FROM reviews WHERE done_at IS NULL AND problem_id IS ?1 AND topic_id IS ?2",
            params![problem_id, topic_id],
            |r| r.get(0),
        )
        .optional()?;
    let id = match open {
        Some(id) => {
            tx.execute(
                "UPDATE reviews SET due_day = ?2 WHERE id = ?1",
                params![id, due_day],
            )?;
            id
        }
        None => {
            tx.execute(
                "INSERT INTO reviews (kind, problem_id, topic_id, due_day, created_from_task_id)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![kind, problem_id, topic_id, due_day, task_id],
            )?;
            tx.last_insert_rowid()
        }
    };
    tx.commit()?;
    get(conn, id)
}

/// Moves an open review to another day.
pub fn reschedule(conn: &Connection, id: i64, due_day: &str) -> AppResult<ReviewView> {
    parse_day(due_day)?;
    let changed = conn.execute(
        "UPDATE reviews SET due_day = ?2 WHERE id = ?1 AND done_at IS NULL",
        params![id, due_day],
    )?;
    if changed == 0 {
        return Err(AppError::NotFound("review"));
    }
    get(conn, id)
}

/// Closes an open review, optionally queuing the next round on `next_due`.
pub fn complete(conn: &mut Connection, id: i64, next_due: Option<&str>) -> AppResult<()> {
    if let Some(day) = next_due {
        parse_day(day)?;
    }
    let tx = conn.transaction()?;
    let changed = tx.execute(
        "UPDATE reviews SET done_at = ?2 WHERE id = ?1 AND done_at IS NULL",
        params![id, now_utc()],
    )?;
    if changed == 0 {
        return Err(AppError::NotFound("review"));
    }
    if let Some(day) = next_due {
        tx.execute(
            "INSERT INTO reviews (kind, problem_id, topic_id, due_day, created_from_task_id)
             SELECT kind, problem_id, topic_id, ?2, created_from_task_id FROM reviews WHERE id = ?1",
            params![id, day],
        )?;
    }
    tx.commit()?;
    Ok(())
}

/// Drops a review from the queue.
pub fn remove(conn: &Connection, id: i64) -> AppResult<()> {
    let changed = conn.execute("DELETE FROM reviews WHERE id = ?1", [id])?;
    if changed == 0 {
        return Err(AppError::NotFound("review"));
    }
    Ok(())
}

/// Closes open reviews that `task_id` satisfies: same subject, done on or after the due day.
pub(crate) fn settle(conn: &Connection, task_id: i64) -> AppResult<()> {
    conn.execute(
        "UPDATE reviews SET done_at = ?2
         WHERE done_at IS NULL AND EXISTS (
           SELECT 1 FROM tasks t
           WHERE t.id = ?1 AND t.deleted_at IS NULL AND t.status = 'done'
             AND t.problem_id IS reviews.problem_id AND t.topic_id IS reviews.topic_id
             AND t.day >= reviews.due_day)",
        params![task_id, now_utc()],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::open_in_memory;
    use crate::services::tasks::{self, NewTask, Status, add, set_status};

    #[test]
    fn schedule_keeps_one_open_review_per_subject() {
        let mut conn = open_in_memory().unwrap();
        let t = add(&mut conn, NewTask::lc("2026-11-01", "206")).unwrap();
        set_status(&conn, t.id, Status::Done).unwrap();

        let r = schedule(&mut conn, t.id, "2026-11-04").unwrap();
        assert_eq!(
            (
                r.frontend_id.as_deref(),
                r.done_count,
                r.last_day.as_deref()
            ),
            (Some("206"), 1, Some("2026-11-01"))
        );
        let again = schedule(&mut conn, t.id, "2026-11-08").unwrap();
        assert_eq!(again.id, r.id);

        let open = list(&conn).unwrap();
        assert_eq!((open.len(), open[0].due_day.as_str()), (1, "2026-11-08"));
        assert_eq!(
            tasks::get(&conn, t.id).unwrap().review_due.as_deref(),
            Some("2026-11-08")
        );
    }

    #[test]
    fn finishing_on_or_after_due_day_settles_review() {
        let mut conn = open_in_memory().unwrap();
        let t = add(&mut conn, NewTask::lc("2026-11-01", "206")).unwrap();
        schedule(&mut conn, t.id, "2026-11-04").unwrap();

        // Done before the due day: still pending.
        set_status(&conn, t.id, Status::Done).unwrap();
        assert_eq!(list(&conn).unwrap().len(), 1);

        let later = add(&mut conn, NewTask::lc("2026-11-04", "206")).unwrap();
        set_status(&conn, later.id, Status::Done).unwrap();
        assert!(list(&conn).unwrap().is_empty());
        assert_eq!(tasks::get(&conn, later.id).unwrap().review_due, None);
    }

    #[test]
    fn complete_reschedule_and_remove() {
        let mut conn = open_in_memory().unwrap();
        let t = add(&mut conn, NewTask::lc("2026-11-01", "146")).unwrap();
        let r = schedule(&mut conn, t.id, "2026-11-02").unwrap();

        complete(&mut conn, r.id, Some("2026-11-09")).unwrap();
        let open = list(&conn).unwrap();
        assert_eq!((open.len(), open[0].due_day.as_str()), (1, "2026-11-09"));
        assert!(complete(&mut conn, r.id, None).is_err(), "already closed");

        let moved = reschedule(&conn, open[0].id, "2026-11-10").unwrap();
        assert_eq!(moved.due_day, "2026-11-10");
        remove(&conn, moved.id).unwrap();
        assert!(list(&conn).unwrap().is_empty());
        assert!(schedule(&mut conn, t.id, "11/10").is_err());
    }
}
