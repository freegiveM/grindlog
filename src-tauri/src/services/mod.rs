//! Business logic. Each submodule owns one domain and takes a plain
//! `Connection`, so it is testable without Tauri.

pub mod backup;
pub mod catalog;
pub mod export;
pub mod galaxy;
pub mod history;
pub mod insights;
pub mod jobs;
pub mod lists;
pub mod normalize;
pub mod patterns;
pub mod reminder;
pub mod reviews;
pub mod settings;
pub mod stats;
pub mod study;
pub mod tasks;
pub mod transfer;

use rusqlite::Connection;

use crate::{day, db, error::AppResult};

/// Today's logical day according to the configured cutoff.
pub fn today(conn: &Connection) -> AppResult<String> {
    let cutoff = db::get_meta(conn, settings::DAY_CUTOFF_KEY)?
        .unwrap_or_else(|| settings::DEFAULT_CUTOFF.into());
    Ok(day::today(day::parse_cutoff(&cutoff)?))
}
