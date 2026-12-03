//! Persistent background job queue on the `jobs` table.
//!
//! Saving never waits for this work: callers enqueue after their own write
//! commits, and a single worker thread (`crate::worker`) drains the queue.
//! Everything here takes a plain `Connection` and an explicit `now`, so it is
//! testable without Tauri or a real clock.

use chrono::{DateTime, Duration, SecondsFormat, Utc};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};

use crate::db;
use crate::error::AppResult;
use crate::llm::LlmClient;

pub const DAILY_SWEEP: &str = "daily_sweep";
pub const REFRESH_STATS: &str = "refresh_stats";

/// `meta` key holding the logical day of the last finished sweep.
pub const LAST_SWEEP_KEY: &str = "last_daily_sweep_day";

/// Repeated triggers within this window collapse into one run.
const DEBOUNCE_SECS: i64 = 2;
/// Delay before retry N (1-based); after the last one the job is `failed`.
const BACKOFF_SECS: [i64; 3] = [60, 5 * 60, 30 * 60];
/// Finished jobs older than this are pruned by the daily sweep.
const KEEP_DONE_DAYS: i64 = 30;
const MAX_ERROR_LEN: usize = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// The same input runs once; a finished job is not repeated.
    Once,
    /// Every trigger recomputes, e.g. derived statistics.
    Repeat,
}

#[derive(Debug, Clone)]
pub struct Job {
    pub id: i64,
    pub kind: String,
    pub payload: Value,
    pub attempts: i64,
    /// `run_after` at claim time; a later value means it was re-triggered.
    run_after: String,
}

/// Same format as `day::now_utc`, so timestamps compare as strings.
fn ts(t: DateTime<Utc>) -> String {
    t.to_rfc3339_opts(SecondsFormat::Secs, true)
}

