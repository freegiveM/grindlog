//! Aggregates for the stats page: streaks, distributions and weekly volume.
//! Every count is derived from completed tasks.

use std::collections::HashSet;

use chrono::{Datelike, NaiveDate};
use rusqlite::{Connection, Row, params};
use serde::Serialize;

use super::history::{self, DaySummary};
use crate::day::parse_day;
use crate::error::{AppError, AppResult};

pub const WEEKS: usize = 12;
const TOP_TAGS: i64 = 12;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Count {
    pub key: String,
    pub count: i64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WeekCount {
    /// Monday of the week.
    pub week_start: String,
    pub lc: i64,
    pub bagu: i64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StatsOverview {
    /// Consecutive check-in days ending today (or yesterday, if today is still open).
    pub current_streak: i64,
    pub best_streak: i64,
    pub active_days: i64,
    pub done_total: i64,
    pub problems_solved: i64,
    pub topics_studied: i64,
    /// Distinct solved problems per difficulty (`unknown` when not set).
    pub by_difficulty: Vec<Count>,
    /// Distinct solved problems per catalog tag, most frequent first.
    pub by_tag: Vec<Count>,
    /// Completed interview-prep records per category.
    pub by_category: Vec<Count>,
    /// The last `WEEKS` weeks, oldest first, ending with the current week.
    pub weekly: Vec<WeekCount>,
}

/// Per-day totals of a whole year.
pub fn year(conn: &Connection, year: i32) -> AppResult<Vec<DaySummary>> {
    if !(1970..=9999).contains(&year) {
        return Err(AppError::Invalid(format!("year out of range: {year}")));
    }
    history::by_prefix(conn, &format!("{year:04}"))
}

fn to_count(r: &Row) -> rusqlite::Result<Count> {
    Ok(Count {
        key: r.get(0)?,
        count: r.get(1)?,
    })
}

fn counts(conn: &Connection, sql: &str, limit: Option<i64>) -> AppResult<Vec<Count>> {
    let mut stmt = conn.prepare(sql)?;
    let rows = match limit {
        Some(n) => stmt.query_map([n], to_count)?.collect::<Result<_, _>>()?,
        None => stmt.query_map([], to_count)?.collect::<Result<_, _>>()?,
    };
    Ok(rows)
}

fn scalar(conn: &Connection, sql: &str) -> AppResult<i64> {
    Ok(conn.query_row(sql, [], |r| r.get(0))?)
}

/// `(current, best)` over sorted, distinct check-in days.
fn streaks(days: &[NaiveDate], today: NaiveDate) -> (i64, i64) {
    let mut best = 0;
    let mut run = 0;
    let mut prev: Option<NaiveDate> = None;
    for &d in days.iter().filter(|d| **d <= today) {
        run = match prev {
            Some(p) if p.succ_opt() == Some(d) => run + 1,
            _ => 1,
        };
        best = best.max(run);
        prev = Some(d);
    }
    let set: HashSet<NaiveDate> = days.iter().copied().collect();
    let mut day = if set.contains(&today) {
        Some(today)
    } else {
        today.pred_opt()
    };
    let mut current = 0;
    while let Some(d) = day.filter(|d| set.contains(d)) {
        current += 1;
        day = d.pred_opt();
    }
    (current, best)
}

const DONE: &str = "t.deleted_at IS NULL AND t.status = 'done'";

pub fn overview(conn: &Connection, today: &str) -> AppResult<StatsOverview> {
    let today = parse_day(today)?;

    let mut stmt = conn.prepare(&format!(
        "SELECT DISTINCT t.day FROM tasks t WHERE {DONE} ORDER BY t.day"
    ))?;
    let days = stmt
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?
        .iter()
        .map(|d| parse_day(d))
        .collect::<AppResult<Vec<_>>>()?;
    let (current_streak, best_streak) = streaks(&days, today);

    let this_week = today - chrono::Duration::days(today.weekday().num_days_from_monday() as i64);
    let start = this_week - chrono::Duration::weeks(WEEKS as i64 - 1);
    let mut weekly: Vec<WeekCount> = (0..WEEKS)
        .map(|i| WeekCount {
            week_start: (start + chrono::Duration::weeks(i as i64)).to_string(),
            lc: 0,
            bagu: 0,
        })
        .collect();
    let mut stmt = conn.prepare(&format!(
        "SELECT t.day, t.kind, COUNT(*) FROM tasks t WHERE {DONE} AND t.day >= ?1 GROUP BY t.day, t.kind"
    ))?;
    let rows = stmt.query_map(params![start.to_string()], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, i64>(2)?,
        ))
    })?;
    for row in rows {
        let (day, kind, n) = row?;
        let index = ((parse_day(&day)? - start).num_days() / 7) as usize;
        if let Some(week) = weekly.get_mut(index) {
            if kind == "lc" {
                week.lc += n;
            } else {
                week.bagu += n;
            }
        }
    }

    Ok(StatsOverview {
        current_streak,
        best_streak,
        active_days: days.len() as i64,
        done_total: scalar(conn, &format!("SELECT COUNT(*) FROM tasks t WHERE {DONE}"))?,
        problems_solved: scalar(
            conn,
            &format!(
                "SELECT COUNT(DISTINCT t.problem_id) FROM tasks t WHERE {DONE} AND t.kind = 'lc'"
            ),
        )?,
        topics_studied: scalar(
            conn,
            &format!(
                "SELECT COUNT(DISTINCT t.topic_id) FROM tasks t WHERE {DONE} AND t.kind = 'bagu'"
            ),
        )?,
        by_difficulty: counts(
            conn,
            &format!(
                "SELECT COALESCE(p.difficulty, 'unknown'), COUNT(DISTINCT p.id)
                 FROM tasks t JOIN problems p ON p.id = t.problem_id
                 WHERE {DONE} GROUP BY 1 ORDER BY 2 DESC, 1"
            ),
            None,
        )?,
        by_tag: counts(
            conn,
            &format!(
                "SELECT j.value, COUNT(DISTINCT p.id)
                 FROM tasks t JOIN problems p ON p.id = t.problem_id,
                      json_each(CASE WHEN json_valid(p.tags) THEN p.tags ELSE '[]' END) j
                 WHERE {DONE} GROUP BY 1 ORDER BY 2 DESC, 1 LIMIT ?1"
            ),
            Some(TOP_TAGS),
        )?,
        by_category: counts(
            conn,
            &format!(
                "SELECT tp.category, COUNT(*)
                 FROM tasks t JOIN topics tp ON tp.id = t.topic_id
                 WHERE {DONE} GROUP BY 1 ORDER BY 2 DESC, 1"
            ),
            None,
        )?,
        weekly,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::open_in_memory;
    use crate::services::tasks::{NewTask, Status, add, set_status};

    fn done(conn: &mut Connection, day: &str, id: &str) {
        let t = add(conn, NewTask::lc(day, id)).unwrap();
        set_status(conn, t.id, Status::Done).unwrap();
    }

    #[test]
    fn streaks_distributions_and_weeks() {
        let mut conn = open_in_memory().unwrap();
        done(&mut conn, "2026-11-01", "206");
        done(&mut conn, "2026-11-02", "146");
        done(&mut conn, "2026-11-03", "1");
        done(&mut conn, "2026-11-05", "206");
        add(&mut conn, NewTask::lc("2026-11-06", "42")).unwrap();

        // 11-06 is still open, so the streak counts from 11-05.
        let s = overview(&conn, "2026-11-06").unwrap();
        assert_eq!((s.current_streak, s.best_streak), (1, 3));
        assert_eq!((s.active_days, s.done_total, s.problems_solved), (4, 4, 3));
        let get = |v: &[Count], k: &str| v.iter().find(|c| c.key == k).map(|c| c.count);
        assert_eq!(get(&s.by_difficulty, "easy"), Some(2));
        assert_eq!(get(&s.by_difficulty, "medium"), Some(1));
        assert_eq!(get(&s.by_tag, "linked-list"), Some(2));
        assert_eq!(s.weekly.len(), WEEKS);
        assert_eq!(s.weekly.last().unwrap().week_start, "2026-11-02");
        assert_eq!(s.weekly.iter().map(|w| w.lc).sum::<i64>(), 4);

        assert_eq!(overview(&conn, "2026-11-08").unwrap().current_streak, 0);
        assert_eq!(year(&conn, 2026).unwrap().len(), 5);
        assert!(year(&conn, 12).is_err());
    }
}
