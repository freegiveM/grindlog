//! Logical-day calculation. A local time earlier than the cutoff belongs to
//! the previous day (e.g. 01:30 with a 04:00 cutoff counts as yesterday).

use chrono::{Local, NaiveDate, NaiveDateTime, NaiveTime, SecondsFormat, Utc};

use crate::error::{AppError, AppResult};

pub const DAY_FORMAT: &str = "%Y-%m-%d";

pub fn parse_cutoff(s: &str) -> AppResult<NaiveTime> {
    NaiveTime::parse_from_str(s, "%H:%M")
        .map_err(|_| AppError::Invalid(format!("day cutoff must be HH:MM, got `{s}`")))
}

pub fn parse_day(s: &str) -> AppResult<NaiveDate> {
    NaiveDate::parse_from_str(s, DAY_FORMAT)
        .map_err(|_| AppError::Invalid(format!("day must be YYYY-MM-DD, got `{s}`")))
}

pub fn logical_day(now: NaiveDateTime, cutoff: NaiveTime) -> NaiveDate {
    let date = now.date();
    if now.time() < cutoff {
        date.pred_opt().unwrap_or(date)
    } else {
        date
    }
}

/// Today's logical day as `YYYY-MM-DD`.
pub fn today(cutoff: NaiveTime) -> String {
    logical_day(Local::now().naive_local(), cutoff)
        .format(DAY_FORMAT)
        .to_string()
}

/// Current UTC timestamp in ISO 8601.
pub fn now_utc() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M").unwrap()
    }

    #[test]
    fn before_cutoff_counts_as_previous_day() {
        let cutoff = parse_cutoff("04:00").unwrap();
        assert_eq!(
            logical_day(at("2026-12-03 01:30"), cutoff).to_string(),
            "2026-12-02"
        );
        assert_eq!(
            logical_day(at("2026-12-03 04:00"), cutoff).to_string(),
            "2026-12-03"
        );
    }

    #[test]
    fn rejects_malformed_input() {
        assert!(parse_cutoff("4am").is_err());
        assert!(parse_day("2026/12/02").is_err());
    }
}