/// FNV-1a 64. Written out instead of using `std::hash` because the value is
/// persisted and must stay identical across Rust versions.
fn fnv1a(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// Idempotency key from the job kind and its input (which should include
/// any prompt version, so a new template yields a new key).
fn input_hash(kind: &str, input: &str) -> String {
    let mut buf = Vec::with_capacity(kind.len() + 1 + input.len());
    buf.extend_from_slice(kind.as_bytes());
    buf.push(0x1f);
    buf.extend_from_slice(input.as_bytes());
    format!("{:016x}", fnv1a(&buf))
}

/// Queue a job to run after the debounce window. Returns whether it will run.
///
/// A string `group` in the payload (e.g. `"task:42"`) makes a newer input
/// replace a still-queued job of the same kind and group.
pub fn enqueue(
    conn: &Connection,
    kind: &str,
    input: &str,
    payload: &Value,
    mode: Mode,
    now: DateTime<Utc>,
) -> AppResult<bool> {
    let hash = input_hash(kind, input);
    let body = payload.to_string();
    let run_after = ts(now + Duration::seconds(DEBOUNCE_SECS));
    let stamp = ts(now);

    if let Some(group) = payload.get("group").and_then(Value::as_str) {
        conn.execute(
            "DELETE FROM jobs WHERE kind = ?1 AND status = 'queued' AND input_hash <> ?2
               AND json_extract(payload, '$.group') = ?3",
            params![kind, hash, group],
        )?;
    }

    let status: Option<String> = conn
        .query_row(
            "SELECT status FROM jobs WHERE input_hash = ?1",
            [&hash],
            |r| r.get(0),
        )
        .optional()?;
    let sql = match (status.as_deref(), mode) {
        (None, _) => {
            conn.execute(
                "INSERT INTO jobs (kind, payload, input_hash, run_after, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
                params![kind, body, hash, run_after, stamp],
            )?;
            return Ok(true);
        }
        // Debounce: push the start back. For a running Repeat job this also
        // tells `complete` to queue it again.
        (Some("queued"), _) | (Some("running"), Mode::Repeat) => {
            "UPDATE jobs SET payload = ?2, run_after = ?3, updated_at = ?4 WHERE input_hash = ?1"
        }
        (Some("running"), Mode::Once) => return Ok(true),
        // Done, or failed and left for the daily sweep.
        (Some(_), Mode::Once) => return Ok(false),
        (Some(_), Mode::Repeat) => {
            "UPDATE jobs SET payload = ?2, run_after = ?3, updated_at = ?4,
                    status = 'queued', attempts = 0, last_error = NULL
             WHERE input_hash = ?1"
        }
    };
    conn.execute(sql, params![hash, body, run_after, stamp])?;
    Ok(true)
}

/// Mark derived statistics stale after a task write.
pub fn stats_dirty(conn: &Connection, now: DateTime<Utc>) -> AppResult<bool> {
    enqueue(conn, REFRESH_STATS, "", &json!({}), Mode::Repeat, now)
}

/// Take the next due job and mark it `running`.
pub fn claim(conn: &Connection, now: DateTime<Utc>) -> AppResult<Option<Job>> {
    let stamp = ts(now);
    let job = conn
        .query_row(
            "SELECT id, kind, payload, attempts, run_after FROM jobs
             WHERE status = 'queued' AND run_after <= ?1
             ORDER BY run_after, id LIMIT 1",
            [&stamp],
            |r| {
                Ok(Job {
                    id: r.get(0)?,
                    kind: r.get(1)?,
                    payload: serde_json::from_str(&r.get::<_, String>(2)?).unwrap_or(Value::Null),
                    attempts: r.get(3)?,
                    run_after: r.get(4)?,
                })
            },
        )
        .optional()?;
    if let Some(job) = &job {
        conn.execute(
            "UPDATE jobs SET status = 'running', updated_at = ?2 WHERE id = ?1",
            params![job.id, stamp],
        )?;
    }
    Ok(job)
}

/// Finish a job. If it was re-triggered while running, queue it again.
pub fn complete(conn: &Connection, job: &Job, now: DateTime<Utc>) -> AppResult<()> {
    conn.execute(
        "UPDATE jobs SET status = CASE WHEN run_after = ?2 THEN 'done' ELSE 'queued' END,
                attempts = 0, last_error = NULL, updated_at = ?3
         WHERE id = ?1",
        params![job.id, job.run_after, ts(now)],
    )?;
    Ok(())
}

/// Record a failure: retry with exponential backoff, then give up as `failed`.
pub fn fail(conn: &Connection, job: &Job, error: &str, now: DateTime<Utc>) -> AppResult<()> {
    let attempts = job.attempts + 1;
    let message: String = error.chars().take(MAX_ERROR_LEN).collect();
    let backoff = usize::try_from(attempts - 1)
        .ok()
        .and_then(|i| BACKOFF_SECS.get(i));
    match backoff {
        Some(&secs) => conn.execute(
            "UPDATE jobs SET status = 'queued', attempts = ?2, last_error = ?3,
                    run_after = ?4, updated_at = ?5
             WHERE id = ?1",
            params![
                job.id,
                attempts,
                message,
                ts(now + Duration::seconds(secs)),
                ts(now)
            ],
        )?,
        None => conn.execute(
            "UPDATE jobs SET status = 'failed', attempts = ?2, last_error = ?3, updated_at = ?4
             WHERE id = ?1",
            params![job.id, attempts, message, ts(now)],
        )?,
    };
    Ok(())
}

/// Jobs left `running` by a previous process go back to the queue.
pub fn recover(conn: &Connection, now: DateTime<Utc>) -> AppResult<usize> {
    Ok(conn.execute(
        "UPDATE jobs SET status = 'queued', updated_at = ?1 WHERE status = 'running'",
        [ts(now)],
    )?)
}

/// Earliest start time among queued jobs.
pub fn next_due(conn: &Connection) -> AppResult<Option<DateTime<Utc>>> {
    let t: Option<String> = conn.query_row(
        "SELECT MIN(run_after) FROM jobs WHERE status = 'queued'",
        [],
        |r| r.get(0),
    )?;
    Ok(t.and_then(|s| DateTime::parse_from_rfc3339(&s).ok())
        .map(|t| t.with_timezone(&Utc)))
}

/// Queue today's sweep unless it already ran or is already queued.
pub fn ensure_daily_sweep(conn: &Connection, day: &str, now: DateTime<Utc>) -> AppResult<bool> {
    if db::get_meta(conn, LAST_SWEEP_KEY)?.as_deref() == Some(day) {
        return Ok(false);
    }
    // Checked first so repeated calls never push the start back (debounce).
    let exists: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM jobs WHERE input_hash = ?1)",
        [input_hash(DAILY_SWEEP, day)],
        |r| r.get(0),
    )?;
    if exists {
        return Ok(false);
    }
    enqueue(
        conn,
        DAILY_SWEEP,
        day,
        &json!({ "day": day }),
        Mode::Once,
        now,
    )
}

