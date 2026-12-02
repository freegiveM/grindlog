//! Daily tasks (check-in items). In M1 every task owns exactly one attempt
//! row that carries its note, duration and independence flag.

use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};

use super::catalog;
use crate::day::{now_utc, parse_day};
use crate::error::{AppError, AppResult};

#[derive(Debug, Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    #[default]
    Learn,
    Review,
}

impl Mode {
    fn as_str(self) -> &'static str {
        match self {
            Mode::Learn => "learn",
            Mode::Review => "review",
        }
    }
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Planned,
    Done,
    Skipped,
}

impl Status {
    fn as_str(self) -> &'static str {
        match self {
            Status::Planned => "planned",
            Status::Done => "done",
            Status::Skipped => "skipped",
        }
    }
}

/// What a task is about. Adding a new record type means adding a variant.
#[derive(Debug, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "lowercase",
    rename_all_fields = "camelCase"
)]
pub enum Subject {
    Lc {
        frontend_id: String,
        /// Empty means "take it from the catalog".
        #[serde(default)]
        title: String,
        #[serde(default)]
        difficulty: Option<String>,
    },
    Bagu {
        category: String,
        subject: String,
        #[serde(default)]
        point: String,
    },
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewTask {
    pub day: String,
    #[serde(flatten)]
    pub subject: Subject,
    #[serde(default)]
    pub mode: Mode,
    #[serde(default)]
    pub note: String,
    /// Record as already completed (quick check-in / backfill).
    #[serde(default)]
    pub done: bool,
    #[serde(default)]
    pub duration_min: Option<i64>,
    #[serde(default)]
    pub independent: Option<bool>,
}

#[cfg(test)]
impl NewTask {
    /// Planned LeetCode task whose title comes from the catalog.
    pub fn lc(day: &str, frontend_id: &str) -> Self {
        NewTask {
            day: day.into(),
            subject: Subject::Lc {
                frontend_id: frontend_id.into(),
                title: String::new(),
                difficulty: None,
            },
            mode: Mode::Learn,
            note: String::new(),
            done: false,
            duration_min: None,
            independent: None,
        }
    }
}

/// Full replacement of the editable fields of a task.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskEdit {
    pub mode: Mode,
    #[serde(default)]
    pub note: String,
    pub duration_min: Option<i64>,
    pub independent: Option<bool>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskView {
    pub id: i64,
    pub day: String,
    pub kind: String,
    pub mode: String,
    pub status: String,
    pub source: String,
    pub sort_order: i64,
    pub completed_at: Option<String>,
    pub frontend_id: Option<String>,
    pub title: Option<String>,
    pub difficulty: Option<String>,
    pub category: Option<String>,
    pub subject: Option<String>,
    pub point: Option<String>,
    pub attempt_no: i64,
    pub duration_min: Option<i64>,
    pub independent: Option<bool>,
    pub note: String,
    /// Original day of a task that was carried over.
    pub carried_from: Option<String>,
    /// Due day of the open review of this problem / topic.
    pub review_due: Option<String>,
}

pub(crate) const SELECT_VIEW: &str = "
    SELECT t.id, t.day, t.kind, t.mode, t.status, t.source, t.sort_order, t.completed_at,
           p.frontend_id, p.title, p.difficulty, tp.category, tp.subject, tp.point,
           COALESCE(a.attempt_no, 1), a.duration_min, a.independent, COALESCE(a.note, ''),
           t.carried_from,
           (SELECT MIN(r.due_day) FROM reviews r
             WHERE r.done_at IS NULL
               AND r.problem_id IS t.problem_id AND r.topic_id IS t.topic_id)
    FROM tasks t
    LEFT JOIN problems p ON p.id = t.problem_id
    LEFT JOIN topics tp ON tp.id = t.topic_id
    LEFT JOIN attempts a ON a.task_id = t.id
    WHERE t.deleted_at IS NULL";

pub(crate) fn to_view(r: &Row) -> rusqlite::Result<TaskView> {
    Ok(TaskView {
        id: r.get(0)?,
        day: r.get(1)?,
        kind: r.get(2)?,
        mode: r.get(3)?,
        status: r.get(4)?,
        source: r.get(5)?,
        sort_order: r.get(6)?,
        completed_at: r.get(7)?,
        frontend_id: r.get(8)?,
        title: r.get(9)?,
        difficulty: r.get(10)?,
        category: r.get(11)?,
        subject: r.get(12)?,
        point: r.get(13)?,
        attempt_no: r.get(14)?,
        duration_min: r.get(15)?,
        independent: r.get(16)?,
        note: r.get(17)?,
        carried_from: r.get(18)?,
        review_due: r.get(19)?,
    })
}

fn required(value: &str, field: &str) -> AppResult<String> {
    let v = value.trim();
    if v.is_empty() {
        return Err(AppError::Invalid(format!("{field} is required")));
    }
    Ok(v.to_owned())
}

pub fn list(conn: &Connection, day: &str) -> AppResult<Vec<TaskView>> {
    parse_day(day)?;
    let mut stmt = conn.prepare(&format!(
        "{SELECT_VIEW} AND t.day = ?1 ORDER BY t.sort_order, t.id"
    ))?;
    let rows = stmt.query_map([day], to_view)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

pub fn get(conn: &Connection, id: i64) -> AppResult<TaskView> {
    conn.query_row(&format!("{SELECT_VIEW} AND t.id = ?1"), [id], to_view)
        .optional()?
        .ok_or(AppError::NotFound("task"))
}

/// Entity references of a task after its subject has been upserted.
struct Resolved {
    kind: &'static str,
    problem_id: Option<i64>,
    topic_id: Option<i64>,
    raw_text: Option<String>,
}

fn resolve_subject(conn: &Connection, subject: &Subject, now: &str) -> AppResult<Resolved> {
    match subject {
        Subject::Lc {
            frontend_id,
            title,
            difficulty,
        } => {
            let frontend_id = required(frontend_id, "problem id")?;
            // A bare problem id is enough: title, difficulty and tags come from the catalog.
            let known = catalog::lookup(conn, &frontend_id)?;
            let title = match title.trim() {
                "" => known.as_ref().map(|p| p.title.clone()).ok_or_else(|| {
                    AppError::Invalid(format!("unknown problem {frontend_id}, title is required"))
                })?,
                t => t.to_owned(),
            };
            let difficulty = difficulty
                .as_deref()
                .map(str::trim)
                .filter(|d| !d.is_empty())
                .map(str::to_owned)
                .or_else(|| known.as_ref().and_then(|p| p.difficulty.clone()));
            let tags = known.map(|p| p.tags).unwrap_or_default();
            let tags = serde_json::to_string(&tags).unwrap_or_else(|_| "[]".into());
            let id = conn.query_row(
                "INSERT INTO problems (frontend_id, title, difficulty, tags, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(frontend_id) DO UPDATE SET
                   title = excluded.title,
                   difficulty = COALESCE(excluded.difficulty, difficulty)
                 RETURNING id",
                params![frontend_id, title, difficulty, tags, now],
                |r| r.get(0),
            )?;
            Ok(Resolved {
                kind: "lc",
                problem_id: Some(id),
                topic_id: None,
                raw_text: None,
            })
        }
        Subject::Bagu {
            category,
            subject,
            point,
        } => {
            let (category, subject, point) = (
                required(category, "category")?,
                required(subject, "subject")?,
                point.trim().to_owned(),
            );
            let raw = format!("{subject} {point}").trim().to_owned();
            let id = conn.query_row(
                "INSERT INTO topics (category, subject, point, created_at) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(category, subject, point) DO UPDATE SET category = excluded.category
                 RETURNING id",
                params![category, subject, point, now],
                |r| r.get(0),
            )?;
            Ok(Resolved {
                kind: "bagu",
                problem_id: None,
                topic_id: Some(id),
                raw_text: Some(raw),
            })
        }
    }
}

pub fn add(conn: &mut Connection, input: NewTask) -> AppResult<TaskView> {
    parse_day(&input.day)?;
    if input.duration_min.is_some_and(|m| m < 0) {
        return Err(AppError::Invalid("duration must not be negative".into()));
    }
    let today = super::today(conn)?;
    let now = now_utc();
    let tx = conn.transaction()?;

    let Resolved {
        kind,
        problem_id,
        topic_id,
        raw_text,
    } = resolve_subject(&tx, &input.subject, &now)?;
    let source = if input.day < today {
        "backfill"
    } else {
        "planned"
    };
    let (status, completed_at) = if input.done {
        ("done", Some(now.as_str()))
    } else {
        ("planned", None)
    };

    tx.execute(
        "INSERT INTO tasks (day, kind, problem_id, topic_id, raw_text, mode, status, source,
                            sort_order, completed_at, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8,
                 (SELECT COALESCE(MAX(sort_order), 0) + 1 FROM tasks WHERE day = ?1),
                 ?9, ?10, ?10)",
        params![
            input.day,
            kind,
            problem_id,
            topic_id,
            raw_text,
            input.mode.as_str(),
            status,
            source,
            completed_at,
            now
        ],
    )?;
    let id = tx.last_insert_rowid();
    let attempt_no: i64 = tx.query_row(
        "SELECT COUNT(*) FROM tasks WHERE deleted_at IS NULL AND problem_id IS ?1 AND topic_id IS ?2",
        params![problem_id, topic_id],
        |r| r.get(0),
    )?;
    tx.execute(
        "INSERT INTO attempts (task_id, attempt_no, duration_min, independent, note, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            id,
            attempt_no,
            input.duration_min,
            input.independent,
            input.note.trim(),
            now
        ],
    )?;
    if input.done {
        super::reviews::settle(&tx, id)?;
    }
    tx.commit()?;
    get(conn, id)
}

