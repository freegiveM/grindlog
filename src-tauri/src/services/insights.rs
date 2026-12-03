//! Time-decayed topic statistics for the galaxy view (`topic_stats`).
//!
//! `score = Σ w(event) · 0.5^(age_days / half_life)`, where an event is a
//! completed, non-deleted task: learning weighs 1.0, review 1.2; skipped or
//! planned tasks do not count. The table is derived: every refresh rebuilds
//! it in one transaction, and the daily sweep refreshes it so decay follows
//! the calendar.
//!
//! - `bagu_subject`: key `category/subject`, grouped by category.
//! - `bagu_point`: key = topic id; merged topics count for the kept topic.
//! - `lc_pattern`: key = pattern name; the primary pattern gets the full
//!   weight, the secondary one half. Unclassified problems are left out
//!   until `classify_problem` has run.

use std::collections::HashMap;

use chrono::{DateTime, NaiveDate, SecondsFormat, Utc};
use rusqlite::{Connection, params};
use serde::Serialize;

use super::patterns::PATTERNS;
use crate::db;
use crate::error::{AppError, AppResult};

pub const HALF_LIFE_KEY: &str = "half_life_days";
pub const DEFAULT_HALF_LIFE_DAYS: f64 = 30.0;
const MIN_HALF_LIFE_DAYS: f64 = 1.0;
const MAX_HALF_LIFE_DAYS: f64 = 3650.0;
const LEARN_WEIGHT: f64 = 1.0;
const REVIEW_WEIGHT: f64 = 1.2;
const SECONDARY_SHARE: f64 = 0.5;

pub const DIM_BAGU_SUBJECT: &str = "bagu_subject";
pub const DIM_BAGU_POINT: &str = "bagu_point";
pub const DIM_LC_PATTERN: &str = "lc_pattern";

/// Configured half-life in days, clamped to a sane range.
pub fn half_life(conn: &Connection) -> AppResult<f64> {
    Ok(db::get_meta(conn, HALF_LIFE_KEY)?
        .and_then(|v| v.trim().parse::<f64>().ok())
        .filter(|v| v.is_finite())
        .unwrap_or(DEFAULT_HALF_LIFE_DAYS)
        .clamp(MIN_HALF_LIFE_DAYS, MAX_HALF_LIFE_DAYS))
}

/// Decay factor for an event `age_days` old; future days count as today.
pub fn decay(age_days: i64, half_life: f64) -> f64 {
    0.5_f64.powf(age_days.max(0) as f64 / half_life)
}

fn mode_weight(mode: &str) -> f64 {
    if mode == "review" {
        REVIEW_WEIGHT
    } else {
        LEARN_WEIGHT
    }
}

fn pattern_group(pattern: &str) -> &'static str {
    PATTERNS
        .iter()
        .find(|(p, _)| *p == pattern)
        .map_or("其他", |(_, g)| *g)
}

fn parse(day: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(day, "%Y-%m-%d").ok()
}

#[derive(Default)]
struct Acc {
    label: String,
    group: String,
    score: f64,
    count: i64,
    last_day: Option<String>,
}

impl Acc {
    fn add(&mut self, weight: f64, day: &str) {
        self.score += weight;
        self.count += 1;
        if self.last_day.as_deref().is_none_or(|d| d < day) {
            self.last_day = Some(day.to_string());
        }
    }
}