/// Retry failed jobs, prune old finished ones and recompute statistics.
fn sweep(conn: &mut Connection, day: &str, now: DateTime<Utc>) -> AppResult<()> {
    let stamp = ts(now);
    let tx = conn.transaction()?;
    tx.execute(
        "UPDATE jobs SET status = 'queued', attempts = 0, run_after = ?1, updated_at = ?1
         WHERE status = 'failed'",
        [&stamp],
    )?;
    tx.execute(
        "DELETE FROM jobs WHERE status = 'done' AND updated_at < ?1",
        [ts(now - Duration::days(KEEP_DONE_DAYS))],
    )?;
    enqueue(&tx, REFRESH_STATS, "", &json!({}), Mode::Repeat, now)?;
    // Backfill problems practised before classification existed.
    super::patterns::enqueue_missing(&tx, now)?;
    super::normalize::enqueue_missing(&tx, now)?;
    db::set_meta(&tx, LAST_SWEEP_KEY, day)?;
    tx.commit()?;
    Ok(())
}

/// Execute one job. The error string is stored in `last_error`.
pub fn run(
    conn: &mut Connection,
    job: &Job,
    llm: &LlmClient,
    now: DateTime<Utc>,
) -> Result<(), String> {
    match job.kind.as_str() {
        DAILY_SWEEP => {
            let day = job
                .payload
                .get("day")
                .and_then(Value::as_str)
                .ok_or("missing `day` in payload")?;
            sweep(conn, day, now).map_err(|e| e.to_string())
        }
        REFRESH_STATS => super::insights::refresh(conn, now)
            .map(|_| ())
            .map_err(|e| e.to_string()),
        super::patterns::CLASSIFY_PROBLEM => {
            super::patterns::run(conn, &job.payload, llm, now)?;
            stats_dirty(conn, now)
                .map(|_| ())
                .map_err(|e| e.to_string())
        }
        super::normalize::NORMALIZE_TOPIC => {
            super::normalize::run(conn, &job.payload, llm, now)?;
            stats_dirty(conn, now)
                .map(|_| ())
                .map_err(|e| e.to_string())
        }
        other => Err(format!("no handler for job kind `{other}`")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::open_in_memory;
    use chrono::TimeZone;

    fn offline_llm() -> LlmClient {
        LlmClient::new(crate::llm::LlmConfig::from_lookup(|_| None))
    }

    fn t0() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 3, 12, 0, 0).unwrap()
    }

    fn secs(n: i64) -> DateTime<Utc> {
        t0() + Duration::seconds(n)
    }

    fn row(conn: &Connection, id: i64) -> (String, i64, String) {
        conn.query_row(
            "SELECT status, attempts, run_after FROM jobs WHERE id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap()
    }

    fn count(conn: &Connection) -> i64 {
        conn.query_row("SELECT COUNT(*) FROM jobs", [], |r| r.get(0))
            .unwrap()
    }

    #[test]
    fn fnv1a_matches_reference_values() {
        assert_eq!(fnv1a(b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a(b"a"), 0xaf63_dc4c_8601_ec8c);
        assert_ne!(input_hash("a", "bc"), input_hash("ab", "c"));
    }

    #[test]
    fn enqueue_is_debounced() {
        let conn = open_in_memory().unwrap();
        assert!(stats_dirty(&conn, t0()).unwrap());
        assert!(claim(&conn, secs(1)).unwrap().is_none());
        assert!(stats_dirty(&conn, secs(1)).unwrap());
        assert_eq!(count(&conn), 1);
        assert!(claim(&conn, secs(2)).unwrap().is_none());
        assert!(claim(&conn, secs(3)).unwrap().is_some());
    }

    #[test]
    fn once_job_is_not_repeated() {
        let conn = open_in_memory().unwrap();
        enqueue(&conn, "k", "x", &json!({}), Mode::Once, t0()).unwrap();
        let job = claim(&conn, secs(2)).unwrap().unwrap();
        complete(&conn, &job, secs(3)).unwrap();
        assert!(!enqueue(&conn, "k", "x", &json!({}), Mode::Once, secs(4)).unwrap());
        assert_eq!(row(&conn, job.id).0, "done");
    }

    #[test]
    fn repeat_job_runs_again_after_done() {
        let conn = open_in_memory().unwrap();
        stats_dirty(&conn, t0()).unwrap();
        let job = claim(&conn, secs(2)).unwrap().unwrap();
        complete(&conn, &job, secs(3)).unwrap();
        assert_eq!(row(&conn, job.id).0, "done");
        assert!(stats_dirty(&conn, secs(4)).unwrap());
        assert_eq!(row(&conn, job.id).0, "queued");
    }

    #[test]
    fn trigger_during_run_requeues_after_completion() {
        let conn = open_in_memory().unwrap();
        stats_dirty(&conn, t0()).unwrap();
        let job = claim(&conn, secs(2)).unwrap().unwrap();
        stats_dirty(&conn, secs(3)).unwrap();
        complete(&conn, &job, secs(4)).unwrap();
        let (status, _, run_after) = row(&conn, job.id);
        assert_eq!(status, "queued");
        assert_eq!(run_after, ts(secs(5)));
    }

    #[test]
    fn failures_back_off_then_give_up() {
        let conn = open_in_memory().unwrap();
        enqueue(&conn, "k", "x", &json!({}), Mode::Once, t0()).unwrap();
        let mut now = secs(2);
        for (i, wait) in [60, 300, 1800].into_iter().enumerate() {
            let job = claim(&conn, now).unwrap().unwrap();
            fail(&conn, &job, "boom", now).unwrap();
            let (status, attempts, run_after) = row(&conn, job.id);
            assert_eq!((status.as_str(), attempts), ("queued", i as i64 + 1));
            now += Duration::seconds(wait);
            assert_eq!(run_after, ts(now));
        }
        let job = claim(&conn, now).unwrap().unwrap();
        fail(&conn, &job, "boom", now).unwrap();
        let (status, attempts, _) = row(&conn, job.id);
        assert_eq!((status.as_str(), attempts), ("failed", 4));
        assert!(claim(&conn, now + Duration::days(1)).unwrap().is_none());
    }

    #[test]
    fn newer_input_in_same_group_supersedes_queued_one() {
        let conn = open_in_memory().unwrap();
        let p = |raw: &str, group: &str| json!({ "group": group, "raw": raw });
        enqueue(&conn, "k", "v1", &p("v1", "task:1"), Mode::Once, t0()).unwrap();
        enqueue(&conn, "k", "v2", &p("v2", "task:1"), Mode::Once, secs(1)).unwrap();
        enqueue(&conn, "k", "v3", &p("v3", "task:2"), Mode::Once, secs(1)).unwrap();
        assert_eq!(count(&conn), 2);
        let job = claim(&conn, secs(10)).unwrap().unwrap();
        assert_eq!(job.payload["raw"], "v2");
    }

    #[test]
    fn interrupted_jobs_are_recovered() {
        let conn = open_in_memory().unwrap();
        stats_dirty(&conn, t0()).unwrap();
        let job = claim(&conn, secs(2)).unwrap().unwrap();
        assert_eq!(recover(&conn, secs(3)).unwrap(), 1);
        assert_eq!(row(&conn, job.id).0, "queued");
    }

    #[test]
    fn next_due_reports_earliest_queued_job() {
        let conn = open_in_memory().unwrap();
        assert!(next_due(&conn).unwrap().is_none());
        enqueue(&conn, "k", "late", &json!({}), Mode::Once, secs(10)).unwrap();
        stats_dirty(&conn, t0()).unwrap();
        assert_eq!(next_due(&conn).unwrap(), Some(secs(2)));
    }

    #[test]
    fn daily_sweep_runs_once_per_day_and_retries_failures() {
        let mut conn = open_in_memory().unwrap();
        conn.execute(
            "INSERT INTO jobs (kind, input_hash, status, attempts, run_after, created_at, updated_at)
             VALUES ('k', 'h', 'failed', 4, ?1, ?1, ?1)",
            [ts(t0())],
        )
        .unwrap();

        assert!(ensure_daily_sweep(&conn, "2026-12-03", t0()).unwrap());
        assert!(!ensure_daily_sweep(&conn, "2026-12-03", secs(1)).unwrap());
        let job = claim(&conn, secs(2)).unwrap().unwrap();
        assert_eq!(job.kind, DAILY_SWEEP);
        run(&mut conn, &job, &offline_llm(), secs(2)).unwrap();
        complete(&conn, &job, secs(2)).unwrap();

        assert_eq!(
            db::get_meta(&conn, LAST_SWEEP_KEY).unwrap().as_deref(),
            Some("2026-12-03")
        );
        let retried: (String, i64) = conn
            .query_row(
                "SELECT status, attempts FROM jobs WHERE input_hash = 'h'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!((retried.0.as_str(), retried.1), ("queued", 0));
        let refresh: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM jobs WHERE kind = ?1 AND status = 'queued'",
                [REFRESH_STATS],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(refresh, 1);

        assert!(!ensure_daily_sweep(&conn, "2026-12-03", secs(10)).unwrap());
        assert!(ensure_daily_sweep(&conn, "2026-12-04", secs(10)).unwrap());
    }

    #[test]
    fn unknown_kind_is_an_error() {
        let mut conn = open_in_memory().unwrap();
        enqueue(&conn, "nope", "x", &json!({}), Mode::Once, t0()).unwrap();
        let job = claim(&conn, secs(2)).unwrap().unwrap();
        assert!(run(&mut conn, &job, &offline_llm(), secs(2)).is_err());
    }
}