pub fn update(conn: &mut Connection, id: i64, edit: TaskEdit) -> AppResult<TaskView> {
    if edit.duration_min.is_some_and(|m| m < 0) {
        return Err(AppError::Invalid("duration must not be negative".into()));
    }
    let tx = conn.transaction()?;
    let changed = tx.execute(
        "UPDATE tasks SET mode = ?2, updated_at = ?3 WHERE id = ?1 AND deleted_at IS NULL",
        params![id, edit.mode.as_str(), now_utc()],
    )?;
    if changed == 0 {
        return Err(AppError::NotFound("task"));
    }
    tx.execute(
        "UPDATE attempts SET note = ?2, duration_min = ?3, independent = ?4 WHERE task_id = ?1",
        params![id, edit.note.trim(), edit.duration_min, edit.independent],
    )?;
    tx.commit()?;
    get(conn, id)
}

pub fn set_status(conn: &Connection, id: i64, status: Status) -> AppResult<TaskView> {
    let changed = conn.execute(
        "UPDATE tasks
         SET status = ?2,
             completed_at = CASE WHEN ?2 = 'done' THEN ?3 ELSE NULL END,
             updated_at = ?3
         WHERE id = ?1 AND deleted_at IS NULL",
        params![id, status.as_str(), now_utc()],
    )?;
    if changed == 0 {
        return Err(AppError::NotFound("task"));
    }
    if matches!(status, Status::Done) {
        super::reviews::settle(conn, id)?;
    }
    get(conn, id)
}

