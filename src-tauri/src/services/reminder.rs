//! Daily reminder: at the configured time, if nothing has been completed
//! today, remind once per logical day. Scheduling and delivery live in
//! `desktop.rs`; everything here is plain logic over a `Connection`.

use chrono::{Duration, NaiveDateTime, NaiveTime};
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

/// What the scheduler needs to know; `None` from [`plan`] means reminders are off.
#[derive(Debug, PartialEq)]
pub struct Plan {
    pub time: NaiveTime,
    /// The time has passed today and no reminder went out yet.
    pub check_now: bool,
}

pub fn body(planned: i64, due_reviews: i64) -> String {
    match (planned, due_reviews) {
        (0, 0) => "花几分钟做一道题或看一个知识点吧".into(),
        (p, 0) => format!("今天计划了 {p} 项，还一项都没完成"),
        (0, r) => format!("有 {r} 项复习已到期"),
        (p, r) => format!("今天计划了 {p} 项，另有 {r} 项复习到期"),
    }
}

fn reminded_today(conn: &Connection) -> AppResult<bool> {
    let today = super::today(conn)?;
    Ok(get_meta(conn, LAST_REMINDED_KEY)?.as_deref() == Some(today.as_str()))
}

pub fn plan(conn: &Connection, now: NaiveTime) -> AppResult<Option<Plan>> {
    let s = settings::get(conn)?;
    if !s.reminder_enabled {
        return Ok(None);
    }
    let time = parse_cutoff(&s.reminder_time)?;
    Ok(Some(Plan {
        time,
        check_now: now >= time && !reminded_today(conn)?,
    }))
}

/// Next occurrence of `time` strictly after `now`.
pub fn next_fire(now: NaiveDateTime, time: NaiveTime) -> NaiveDateTime {
    let today = now.date().and_time(time);
    if now < today {
        today
    } else {
        today + Duration::days(1)
    }
}

/// The reminder to show at local time `now`, if any. Marks today as reminded
/// when it returns one.
pub fn due(conn: &Connection, now: NaiveTime) -> AppResult<Option<Reminder>> {
    let s = settings::get(conn)?;
    if !s.reminder_enabled || now < parse_cutoff(&s.reminder_time)? || reminded_today(conn)? {
        return Ok(None);
    }
    let today = super::today(conn)?;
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

    fn at(h: u32, m: u32) -> NaiveTime {
        NaiveTime::from_hms_opt(h, m, 0).unwrap()
    }

    fn enable(conn: &mut Connection, time: &str) {
        let on = SettingsPatch {
            reminder_enabled: Some(true),
            reminder_time: Some(time.into()),
            ..Default::default()
        };
        settings::update(conn, on).unwrap();
    }

    #[test]
    fn reminds_once_when_nothing_is_done() {
        let mut conn = open_in_memory().unwrap();
        let late = at(23, 59);
        assert!(due(&conn, late).unwrap().is_none(), "off by default");

        enable(&mut conn, "00:00");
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
        enable(&mut conn, "23:59");
        assert!(due(&conn, at(0, 0)).unwrap().is_none());
    }

    #[test]
    fn plan_is_idle_when_off_and_checks_once_after_the_time() {
        let mut conn = open_in_memory().unwrap();
        assert_eq!(plan(&conn, at(12, 0)).unwrap(), None);

        enable(&mut conn, "21:30");
        let before = plan(&conn, at(21, 0)).unwrap().unwrap();
        assert_eq!((before.time, before.check_now), (at(21, 30), false));
        assert!(plan(&conn, at(22, 0)).unwrap().unwrap().check_now);

        let today = crate::services::today(&conn).unwrap();
        set_meta(&conn, LAST_REMINDED_KEY, &today).unwrap();
        assert!(!plan(&conn, at(22, 0)).unwrap().unwrap().check_now);
    }

    #[test]
    fn next_fire_rolls_over_to_tomorrow() {
        let day = chrono::NaiveDate::from_ymd_opt(2026, 12, 2).unwrap();
        let time = at(21, 30);
        assert_eq!(next_fire(day.and_time(at(9, 0)), time), day.and_time(time));
        let tomorrow = day.succ_opt().unwrap().and_time(time);
        assert_eq!(next_fire(day.and_time(time), time), tomorrow);
        assert_eq!(next_fire(day.and_time(at(23, 0)), time), tomorrow);
    }

    #[test]
    fn body_mentions_plans_and_reviews() {
        assert_eq!(body(2, 3), "今天计划了 2 项，另有 3 项复习到期");
        assert_eq!(body(0, 1), "有 1 项复习已到期");
    }
}
