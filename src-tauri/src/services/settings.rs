//! User settings, stored as `meta` rows.

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use super::backup;
use crate::day::parse_cutoff;
use crate::db::{get_meta, set_meta};
use crate::error::{AppError, AppResult};

pub const DAY_CUTOFF_KEY: &str = "day_cutoff";
pub const CLOSE_TO_TRAY_KEY: &str = "close_to_tray";
pub const SHORTCUT_KEY: &str = "quick_shortcut";
pub const BACKUP_KEEP_KEY: &str = "backup_keep";
pub const THEME_KEY: &str = "theme";
pub const REMINDER_ENABLED_KEY: &str = "reminder_enabled";
pub const REMINDER_TIME_KEY: &str = "reminder_time";
pub const DEFAULT_SHORTCUT: &str = "Alt+Shift+G";
pub const DEFAULT_CUTOFF: &str = "04:00";
const DEFAULT_REMINDER_TIME: &str = "21:30";
const DEFAULT_BACKUP_KEEP: usize = 7;
const MAX_BACKUP_KEEP: i64 = 100;
const THEMES: &[&str] = &["system", "light", "dark"];

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub day_cutoff: String,
    pub close_to_tray: bool,
    pub quick_shortcut: String,
    pub backup_keep: i64,
    pub last_backup_at: Option<String>,
    /// `system`, `light` or `dark`.
    pub theme: String,
    pub reminder_enabled: bool,
    /// `HH:MM`, local time.
    pub reminder_time: String,
    /// Half-life of the galaxy frequency score, in days.
    pub half_life_days: f64,
}

/// Fields left out are kept as they are.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsPatch {
    #[serde(default)]
    pub day_cutoff: Option<String>,
    #[serde(default)]
    pub close_to_tray: Option<bool>,
    #[serde(default)]
    pub quick_shortcut: Option<String>,
    #[serde(default)]
    pub backup_keep: Option<i64>,
    #[serde(default)]
    pub theme: Option<String>,
    #[serde(default)]
    pub reminder_enabled: Option<bool>,
    #[serde(default)]
    pub reminder_time: Option<String>,
    #[serde(default)]
    pub half_life_days: Option<f64>,
}

/// How many backup files to keep.
pub fn backup_keep(conn: &Connection) -> AppResult<usize> {
    Ok(get_meta(conn, BACKUP_KEEP_KEY)?
        .and_then(|v| v.parse::<usize>().ok())
        .filter(|n| *n > 0)
        .unwrap_or(DEFAULT_BACKUP_KEEP))
}

const fn flag(on: bool) -> &'static str {
    if on { "1" } else { "0" }
}

pub fn get(conn: &Connection) -> AppResult<Settings> {
    Ok(Settings {
        day_cutoff: get_meta(conn, DAY_CUTOFF_KEY)?.unwrap_or_else(|| DEFAULT_CUTOFF.into()),
        close_to_tray: get_meta(conn, CLOSE_TO_TRAY_KEY)?.is_none_or(|v| v != "0"),
        quick_shortcut: get_meta(conn, SHORTCUT_KEY)?.unwrap_or_else(|| DEFAULT_SHORTCUT.into()),
        backup_keep: backup_keep(conn)? as i64,
        last_backup_at: get_meta(conn, backup::LAST_BACKUP_KEY)?,
        theme: get_meta(conn, THEME_KEY)?
            .filter(|t| THEMES.contains(&t.as_str()))
            .unwrap_or_else(|| THEMES[0].into()),
        reminder_enabled: get_meta(conn, REMINDER_ENABLED_KEY)?.is_some_and(|v| v == "1"),
        reminder_time: get_meta(conn, REMINDER_TIME_KEY)?
            .unwrap_or_else(|| DEFAULT_REMINDER_TIME.into()),
        half_life_days: super::insights::half_life(conn)?,
    })
}

fn hhmm(value: &str) -> AppResult<String> {
    Ok(parse_cutoff(value.trim())?.format("%H:%M").to_string())
}

