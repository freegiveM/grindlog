//! Business logic. Each submodule owns one domain and takes a plain
//! `Connection`, so it is testable without Tauri.

pub mod catalog;
pub mod history;
pub mod lists;
pub mod reviews;
pub mod tasks;

use rusqlite::Connection;

use crate::{day, db, error::AppResult};

/// Today's logical day according to the configured cutoff.
pub fn today(conn: &Connection) -> AppResult<String> {
    let cutoff = db::get_meta(conn, "day_cutoff")?.unwrap_or_else(|| "04:00".into());
    Ok(day::today(day::parse_cutoff(&cutoff)?))
}
