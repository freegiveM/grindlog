//! Manual smoke test against the real LLM configured in `.env`.
//!
//! Run with: `cargo test live_llm -- --ignored --nocapture --test-threads=1`

use chrono::Utc;
use rusqlite::Connection;

use crate::db::open_in_memory;
use crate::llm::{LlmClient, LlmConfig};
use crate::services::normalize;
use crate::services::patterns;
use crate::services::tasks::{self, Mode, NewTask, Subject};

fn add(conn: &mut Connection, subject: Subject) -> i64 {
    tasks::add(
        conn,
        NewTask {
            day: "2026-12-03".into(),
            subject,
            mode: Mode::Learn,
            note: String::new(),
            done: true,
            duration_min: None,
            independent: None,
        },
    )
    .unwrap()
    .id
}

fn dump(conn: &Connection, title: &str, sql: &str, id: i64) {
    println!("  [{title}]");
    let mut st = conn.prepare(sql).unwrap();
    let names: Vec<String> = st.column_names().map(|s| s.to_string()).collect();
    let rows = st
        .query_map([id], |r| {
            let mut out = Vec::new();
            for (i, n) in names.iter().enumerate() {
                let v: rusqlite::types::Value = r.get(i)?;
                out.push(format!("{n}={v:?}"));
            }
            Ok(out.join("  "))
        })
        .unwrap();
    for row in rows {
        println!("    {}", row.unwrap());
    }
}

#[test]
#[ignore = "calls the real LLM; needs GRINDLOG_LLM_API_KEY in .env"]
fn live_llm_normalize_and_classify() {
    let llm = LlmClient::new(LlmConfig::load(None));
    let mut conn = open_in_memory().unwrap();
    let lex = normalize::lexicon();

    println!("\n===== 八股规范化 =====");
    let cases = [
        ("Java", "AQS", "原理"),
        ("java", "aqs的实现原理", ""),
        ("MySQL", "mvcc", "怎么实现的"),
        ("mysql", "MVCC 实现原理", ""),
        ("计网", "三次握手为啥不是两次", ""),
        ("Redis", "缓存穿透 击穿 雪崩", ""),
        ("Redis", "缓存雪崩", ""),
    ];
    for (c, s, p) in cases {
        let id = add(
            &mut conn,
            Subject::Bagu {
                category: c.into(),
                subject: s.into(),
                point: p.into(),
            },
        );
        let res = normalize::normalize(&mut conn, lex, &llm, id, Utc::now());
        match res {
            Ok(d) => println!("\n输入 [{c}] {s} {p} -> {d:?}"),
            Err(e) => println!("\n输入 [{c}] {s} {p} -> ERROR {e}"),
        }
        dump(
            &conn,
            "topic",
            "SELECT tp.id, tp.category, tp.subject, tp.point FROM tasks t
             JOIN topics tp ON tp.id = t.topic_id WHERE t.id = ?1",
            id,
        );
        dump(
            &conn,
            "log",
            "SELECT * FROM normalize_log WHERE task_id = ?1",
            id,
        );
    }

    println!("\n===== 力扣分类（无标签，强制走 LLM）=====");
    let problems = [
        ("90146", "LRU 缓存"),
        ("90200", "岛屿数量"),
        ("90300", "最长递增子序列"),
        ("90042", "接雨水"),
    ];
    for (fid, title) in problems {
        let id = add(
            &mut conn,
            Subject::Lc {
                frontend_id: fid.into(),
                title: title.into(),
                difficulty: Some("medium".into()),
            },
        );
        let pid: i64 = conn
            .query_row("SELECT problem_id FROM tasks WHERE id = ?1", [id], |r| {
                r.get(0)
            })
            .unwrap();
        conn.execute("UPDATE problems SET tags = '[]' WHERE id = ?1", [pid])
            .unwrap();
        match patterns::classify(&conn, pid, &llm, Utc::now()) {
            Ok(_) => println!("\n{fid} {title} -> ok"),
            Err(e) => println!("\n{fid} {title} -> ERROR {e}"),
        }
        dump(
            &conn,
            "pattern",
            "SELECT * FROM problem_patterns WHERE problem_id = ?1",
            pid,
        );
    }
}