/// Validates the whole patch first, so an invalid field writes nothing.
pub fn update(conn: &mut Connection, patch: SettingsPatch) -> AppResult<Settings> {
    let mut writes: Vec<(&str, String)> = Vec::new();
    if let Some(cutoff) = patch.day_cutoff {
        writes.push((DAY_CUTOFF_KEY, hhmm(&cutoff)?));
    }
    if let Some(to_tray) = patch.close_to_tray {
        writes.push((CLOSE_TO_TRAY_KEY, flag(to_tray).into()));
    }
    if let Some(shortcut) = patch.quick_shortcut {
        let shortcut = shortcut.trim();
        if shortcut.is_empty() {
            return Err(AppError::Invalid("shortcut is required".into()));
        }
        writes.push((SHORTCUT_KEY, shortcut.into()));
    }
    if let Some(keep) = patch.backup_keep {
        if !(1..=MAX_BACKUP_KEEP).contains(&keep) {
            return Err(AppError::Invalid(format!(
                "backup count must be between 1 and {MAX_BACKUP_KEEP}"
            )));
        }
        writes.push((BACKUP_KEEP_KEY, keep.to_string()));
    }
    if let Some(theme) = patch.theme {
        let theme = theme.trim();
        if !THEMES.contains(&theme) {
            return Err(AppError::Invalid(format!("unknown theme `{theme}`")));
        }
        writes.push((THEME_KEY, theme.into()));
    }
    if let Some(enabled) = patch.reminder_enabled {
        writes.push((REMINDER_ENABLED_KEY, flag(enabled).into()));
    }
    if let Some(time) = patch.reminder_time {
        writes.push((REMINDER_TIME_KEY, hhmm(&time)?));
    }
    let half_life_changed = match patch.half_life_days {
        Some(d) if d.is_finite() && (1.0..=3650.0).contains(&d) => {
            writes.push((super::insights::HALF_LIFE_KEY, d.to_string()));
            true
        }
        Some(_) => {
            return Err(AppError::Invalid(
                "half-life must be between 1 and 3650 days".into(),
            ));
        }
        None => false,
    };
    let tx = conn.transaction()?;
    for (key, value) in &writes {
        set_meta(&tx, key, value)?;
    }
    if half_life_changed {
        // Scores depend on the half-life: recompute them in the background.
        super::jobs::stats_dirty(&tx, chrono::Utc::now())?;
    }
    tx.commit()?;
    get(conn)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::open_in_memory;

    #[test]
    fn defaults_validation_and_update() {
        let mut conn = open_in_memory().unwrap();
        let s = get(&conn).unwrap();
        assert_eq!(
            (
                s.day_cutoff.as_str(),
                s.close_to_tray,
                s.quick_shortcut.as_str(),
                s.backup_keep,
                s.theme.as_str(),
            ),
            ("04:00", true, DEFAULT_SHORTCUT, 7, "system")
        );
        assert_eq!(
            (s.reminder_enabled, s.reminder_time.as_str()),
            (false, "21:30")
        );

        let bad = SettingsPatch {
            day_cutoff: Some("25:00".into()),
            close_to_tray: Some(false),
            ..Default::default()
        };
        assert!(update(&mut conn, bad).is_err());
        assert!(
            get(&conn).unwrap().close_to_tray,
            "invalid patch writes nothing"
        );
        for bad in [
            SettingsPatch {
                backup_keep: Some(0),
                ..Default::default()
            },
            SettingsPatch {
                theme: Some("neon".into()),
                ..Default::default()
            },
            SettingsPatch {
                reminder_time: Some("9pm".into()),
                ..Default::default()
            },
            SettingsPatch {
                half_life_days: Some(0.0),
                ..Default::default()
            },
            SettingsPatch {
                half_life_days: Some(f64::NAN),
                ..Default::default()
            },
        ] {
            assert!(update(&mut conn, bad).is_err());
        }

        let s = update(
            &mut conn,
            SettingsPatch {
                day_cutoff: Some("5:30".into()),
                close_to_tray: Some(false),
                quick_shortcut: Some(" Ctrl+Alt+K ".into()),
                backup_keep: Some(3),
                theme: Some("dark".into()),
                reminder_enabled: Some(true),
                reminder_time: Some("9:05".into()),
                half_life_days: Some(45.0),
            },
        )
        .unwrap();
        assert!((s.half_life_days - 45.0).abs() < 1e-9);
        let queued: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM jobs WHERE kind = 'refresh_stats'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(queued, 1, "changing the half-life queues a stats refresh");
        assert_eq!(
            (
                s.day_cutoff.as_str(),
                s.close_to_tray,
                s.quick_shortcut.as_str(),
                s.backup_keep,
                s.theme.as_str(),
            ),
            ("05:30", false, "Ctrl+Alt+K", 3, "dark")
        );
        assert_eq!(
            (s.reminder_enabled, s.reminder_time.as_str()),
            (true, "09:05")
        );
        assert_eq!(backup_keep(&conn).unwrap(), 3);
    }
}
