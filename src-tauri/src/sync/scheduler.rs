//! Background sync thread. See docs/sync.md「触发时机」.
//!
//! Runs at startup, when poked (window hidden, setup finished), every five
//! minutes, and ten seconds after the last local change. Failures back off
//! 1 / 5 / 30 minutes. A gate serializes it with sync commands.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use chrono::Utc;
use tauri::{AppHandle, Emitter};

use super::client::Http;
use super::engine::{self, Report};
use super::secrets::Keyring;
use crate::db;
use crate::error::AppResult;

/// Frontend event: synced data changed; refresh silently.
pub const SYNC_UPDATED_EVENT: &str = "sync://updated";
/// Frontend event: sync status (last run, error, pending) changed.
pub const SYNC_STATUS_EVENT: &str = "sync://status";

const TICK: Duration = Duration::from_secs(10);
const PERIOD: Duration = Duration::from_secs(5 * 60);
const DEBOUNCE_MS: i64 = 10_000;
const BACKOFF: [Duration; 3] = [
    Duration::from_secs(60),
    Duration::from_secs(5 * 60),
    Duration::from_secs(30 * 60),
];

/// Wakes the sync thread to run now.
pub struct SyncWake(pub Sender<()>);

impl SyncWake {
    pub fn poke(&self) {
        let _ = self.0.send(());
    }
}

/// Only one sync operation at a time.
#[derive(Clone, Default)]
pub struct SyncGate(pub Arc<Mutex<()>>);

impl SyncGate {
    pub fn hold(&self) -> MutexGuard<'_, ()> {
        self.0.lock().unwrap_or_else(|p| p.into_inner())
    }
}

pub fn run_now(db_file: &Path, gate: &SyncGate) -> AppResult<Report> {
    let _held = gate.hold();
    let mut c = db::connect(db_file)?;
    let net = Http::new(&engine::server_url(&c)?)?;
    engine::sync_once(&mut c, &net, &Keyring)
}

pub fn notify(app: &AppHandle, report: Option<&Report>) {
    if report.is_some_and(|r| r.applied > 0) {
        let _ = app.emit(SYNC_UPDATED_EVENT, ());
    }
    let _ = app.emit(SYNC_STATUS_EVENT, ());
}

/// Same timestamp format as `sync_outbox.changed_at`.
fn stamp(offset_ms: i64) -> String {
    (Utc::now() + chrono::Duration::milliseconds(offset_ms))
        .format("%Y-%m-%dT%H:%M:%S%.3fZ")
        .to_string()
}

pub fn spawn(app: AppHandle, db_file: PathBuf, gate: SyncGate, wake: Receiver<()>) {
    let spawned = std::thread::Builder::new()
        .name("grindlog-sync".into())
        .spawn(move || {
            let conn = match db::connect(&db_file) {
                Ok(conn) => conn,
                Err(e) => {
                    eprintln!("grindlog: sync thread disabled: {e}");
                    return;
                }
            };
            let mut next = Instant::now();
            let mut failures = 0usize;
            let mut last_run = String::new();
            loop {
                if engine::is_enabled(&conn).unwrap_or(false) {
                    let now = Instant::now();
                    let settled = stamp(-DEBOUNCE_MS);
                    let dirty = failures == 0
                        && engine::newest_change(&conn)
                            .ok()
                            .flatten()
                            .is_some_and(|t| t > last_run && t < settled);
                    if now >= next || dirty {
                        last_run = stamp(0);
                        match run_now(&db_file, &gate) {
                            Ok(report) => {
                                failures = 0;
                                next = now + PERIOD;
                                notify(&app, Some(&report));
                            }
                            Err(e) => {
                                eprintln!("grindlog: sync failed: {e}");
                                next = now + BACKOFF[failures.min(BACKOFF.len() - 1)];
                                failures += 1;
                                notify(&app, None);
                            }
                        }
                    }
                }
                match wake.recv_timeout(TICK) {
                    Ok(()) => next = Instant::now(),
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            }
        });
    if let Err(e) = spawned {
        eprintln!("grindlog: failed to start sync thread: {e}");
    }
}
