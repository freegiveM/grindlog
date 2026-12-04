//! Background worker that drains the job queue (`services::jobs`).
//!
//! Same shape as the reminder thread: one `std::thread`, woken through an
//! mpsc channel after saves and otherwise sleeping until the next job is due.
//! It owns a separate connection, so under WAL it does not block the
//! foreground connection.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::time::Duration;

use chrono::Utc;
use rusqlite::Connection;
use tauri::{AppHandle, Emitter};

use crate::db;
use crate::error::AppResult;
use crate::llm::LlmClient;
use crate::services::{self, jobs};

/// Frontend event: derived insight data changed; refresh silently.
pub const INSIGHTS_UPDATED_EVENT: &str = "insights://updated";

/// Longest sleep; also bounds how late a new logical day's sweep starts
/// while the app stays in the tray.
const MAX_WAIT: Duration = Duration::from_secs(60 * 60);
/// Shortest sleep, so a job that cannot be claimed never causes a busy loop.
const MIN_WAIT: Duration = Duration::from_millis(200);

/// Wakes the worker after new jobs were queued.
pub struct JobsWake(pub Sender<()>);

impl JobsWake {
    pub fn poke(&self) {
        let _ = self.0.send(());
    }
}

pub fn spawn(app: AppHandle, db_file: PathBuf, wake: Receiver<()>, llm: Arc<LlmClient>) {
    let spawned = std::thread::Builder::new()
        .name("grindlog-jobs".into())
        .spawn(move || {
            let mut conn = match db::connect(&db_file) {
                Ok(conn) => conn,
                Err(e) => {
                    eprintln!("grindlog: job worker disabled: {e}");
                    return;
                }
            };
            log(jobs::recover(&conn, Utc::now()));
            loop {
                log(services::today(&conn)
                    .and_then(|day| jobs::ensure_daily_sweep(&conn, &day, Utc::now())));
                if drain(&mut conn, &llm) {
                    let _ = app.emit(INSIGHTS_UPDATED_EVENT, ());
                }
                let wait = match jobs::next_due(&conn) {
                    Ok(Some(due)) => (due - Utc::now()).to_std().unwrap_or_default(),
                    Ok(None) => MAX_WAIT,
                    Err(e) => {
                        eprintln!("grindlog: {e}");
                        MAX_WAIT
                    }
                };
                if let Err(RecvTimeoutError::Disconnected) =
                    wake.recv_timeout(wait.clamp(MIN_WAIT, MAX_WAIT))
                {
                    return;
                }
            }
        });
    if let Err(e) = spawned {
        eprintln!("grindlog: failed to start job worker: {e}");
    }
}

/// Run every due job; returns whether any ran.
fn drain(conn: &mut Connection, llm: &LlmClient) -> bool {
    let mut ran = false;
    loop {
        let job = match jobs::claim(conn, Utc::now()) {
            Ok(Some(job)) => job,
            Ok(None) => return ran,
            Err(e) => {
                eprintln!("grindlog: {e}");
                return ran;
            }
        };
        ran = true;
        let recorded = match jobs::run(conn, &job, llm, Utc::now()) {
            Ok(()) => jobs::complete(conn, &job, Utc::now()),
            Err(e) => {
                eprintln!("grindlog: job {} ({}) failed: {e}", job.id, job.kind);
                jobs::fail(conn, &job, &e, Utc::now())
            }
        };
        if let Err(e) = recorded {
            eprintln!("grindlog: {e}");
            return ran;
        }
    }
}

fn log<T>(result: AppResult<T>) {
    if let Err(e) = result {
        eprintln!("grindlog: {e}");
    }
}