#[derive(Default)]
struct Stats(HashMap<(&'static str, String), Acc>);

impl Stats {
    fn add(&mut self, dim: &'static str, key: String, label: &str, group: &str, w: f64, day: &str) {
        self.0
            .entry((dim, key))
            .or_insert_with(|| Acc {
                label: label.to_string(),
                group: group.to_string(),
                ..Acc::default()
            })
            .add(w, day);
    }
}

/// Accumulate decayed scores as of `today`; with `since`, only events on or
/// after that day count.
fn collect(
    conn: &Connection,
    today: &str,
    half_life: f64,
    since: Option<&str>,
) -> AppResult<Stats> {
    let today_d = parse(today).ok_or_else(|| AppError::Invalid(format!("bad day {today}")))?;
    let weight = |mode: &str, day: &str| {
        let age = parse(day).map_or(0, |d| (today_d - d).num_days());
        mode_weight(mode) * decay(age, half_life)
    };
    let mut stats = Stats::default();

    {
        let mut stmt = conn.prepare(
            "SELECT t.day, t.mode, r.id, r.category, r.subject, r.point
             FROM tasks t
             JOIN topics o ON o.id = t.topic_id
             JOIN topics r ON r.id = COALESCE(o.merged_into, o.id)
             WHERE t.kind = 'bagu' AND t.status = 'done' AND t.deleted_at IS NULL
               AND (?1 IS NULL OR t.day >= ?1)",
        )?;
        let rows = stmt.query_map([since], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
            ))
        })?;
        for row in rows {
            let (day, mode, topic, category, subject, point) = row?;
            let w = weight(&mode, &day);
            let subject_key = format!("{category}/{subject}");
            stats.add(DIM_BAGU_SUBJECT, subject_key, &subject, &category, w, &day);
            let point_label = if point.is_empty() {
                subject.clone()
            } else {
                format!("{subject} · {point}")
            };
            stats.add(
                DIM_BAGU_POINT,
                topic.to_string(),
                &point_label,
                &category,
                w,
                &day,
            );
        }
    }

    {
        let mut stmt = conn.prepare(
            "SELECT t.day, t.mode, pp.primary_pattern, pp.secondary_pattern
             FROM tasks t
             JOIN problem_patterns pp ON pp.problem_id = t.problem_id
             WHERE t.kind = 'lc' AND t.status = 'done' AND t.deleted_at IS NULL
               AND (?1 IS NULL OR t.day >= ?1)",
        )?;
        let rows = stmt.query_map([since], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, Option<String>>(3)?,
            ))
        })?;
        for row in rows {
            let (day, mode, primary, secondary) = row?;
            let w = weight(&mode, &day);
            stats.add(
                DIM_LC_PATTERN,
                primary.clone(),
                &primary,
                pattern_group(&primary),
                w,
                &day,
            );
            if let Some(s) = secondary.filter(|s| *s != primary) {
                let share = w * SECONDARY_SHARE;
                stats.add(
                    DIM_LC_PATTERN,
                    s.clone(),
                    &s,
                    pattern_group(&s),
                    share,
                    &day,
                );
            }
        }
    }

    Ok(stats)
}

/// Rebuild `topic_stats` as of logical day `today`. Returns the row count.
pub fn rebuild(
    conn: &mut Connection,
    today: &str,
    half_life: f64,
    now: DateTime<Utc>,
) -> AppResult<usize> {
    let stats = collect(conn, today, half_life, None)?;
    let stamp = now.to_rfc3339_opts(SecondsFormat::Secs, true);
    let tx = conn.transaction()?;
    tx.execute("DELETE FROM topic_stats", [])?;
    {
        let mut ins = tx.prepare(
            "INSERT INTO topic_stats (dim, key, label, group_name, score, count, last_day, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        )?;
        for ((dim, key), a) in &stats.0 {
            ins.execute(params![
                dim, key, a.label, a.group, a.score, a.count, a.last_day, stamp
            ])?;
        }
    }
    tx.commit()?;
    Ok(stats.0.len())
}

/// One node of a dimension, as stored in `topic_stats`.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StatRow {
    pub key: String,
    pub label: String,
    pub group: String,
    pub score: f64,
    pub count: i64,
    pub last_day: Option<String>,
}

/// Scores of one dimension computed live, counting only days on or after
/// `since` (the cache in `topic_stats` always covers all time).
pub fn window(
    conn: &Connection,
    dim: &str,
    today: &str,
    half_life: f64,
    since: &str,
) -> AppResult<Vec<StatRow>> {
    let stats = collect(conn, today, half_life, Some(since))?;
    Ok(stats
        .0
        .into_iter()
        .filter(|((d, _), _)| *d == dim)
        .map(|((_, key), a)| StatRow {
            key,
            label: a.label,
            group: a.group,
            score: a.score,
            count: a.count,
            last_day: a.last_day,
        })
        .collect())
}

