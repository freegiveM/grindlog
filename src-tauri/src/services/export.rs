//! Human-readable exports: CSV of every record, and Markdown of a date range
//! (the whole history, or one week as a weekly review).

use chrono::Datelike;
use rusqlite::{Connection, params};

use super::tasks::{SELECT_VIEW, TaskView, to_view};
use crate::day::parse_day;
use crate::error::{AppError, AppResult};

const FIRST_DAY: &str = "0000-01-01";
const LAST_DAY: &str = "9999-12-31";
const WEEKDAYS: [&str; 7] = ["周一", "周二", "周三", "周四", "周五", "周六", "周日"];
const ORDINAL: [&str; 11] = [
    "", "一", "二", "三", "四", "五", "六", "七", "八", "九", "十",
];

const CSV_HEADER: [&str; 15] = [
    "day",
    "kind",
    "status",
    "mode",
    "source",
    "frontend_id",
    "title",
    "difficulty",
    "category",
    "subject",
    "point",
    "attempt_no",
    "duration_min",
    "independent",
    "note",
];

fn range(conn: &Connection, from: &str, to: &str) -> AppResult<Vec<TaskView>> {
    let mut stmt = conn.prepare(&format!(
        "{SELECT_VIEW} AND t.day BETWEEN ?1 AND ?2 ORDER BY t.day, t.sort_order, t.id"
    ))?;
    let rows = stmt.query_map(params![from, to], to_view)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Quotes a CSV cell when needed; cells that a spreadsheet would run as a
/// formula get a leading apostrophe.
fn cell(value: &str) -> String {
    let value = if value.starts_with(['=', '+', '@', '\t']) {
        format!("'{value}")
    } else {
        value.to_owned()
    };
    if value.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value
    }
}

/// Every record, oldest first. Starts with a BOM so Excel reads UTF-8.
pub fn csv(conn: &Connection) -> AppResult<String> {
    let opt = |v: &Option<String>| v.clone().unwrap_or_default();
    let mut out = String::from("\u{feff}");
    out.push_str(&CSV_HEADER.join(","));
    out.push_str("\r\n");
    for t in range(conn, FIRST_DAY, LAST_DAY)? {
        let row = [
            t.day.clone(),
            t.kind.clone(),
            t.status.clone(),
            t.mode.clone(),
            t.source.clone(),
            opt(&t.frontend_id),
            opt(&t.title),
            opt(&t.difficulty),
            opt(&t.category),
            opt(&t.subject),
            opt(&t.point),
            t.attempt_no.to_string(),
            t.duration_min.map(|m| m.to_string()).unwrap_or_default(),
            t.independent.map(|b| b.to_string()).unwrap_or_default(),
            t.note.clone(),
        ];
        out.push_str(&row.iter().map(|v| cell(v)).collect::<Vec<_>>().join(","));
        out.push_str("\r\n");
    }
    Ok(out)
}

fn name(t: &TaskView) -> String {
    if t.kind == "lc" {
        format!(
            "{} {}",
            t.frontend_id.as_deref().unwrap_or(""),
            t.title.as_deref().unwrap_or("")
        )
    } else {
        [
            t.category.as_deref(),
            t.subject.as_deref(),
            t.point.as_deref(),
        ]
        .into_iter()
        .flatten()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
    }
}

fn tags(t: &TaskView) -> Vec<String> {
    let mut tags = Vec::new();
    if t.attempt_no > 1 {
        let n = t.attempt_no as usize;
        tags.push(match ORDINAL.get(n) {
            Some(o) if t.kind == "lc" => format!("{o}刷"),
            _ => format!("第 {n} 次"),
        });
    }
    if t.mode == "review" {
        tags.push("复习".into());
    }
    if let Some(m) = t.duration_min {
        tags.push(format!("{m} min"));
    }
    match t.independent {
        Some(true) => tags.push("独立完成".into()),
        Some(false) => tags.push("看了题解".into()),
        None => {}
    }
    if t.source == "backfill" {
        tags.push("补记".into());
    }
    tags
}

fn day_heading(day: &str) -> AppResult<String> {
    let d = parse_day(day)?;
    Ok(format!(
        "## {day} {}",
        WEEKDAYS[d.weekday().num_days_from_monday() as usize]
    ))
}