/// Number of unfinished tasks scheduled before `day`.
pub fn overdue_count(conn: &Connection, day: &str) -> AppResult<i64> {
    parse_day(day)?;
    Ok(conn.query_row(
        "SELECT COUNT(*) FROM tasks WHERE deleted_at IS NULL AND status = 'planned' AND day < ?1",
        [day],
        |r| r.get(0),
    )?)
}

/// Moves every unfinished task scheduled before `day` onto `day`, keeping the
/// first original day in `carried_from`. Returns how many tasks moved.
pub fn carry_over(conn: &mut Connection, day: &str) -> AppResult<usize> {
    parse_day(day)?;
    let tx = conn.transaction()?;
    let base: i64 = tx.query_row(
        "SELECT COALESCE(MAX(sort_order), 0) FROM tasks WHERE day = ?1",
        [day],
        |r| r.get(0),
    )?;
    let moved = tx.execute(
        "UPDATE tasks
         SET carried_from = COALESCE(carried_from, day), day = ?1,
             sort_order = ?2 + sort_order, updated_at = ?3
         WHERE deleted_at IS NULL AND status = 'planned' AND day < ?1",
        params![day, base, now_utc()],
    )?;
    tx.commit()?;
    Ok(moved)
}

/// Soft delete, so a mistaken delete can be restored later.
pub fn remove(conn: &Connection, id: i64) -> AppResult<()> {
    let now = now_utc();
    let changed = conn.execute(
        "UPDATE tasks SET deleted_at = ?2, updated_at = ?2 WHERE id = ?1 AND deleted_at IS NULL",
        params![id, now],
    )?;
    if changed == 0 {
        return Err(AppError::NotFound("task"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::open_in_memory;

    fn lc(day: &str, id: &str) -> NewTask {
        NewTask {
            day: day.into(),
            subject: Subject::Lc {
                frontend_id: id.into(),
                title: "反转链表".into(),
                difficulty: Some("easy".into()),
            },
            mode: Mode::Learn,
            note: String::new(),
            done: false,
            duration_min: None,
            independent: None,
        }
    }

    #[test]
    fn task_lifecycle() {
        let mut conn = open_in_memory().unwrap();
        let first = add(&mut conn, lc("2026-12-02", "206")).unwrap();
        assert_eq!((first.status.as_str(), first.attempt_no), ("planned", 1));
        assert_eq!(first.title.as_deref(), Some("反转链表"));

        let done = set_status(&conn, first.id, Status::Done).unwrap();
        assert!(done.completed_at.is_some());

        let edit = TaskEdit {
            mode: Mode::Review,
            note: " 头插法 ".into(),
            duration_min: Some(15),
            independent: Some(true),
        };
        let edited = update(&mut conn, first.id, edit).unwrap();
        assert_eq!(
            (
                edited.note.as_str(),
                edited.duration_min,
                edited.independent
            ),
            ("头插法", Some(15), Some(true))
        );

        let second = add(&mut conn, lc("2026-12-03", "206")).unwrap();
        assert_eq!(
            second.attempt_no, 2,
            "same problem counts as another attempt"
        );

        remove(&conn, first.id).unwrap();
        assert!(list(&conn, "2026-12-02").unwrap().is_empty());
        assert!(matches!(
            remove(&conn, first.id),
            Err(AppError::NotFound(_))
        ));
    }

    #[test]
    fn bare_problem_id_uses_catalog() {
        let mut conn = open_in_memory().unwrap();
        let t = add(&mut conn, NewTask::lc("2026-12-02", "146")).unwrap();
        assert_eq!(
            (t.title.as_deref(), t.difficulty.as_deref()),
            (Some("LRU 缓存"), Some("medium"))
        );
        assert!(add(&mut conn, NewTask::lc("2026-12-02", "99999")).is_err());
    }

    #[test]
    fn carries_unfinished_tasks_forward() {
        let mut conn = open_in_memory().unwrap();
        let a = add(&mut conn, NewTask::lc("2026-11-01", "206")).unwrap();
        let b = add(&mut conn, NewTask::lc("2026-11-01", "146")).unwrap();
        set_status(&conn, b.id, Status::Done).unwrap();

        assert_eq!(overdue_count(&conn, "2026-11-05").unwrap(), 1);
        assert_eq!(carry_over(&mut conn, "2026-11-05").unwrap(), 1);
        let moved = get(&conn, a.id).unwrap();
        assert_eq!(
            (moved.day.as_str(), moved.carried_from.as_deref()),
            ("2026-11-05", Some("2026-11-01"))
        );
        assert_eq!(get(&conn, b.id).unwrap().day, "2026-11-01");
        assert_eq!(overdue_count(&conn, "2026-11-05").unwrap(), 0);
    }

    #[test]
    fn rejects_invalid_input() {
        let mut conn = open_in_memory().unwrap();
        assert!(add(&mut conn, lc("2026/12/02", "206")).is_err());
        assert!(add(&mut conn, lc("2026-12-02", "  ")).is_err());
    }
}