/// Job handler for `refresh_stats`.
pub fn refresh(conn: &mut Connection, now: DateTime<Utc>) -> AppResult<usize> {
    let today = super::today(conn)?;
    let hl = half_life(conn)?;
    rebuild(conn, &today, hl, now)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::open_in_memory;
    use chrono::TimeZone;
    use rusqlite::OptionalExtension;

    const TODAY: &str = "2026-12-31";

    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 31, 12, 0, 0).unwrap()
    }

    fn topic(conn: &Connection, category: &str, subject: &str, point: &str) -> i64 {
        conn.query_row(
            "INSERT INTO topics (category, subject, point, created_at) VALUES (?1, ?2, ?3, 't')
             RETURNING id",
            params![category, subject, point],
            |r| r.get(0),
        )
        .unwrap()
    }

    fn problem(conn: &Connection, fid: &str, pattern: Option<(&str, Option<&str>)>) -> i64 {
        let id = conn
            .query_row(
                "INSERT INTO problems (frontend_id, title, created_at) VALUES (?1, ?1, 't') RETURNING id",
                [fid],
                |r| r.get(0),
            )
            .unwrap();
        if let Some((p, s)) = pattern {
            conn.execute(
                "INSERT INTO problem_patterns (problem_id, primary_pattern, secondary_pattern, source, updated_at)
                 VALUES (?1, ?2, ?3, 'catalog', 't')",
                params![id, p, s],
            )
            .unwrap();
        }
        id
    }

    #[allow(clippy::too_many_arguments)]
    fn task(
        conn: &Connection,
        day: &str,
        kind: &str,
        problem: Option<i64>,
        topic: Option<i64>,
        mode: &str,
        status: &str,
        deleted: bool,
    ) {
        conn.execute(
            "INSERT INTO tasks (day, kind, problem_id, topic_id, mode, status, created_at, updated_at, deleted_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 't', 't', ?7)",
            params![day, kind, problem, topic, mode, status, deleted.then_some("t")],
        )
        .unwrap();
    }

    fn stat(
        conn: &Connection,
        dim: &str,
        key: &str,
    ) -> Option<(String, String, f64, i64, Option<String>)> {
        conn.query_row(
            "SELECT label, group_name, score, count, last_day FROM topic_stats WHERE dim = ?1 AND key = ?2",
            [dim, key],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()
        .unwrap()
    }

    fn rows(conn: &Connection) -> i64 {
        conn.query_row("SELECT COUNT(*) FROM topic_stats", [], |r| r.get(0))
            .unwrap()
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn decay_halves_every_half_life() {
        assert!(close(decay(0, 30.0), 1.0));
        assert!(close(decay(30, 30.0), 0.5));
        assert!(close(decay(60, 30.0), 0.25));
        assert!(close(decay(-5, 30.0), 1.0));
    }

    #[test]
    fn half_life_reads_meta_with_fallback() {
        let conn = open_in_memory().unwrap();
        // Seeded by migrations 0001 + 0002.
        assert_eq!(
            db::get_meta(&conn, HALF_LIFE_KEY).unwrap().as_deref(),
            Some("30")
        );
        conn.execute("DELETE FROM meta WHERE key = ?1", [HALF_LIFE_KEY])
            .unwrap();
        assert!(close(half_life(&conn).unwrap(), DEFAULT_HALF_LIFE_DAYS));
        for (v, want) in [
            ("7", 7.0),
            ("abc", 30.0),
            ("0", 1.0),
            ("NaN", 30.0),
            ("99999", 3650.0),
        ] {
            db::set_meta(&conn, HALF_LIFE_KEY, v).unwrap();
            assert!(close(half_life(&conn).unwrap(), want), "{v}");
        }
    }

    #[test]
    fn bagu_counts_done_tasks_and_follows_merges() {
        let mut conn = open_in_memory().unwrap();
        let keep = topic(&conn, "Java", "HashMap", "扩容");
        let merged = topic(&conn, "Java", "HashMap", "扩容机制");
        conn.execute(
            "UPDATE topics SET merged_into = ?1 WHERE id = ?2",
            [keep, merged],
        )
        .unwrap();
        let other = topic(&conn, "MySQL", "索引", "失效");
        task(
            &conn,
            TODAY,
            "bagu",
            None,
            Some(keep),
            "learn",
            "done",
            false,
        );
        task(
            &conn,
            "2026-12-01",
            "bagu",
            None,
            Some(merged),
            "review",
            "done",
            false,
        );
        task(
            &conn,
            TODAY,
            "bagu",
            None,
            Some(other),
            "learn",
            "skipped",
            false,
        );
        task(
            &conn,
            TODAY,
            "bagu",
            None,
            Some(other),
            "learn",
            "done",
            true,
        );
        task(
            &conn,
            TODAY,
            "bagu",
            None,
            Some(other),
            "learn",
            "planned",
            false,
        );
        conn.execute(
            "INSERT INTO topic_stats (dim, key, label, group_name, updated_at) VALUES ('bagu_point', 'stale', 's', 'g', 't')",
            [],
        )
        .unwrap();

        assert_eq!(rebuild(&mut conn, TODAY, 30.0, now()).unwrap(), 2);
        let (label, group, score, count, last) =
            stat(&conn, DIM_BAGU_POINT, &keep.to_string()).unwrap();
        assert_eq!(
            (label.as_str(), group.as_str(), count),
            ("HashMap · 扩容", "Java", 2)
        );
        // 1.0 today + 1.2 · 0.5 thirty days ago.
        assert!(close(score, 1.6), "{score}");
        assert_eq!(last.as_deref(), Some(TODAY));
        let (_, _, subject_score, _, _) = stat(&conn, DIM_BAGU_SUBJECT, "Java/HashMap").unwrap();
        assert!(close(subject_score, 1.6));
        assert!(stat(&conn, DIM_BAGU_POINT, &merged.to_string()).is_none());
        assert!(stat(&conn, DIM_BAGU_SUBJECT, "MySQL/索引").is_none());
        assert!(stat(&conn, DIM_BAGU_POINT, "stale").is_none());
    }

    #[test]
    fn lc_patterns_weigh_secondary_at_half() {
        let mut conn = open_in_memory().unwrap();
        let list = problem(&conn, "206", Some(("链表", None)));
        let window = problem(&conn, "3", Some(("滑动窗口", Some("哈希表"))));
        let unclassified = problem(&conn, "99999", None);
        task(&conn, TODAY, "lc", Some(list), None, "learn", "done", false);
        task(
            &conn,
            TODAY,
            "lc",
            Some(window),
            None,
            "review",
            "done",
            false,
        );
        task(
            &conn,
            TODAY,
            "lc",
            Some(unclassified),
            None,
            "learn",
            "done",
            false,
        );

        assert_eq!(rebuild(&mut conn, TODAY, 30.0, now()).unwrap(), 3);
        let (_, group, score, count, _) = stat(&conn, DIM_LC_PATTERN, "链表").unwrap();
        assert_eq!((group.as_str(), count), ("线性结构", 1));
        assert!(close(score, 1.0));
        assert!(close(
            stat(&conn, DIM_LC_PATTERN, "滑动窗口").unwrap().2,
            1.2
        ));
        assert!(close(stat(&conn, DIM_LC_PATTERN, "哈希表").unwrap().2, 0.6));
        // Rebuilding is idempotent.
        rebuild(&mut conn, TODAY, 30.0, now()).unwrap();
        assert_eq!(rows(&conn), 3);
        assert!(rebuild(&mut conn, "bad", 30.0, now()).is_err());
    }
}
