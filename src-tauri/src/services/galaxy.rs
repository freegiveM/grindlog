//! Read side of the galaxy page: star nodes per dimension and the data behind
//! the detail sidebar. All-time scores come from the `topic_stats` cache; the
//! 30 / 90 day windows are computed live with the same formula.

use chrono::{Duration, NaiveDate};
use rusqlite::Connection;
use serde::Serialize;

use super::insights::{self, DIM_BAGU_POINT, DIM_BAGU_SUBJECT, DIM_LC_PATTERN, StatRow};
use super::tasks::{SELECT_VIEW, TaskView, to_view};
use crate::error::{AppError, AppResult};

/// Allowed time windows in days; `None` means all time.
pub const WINDOWS: &[i64] = &[30, 90];
const RECENT_LIMIT: i64 = 8;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GalaxyDetail {
    pub count: i64,
    pub learn_count: i64,
    pub review_count: i64,
    pub first_day: Option<String>,
    pub last_day: Option<String>,
    /// Earliest open review among the node's problems / topics.
    pub next_review: Option<String>,
    /// Newest first, at most a handful.
    pub recent: Vec<TaskView>,
}

/// Subquery selecting the ids of the tasks behind one node; `?1` is the key.
fn task_ids(dim: &str) -> AppResult<&'static str> {
    match dim {
        DIM_BAGU_SUBJECT => Ok("SELECT x.id FROM tasks x
             JOIN topics o ON o.id = x.topic_id
             JOIN topics k ON k.id = COALESCE(o.merged_into, o.id)
             WHERE x.kind = 'bagu' AND k.category || '/' || k.subject = ?1"),
        DIM_BAGU_POINT => Ok("SELECT x.id FROM tasks x
             JOIN topics o ON o.id = x.topic_id
             WHERE x.kind = 'bagu' AND CAST(COALESCE(o.merged_into, o.id) AS TEXT) = ?1"),
        DIM_LC_PATTERN => Ok("SELECT x.id FROM tasks x
             JOIN problem_patterns pp ON pp.problem_id = x.problem_id
             WHERE x.kind = 'lc' AND (pp.primary_pattern = ?1 OR pp.secondary_pattern = ?1)"),
        other => Err(AppError::Invalid(format!(
            "unknown galaxy dimension `{other}`"
        ))),
    }
}

/// Nodes of `dim`, largest score first.
pub fn nodes(conn: &Connection, dim: &str, window_days: Option<i64>) -> AppResult<Vec<StatRow>> {
    task_ids(dim)?;
    let mut rows = match window_days {
        None => {
            let mut st = conn.prepare(
                "SELECT key, label, group_name, score, count, last_day
                 FROM topic_stats WHERE dim = ?1",
            )?;
            st.query_map([dim], |r| {
                Ok(StatRow {
                    key: r.get(0)?,
                    label: r.get(1)?,
                    group: r.get(2)?,
                    score: r.get(3)?,
                    count: r.get(4)?,
                    last_day: r.get(5)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?
        }
        Some(n) if WINDOWS.contains(&n) => {
            let today = super::today(conn)?;
            let since = NaiveDate::parse_from_str(&today, "%Y-%m-%d")
                .map_err(|e| AppError::Invalid(e.to_string()))?
                - Duration::days(n - 1);
            let since = since.format("%Y-%m-%d").to_string();
            insights::window(conn, dim, &today, insights::half_life(conn)?, &since)?
        }
        Some(n) => {
            return Err(AppError::Invalid(format!("unsupported window: {n} days")));
        }
    };
    rows.sort_by(|a, b| b.score.total_cmp(&a.score).then_with(|| a.key.cmp(&b.key)));
    Ok(rows)
}

/// Detail sidebar of one node. Unknown keys give an empty detail.
pub fn detail(conn: &Connection, dim: &str, key: &str) -> AppResult<GalaxyDetail> {
    let ids = task_ids(dim)?;
    let (count, learn_count, review_count, first_day, last_day): (
        i64,
        i64,
        i64,
        Option<String>,
        Option<String>,
    ) = conn.query_row(
        &format!(
            "SELECT COUNT(*), COALESCE(SUM(mode = 'learn'), 0), COALESCE(SUM(mode = 'review'), 0),
                    MIN(day), MAX(day)
             FROM tasks WHERE status = 'done' AND deleted_at IS NULL AND id IN ({ids})"
        ),
        [key],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
    )?;
    let next_review: Option<String> = conn.query_row(
        &format!(
            "SELECT MIN(due_day) FROM reviews WHERE done_at IS NULL AND (
                topic_id IN (SELECT topic_id FROM tasks WHERE id IN ({ids}))
                OR problem_id IN (SELECT problem_id FROM tasks WHERE id IN ({ids})))"
        ),
        [key],
        |r| r.get(0),
    )?;
    let mut st = conn.prepare(&format!(
        "{SELECT_VIEW} AND t.status = 'done' AND t.id IN ({ids})
         ORDER BY t.day DESC, t.id DESC LIMIT {RECENT_LIMIT}"
    ))?;
    let recent = st
        .query_map([key], to_view)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(GalaxyDetail {
        count,
        learn_count,
        review_count,
        first_day,
        last_day,
        next_review,
        recent,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::open_in_memory;
    use crate::services::tasks::{self, Mode, NewTask, Subject};

    fn shift(day: &str, days: i64) -> String {
        (NaiveDate::parse_from_str(day, "%Y-%m-%d").unwrap() + Duration::days(days))
            .format("%Y-%m-%d")
            .to_string()
    }

    fn bagu(conn: &mut Connection, day: &str, category: &str, subject: &str, mode: Mode) {
        tasks::add(
            conn,
            NewTask {
                day: day.into(),
                subject: Subject::Bagu {
                    category: category.into(),
                    subject: subject.into(),
                    point: String::new(),
                },
                mode,
                note: String::new(),
                done: true,
                duration_min: None,
                independent: None,
            },
        )
        .unwrap();
    }

    #[test]
    fn nodes_by_window_and_detail() {
        let mut conn = open_in_memory().unwrap();
        let today = crate::services::today(&conn).unwrap();
        let old = shift(&today, -60);
        bagu(&mut conn, &today, "Java", "HashMap", Mode::Review);
        bagu(&mut conn, &old, "Java", "HashMap", Mode::Learn);
        bagu(&mut conn, &old, "OS", "零拷贝", Mode::Learn);
        insights::refresh(&mut conn, chrono::Utc::now()).unwrap();

        let all = nodes(&conn, DIM_BAGU_SUBJECT, None).unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!((all[0].key.as_str(), all[0].count), ("Java/HashMap", 2));
        let recent = nodes(&conn, DIM_BAGU_SUBJECT, Some(30)).unwrap();
        assert_eq!(recent.len(), 1);
        assert_eq!(recent[0].count, 1);
        assert_eq!(nodes(&conn, DIM_BAGU_SUBJECT, Some(90)).unwrap().len(), 2);
        assert!(nodes(&conn, DIM_BAGU_SUBJECT, Some(7)).is_err());
        assert!(nodes(&conn, "nope", None).is_err());

        let d = detail(&conn, DIM_BAGU_SUBJECT, "Java/HashMap").unwrap();
        assert_eq!((d.count, d.learn_count, d.review_count), (2, 1, 1));
        assert_eq!(d.first_day.as_deref(), Some(old.as_str()));
        assert_eq!(d.recent.len(), 2);
        assert_eq!(d.recent[0].day, today);
        let empty = detail(&conn, DIM_LC_PATTERN, "动态规划").unwrap();
        assert_eq!((empty.count, empty.recent.len()), (0, 0));
    }
}
