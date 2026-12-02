//! Daily reminder decision: at the configured time, if nothing has been
//! completed today, remind once per logical day. Delivery lives in `desktop.rs`.

use chrono::NaiveTime;
use rusqlite::Connection;

use super::settings;
use crate::day::parse_cutoff;
use crate::db::{get_meta, set_meta};
use crate::error::AppResult;

/// Logical day of the last reminder; local state, not exported.
pub const LAST_REMINDED_KEY: &str = "last_reminded_day";

#[derive(Debug, PartialEq)]
pub struct Reminder {
    pub title: String,
    pub body: String,
}

pub fn body(planned: i64, due_reviews: i64) -> String {
    match (planned, due_reviews) {
        (0, 0) => "花几分钟做一道题或看一个知识点吧".into(),
        (p, 0) => format!("今天计划了 {p} 项，还一项都没完成"),
        (0, r) => format!("有 {r} 项复习已到期"),
        (p, r) => format!("今天计划了 {p} 项，另有 {r} 项复习到期"),
    }
}

/// The reminder to show at local time `now`, if any. Marks today as reminded
/// when it returns one.
pub fn due(conn: &Connection, now: NaiveTime) -> AppResult<Option<Reminder>> {
    let s = settings::get(conn)?;
    if !s.reminder_enabled || now < parse_cutoff(&s.reminder_time)? {
        return Ok(None);
    }
    let today = super::today(conn)?;
    if get_meta(conn, LAST_REMINDED_KEY)?.as_deref() == Some(today.as_str()) {
        return Ok(None);
    }
    let (total, done): (i64, i64) = conn.query_row(
        "SELECT COUNT(*), COALESCE(SUM(status = 'done'), 0)
         FROM tasks WHERE deleted_at IS NULL AND day = ?1",
        [&today],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    if done > 0 {
        return Ok(None);
    }
    let due_reviews: i64 = conn.query_row(
        "SELECT COUNT(*) FROM reviews WHERE done_at IS NULL AND due_day <= ?1",
        [&today],
        |r| r.get(0),
    )?;
    set_meta(conn, LAST_REMINDED_KEY, &today)?;
    Ok(Some(Reminder {
        title: "今天还没有打卡".into(),
        body: body(total, due_reviews),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::open_in_memory;
    use crate::services::settings::SettingsPatch;
    use crate::services::tasks::{NewTask, Status, add, set_status};

    #[test]
    fn reminds_once_when_nothing_is_done() {
        let mut conn = open_in_memory().unwrap();
        let late = NaiveTime::from_hms_opt(23, 59, 0).unwrap();
        assert!(due(&conn, late).unwrap().is_none(), "off by default");

        let on = SettingsPatch {
            reminder_enabled: Some(true),
            reminder_time: Some("00:00".into()),
            ..Default::default()
        };
        settings::update(&mut conn, on).unwrap();
        let today = crate::services::today(&conn).unwrap();
        add(&mut conn, NewTask::lc(&today, "206")).unwrap();

        let r = due(&conn, late).unwrap().unwrap();
        assert_eq!(r.body, body(1, 0));
        assert!(due(&conn, late).unwrap().is_none(), "once per day");

        set_meta(&conn, LAST_REMINDED_KEY, "").unwrap();
        let t = add(&mut conn, NewTask::lc(&today, "146")).unwrap();
        set_status(&conn, t.id, Status::Done).unwrap();
        assert!(due(&conn, late).unwrap().is_none(), "already checked in");
    }

    #[test]
    fn waits_for_the_configured_time() {
        let mut conn = open_in_memory().unwrap();
        let on = SettingsPatch {
            reminder_enabled: Some(true),
            reminder_time: Some("23:59".into()),
            ..Default::default()
        };
        settings::update(&mut conn, on).unwrap();
        let early = NaiveTime::from_hms_opt(0, 0, 0).unwrap();
        assert!(due(&conn, early).unwrap().is_none());
    }

    #[test]
    fn body_mentions_plans_and_reviews() {
        assert_eq!(body(2, 3), "今天计划了 2 项，另有 3 项复习到期");
        assert_eq!(body(0, 1), "有 1 项复习已到期");
    }
}