/// Records between `from` and `to` (inclusive, both optional) as Markdown,
/// with a short summary on top.
pub fn markdown(conn: &Connection, from: Option<&str>, to: Option<&str>) -> AppResult<String> {
    for day in [from, to].into_iter().flatten() {
        parse_day(day)?;
    }
    let (start, end) = (from.unwrap_or(FIRST_DAY), to.unwrap_or(LAST_DAY));
    if start > end {
        return Err(AppError::Invalid("start day is after end day".into()));
    }
    let tasks = range(conn, start, end)?;
    let done: Vec<&TaskView> = tasks.iter().filter(|t| t.status == "done").collect();
    let mut active: Vec<&str> = done.iter().map(|t| t.day.as_str()).collect();
    active.dedup();
    let lc = done.iter().filter(|t| t.kind == "lc").count();
    let minutes: i64 = done.iter().filter_map(|t| t.duration_min).sum();

    let mut out = match (from, to) {
        (Some(f), Some(t)) => format!("# Grindlog 回顾 {f} ~ {t}\n\n"),
        _ => "# Grindlog 学习记录\n\n".to_owned(),
    };
    out.push_str(&format!(
        "- 打卡 {} 天，完成 {} / {} 项（力扣 {lc}，八股 {}）\n",
        active.len(),
        done.len(),
        tasks.len(),
        done.len() - lc
    ));
    if minutes > 0 {
        out.push_str(&format!("- 累计用时 {minutes} 分钟\n"));
    }
    if tasks.is_empty() {
        out.push_str("\n这段时间没有记录。\n");
    }

    let mut current: Option<&str> = None;
    for t in &tasks {
        if current != Some(t.day.as_str()) {
            out.push_str(&format!("\n{}\n\n", day_heading(&t.day)?));
            current = Some(&t.day);
        }
        let check = if t.status == "done" { "x" } else { " " };
        let tags = tags(t);
        let suffix = if tags.is_empty() {
            String::new()
        } else {
            format!(" · {}", tags.join(" · "))
        };
        out.push_str(&format!("- [{check}] {}{suffix}\n", name(t).trim()));
        for line in t.note.lines() {
            out.push_str(&format!("  {line}\n"));
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::open_in_memory;
    use crate::services::tasks::{Mode, NewTask, Status, TaskEdit, add, set_status, update};

    #[test]
    fn csv_escapes_and_guards_cells() {
        assert_eq!(cell("plain"), "plain");
        assert_eq!(cell("a,b"), "\"a,b\"");
        assert_eq!(cell("say \"hi\"\nok"), "\"say \"\"hi\"\"\nok\"");
        assert_eq!(cell("=1+1"), "'=1+1");

        let mut conn = open_in_memory().unwrap();
        let t = add(&mut conn, NewTask::lc("2026-12-01", "206")).unwrap();
        let edit = TaskEdit {
            mode: Mode::Learn,
            note: "头插法, 注意 prev".into(),
            duration_min: Some(15),
            independent: Some(true),
        };
        update(&mut conn, t.id, edit).unwrap();
        let out = csv(&conn).unwrap();
        let lines: Vec<&str> = out.trim_start_matches('\u{feff}').lines().collect();
        assert_eq!(lines.len(), 2);
        assert!(lines[1].starts_with("2026-12-01,lc,planned,learn,"));
        assert!(lines[1].ends_with(",1,15,true,\"头插法, 注意 prev\""));
    }

    #[test]
    fn markdown_groups_by_day_with_summary() {
        let mut conn = open_in_memory().unwrap();
        let a = add(&mut conn, NewTask::lc("2026-11-30", "206")).unwrap();
        set_status(&conn, a.id, Status::Done).unwrap();
        add(&mut conn, NewTask::lc("2026-12-02", "146")).unwrap();
        add(&mut conn, NewTask::lc("2026-12-09", "1")).unwrap();

        let md = markdown(&conn, Some("2026-11-30"), Some("2026-12-06")).unwrap();
        assert!(md.starts_with("# Grindlog 回顾 2026-11-30 ~ 2026-12-06"));
        assert!(md.contains("- 打卡 1 天，完成 1 / 2 项（力扣 1，八股 0）"));
        assert!(md.contains("## 2026-11-30 周一\n\n- [x] 206 反转链表"));
        assert!(md.contains("## 2026-12-02 周三\n\n- [ ] 146 LRU 缓存"));
        assert!(!md.contains("两数之和"), "outside the range");

        assert!(markdown(&conn, None, None).unwrap().contains("两数之和"));
        assert!(markdown(&conn, Some("2026-12-06"), Some("2026-11-30")).is_err());
        assert!(markdown(&conn, Some("12/06"), None).is_err());
    }
}
