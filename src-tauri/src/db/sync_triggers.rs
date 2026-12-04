//! Change-capture triggers from `migrations/0004_sync.sql`.

use std::collections::HashSet;
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, params};

use super::{open_in_memory, set_meta};

const T: &str = "2026-12-04T00:00:00Z";
/// Separator inside composite sync keys (`char(31)` in SQL).
const US: char = '\u{1f}';

type Entry = (String, String, String);

fn db() -> Connection {
    open_in_memory().unwrap()
}

fn capture(c: &Connection, on: bool) {
    c.execute(
        "UPDATE sync_local SET value = ?1 WHERE key = 'capture'",
        [if on { "1" } else { "0" }],
    )
    .unwrap();
}

fn outbox(c: &Connection) -> Vec<Entry> {
    let mut st = c
        .prepare("SELECT entity, key, op FROM sync_outbox ORDER BY entity, key")
        .unwrap();
    st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

fn clear(c: &Connection) {
    c.execute("DELETE FROM sync_outbox", []).unwrap();
}

fn e(entity: &str, key: &str, op: &str) -> Entry {
    (entity.into(), key.into(), op.into())
}

fn problem(c: &Connection, fid: &str) -> i64 {
    c.execute(
        "INSERT INTO problems (frontend_id, title, created_at) VALUES (?1, ?2, ?3)",
        params![fid, format!("P{fid}"), T],
    )
    .unwrap();
    c.last_insert_rowid()
}

fn topic(c: &Connection, subject: &str) -> i64 {
    c.execute(
        "INSERT INTO topics (category, subject, point, created_at) VALUES ('java', ?1, 'hashmap', ?2)",
        params![subject, T],
    )
    .unwrap();
    c.last_insert_rowid()
}

fn alias(c: &Connection, topic_id: i64) {
    c.execute(
        "INSERT INTO topic_aliases (category, alias_key, topic_id, source, created_at)
         VALUES ('java', 'hm', ?1, 'manual', ?2)",
        params![topic_id, T],
    )
    .unwrap();
}

fn lc_task(c: &Connection, problem_id: i64) -> i64 {
    c.execute(
        "INSERT INTO tasks (day, kind, problem_id, created_at, updated_at)
         VALUES ('2026-12-04', 'lc', ?1, ?2, ?2)",
        params![problem_id, T],
    )
    .unwrap();
    c.last_insert_rowid()
}

fn attempt(c: &Connection, task_id: i64) -> i64 {
    c.execute(
        "INSERT INTO attempts (task_id, created_at) VALUES (?1, ?2)",
        params![task_id, T],
    )
    .unwrap();
    c.last_insert_rowid()
}

fn list(c: &Connection, name: &str) -> i64 {
    c.execute(
        "INSERT INTO problem_lists (name, created_at) VALUES (?1, ?2)",
        params![name, T],
    )
    .unwrap();
    c.last_insert_rowid()
}

fn list_item(c: &Connection, list_id: i64, problem_id: i64) {
    c.execute(
        "INSERT INTO problem_list_items (list_id, problem_id, position) VALUES (?1, ?2, 0)",
        params![list_id, problem_id],
    )
    .unwrap();
}

fn uid_of(c: &Connection, table: &str, id: i64) -> String {
    c.query_row(
        &format!("SELECT uid FROM {table} WHERE id = ?1"),
        [id],
        |r| r.get(0),
    )
    .unwrap()
}

fn assert_uuid_v7(u: &str) {
    let b = u.as_bytes();
    assert_eq!(b.len(), 36, "{u}");
    for i in [8, 13, 18, 23] {
        assert_eq!(b[i], b'-', "{u}");
    }
    assert!(
        u.chars()
            .all(|ch| ch == '-' || (ch.is_ascii_hexdigit() && !ch.is_ascii_uppercase())),
        "{u}"
    );
    assert_eq!(b[14], b'7', "version nibble: {u}");
    assert!(b"89ab".contains(&b[19]), "variant nibble: {u}");
    let ms = u64::from_str_radix(&format!("{}{}", &u[0..8], &u[9..13]), 16).unwrap();
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    assert!(
        ms.abs_diff(now) < 60_000,
        "timestamp {ms} vs now {now}: {u}"
    );
}

#[test]
fn nothing_is_recorded_until_capture_is_on() {
    let c = db();
    let p = problem(&c, "9001");
    let t = lc_task(&c, p);
    attempt(&c, t);
    set_meta(&c, "day_cutoff", "05:00").unwrap();
    c.execute("DELETE FROM tasks WHERE id = ?1", [t]).unwrap();
    assert!(outbox(&c).is_empty());
}

#[test]
fn new_rows_get_unique_uuid_v7() {
    let c = db();
    let mut seen = HashSet::new();
    for i in 0..60 {
        let p = problem(&c, &format!("9{i:03}"));
        let u = uid_of(&c, "tasks", lc_task(&c, p));
        assert_uuid_v7(&u);
        assert!(seen.insert(u), "duplicate uid");
    }
    let p = problem(&c, "8001");
    let a = attempt(&c, lc_task(&c, p));
    assert_uuid_v7(&uid_of(&c, "attempts", a));
    c.execute(
        "INSERT INTO reviews (kind, problem_id, due_day) VALUES ('lc', ?1, '2026-12-10')",
        [p],
    )
    .unwrap();
    assert_uuid_v7(&uid_of(&c, "reviews", c.last_insert_rowid()));
    let l = list(&c, "sync-test");
    assert_uuid_v7(&uid_of(&c, "problem_lists", l));
}

#[test]
fn records_changes_under_sync_keys() {
    let c = db();
    capture(&c, true);
    let p = problem(&c, "9001");
    let tp = topic(&c, "集合");
    alias(&c, tp);
    c.execute(
        "INSERT INTO problem_patterns (problem_id, primary_pattern, source, updated_at)
         VALUES (?1, 'two_pointers', 'manual', ?2)",
        params![p, T],
    )
    .unwrap();
    let t = lc_task(&c, p);
    let a = attempt(&c, t);
    let l = list(&c, "sync-test");
    list_item(&c, l, p);
    set_meta(&c, "day_cutoff", "05:00").unwrap();
    set_meta(&c, "sync_test_device_state", "x").unwrap();

    let (tu, au, lu) = (
        uid_of(&c, "tasks", t),
        uid_of(&c, "attempts", a),
        uid_of(&c, "problem_lists", l),
    );
    let mut want = vec![
        e("alias", &format!("java{US}hm"), "upsert"),
        e("attempt", &au, "upsert"),
        e("list", &lu, "upsert"),
        e("list_item", &format!("{lu}{US}9001"), "upsert"),
        e("pattern", "9001", "upsert"),
        e("problem", "9001", "upsert"),
        e("setting", "day_cutoff", "upsert"),
        e("task", &tu, "upsert"),
        e("topic", &format!("java{US}集合{US}hashmap"), "upsert"),
    ];
    want.sort();
    assert_eq!(outbox(&c), want);
}

#[test]
fn writing_back_the_same_values_is_not_a_change() {
    let c = db();
    capture(&c, true);
    let p = problem(&c, "9001");
    let t = lc_task(&c, p);
    clear(&c);

    set_meta(&c, "day_cutoff", "04:00").unwrap();
    c.execute(
        "UPDATE tasks SET status = status, updated_at = '2026-12-05T00:00:00Z' WHERE id = ?1",
        [t],
    )
    .unwrap();
    c.execute(
        "INSERT INTO problems (frontend_id, title, created_at) VALUES ('9001', 'P9001', ?1)
         ON CONFLICT(frontend_id) DO UPDATE SET title = excluded.title",
        [T],
    )
    .unwrap();
    c.execute(
        "INSERT OR IGNORE INTO problems (frontend_id, title, created_at) VALUES ('9001', 'other', ?1)",
        [T],
    )
    .unwrap();
    assert!(outbox(&c).is_empty(), "{:?}", outbox(&c));

    c.execute("UPDATE tasks SET status = 'done' WHERE id = ?1", [t])
        .unwrap();
    assert_eq!(
        outbox(&c),
        vec![e("task", &uid_of(&c, "tasks", t), "upsert")]
    );
}

#[test]
fn outbox_keeps_the_last_op_even_under_insert_or_ignore() {
    let c = db();
    capture(&c, true);
    let p = problem(&c, "9001");
    c.execute("DELETE FROM problems WHERE id = ?1", [p])
        .unwrap();
    assert_eq!(outbox(&c), vec![e("problem", "9001", "delete")]);

    c.execute(
        "INSERT OR IGNORE INTO problems (frontend_id, title, created_at) VALUES ('9001', 'again', ?1)",
        [T],
    )
    .unwrap();
    assert_eq!(outbox(&c), vec![e("problem", "9001", "upsert")]);
}

#[test]
fn cascaded_deletes_leave_tombstones() {
    let c = db();
    capture(&c, true);
    let p = problem(&c, "9001");
    let t = lc_task(&c, p);
    let (a1, a2) = (attempt(&c, t), attempt(&c, t));
    let (tu, a1u, a2u) = (
        uid_of(&c, "tasks", t),
        uid_of(&c, "attempts", a1),
        uid_of(&c, "attempts", a2),
    );
    let l = list(&c, "sync-test");
    list_item(&c, l, p);
    let lu = uid_of(&c, "problem_lists", l);
    clear(&c);

    c.execute("DELETE FROM tasks WHERE id = ?1", [t]).unwrap();
    let mut want = vec![
        e("attempt", &a1u, "delete"),
        e("attempt", &a2u, "delete"),
        e("task", &tu, "delete"),
    ];
    want.sort();
    assert_eq!(outbox(&c), want);

    clear(&c);
    c.execute("DELETE FROM problem_lists WHERE id = ?1", [l])
        .unwrap();
    let got = outbox(&c);
    assert!(got.contains(&e("list", &lu, "delete")), "{got:?}");
    assert!(got.iter().all(|x| x.2 == "delete"), "{got:?}");
}

#[test]
fn sync_keys_cannot_change() {
    let c = db();
    let p = problem(&c, "9001");
    let tp = topic(&c, "集合");
    alias(&c, tp);
    let t = lc_task(&c, p);
    let rejected = [
        ("UPDATE problems SET frontend_id = '9002' WHERE id = ?1", p),
        ("UPDATE topics SET subject = '集合框架' WHERE id = ?1", tp),
        ("UPDATE topics SET point = '' WHERE id = ?1", tp),
        (
            "UPDATE topic_aliases SET alias_key = 'hashmap' WHERE topic_id = ?1",
            tp,
        ),
        ("UPDATE tasks SET uid = 'x' WHERE id = ?1", t),
    ];
    for (sql, id) in rejected {
        let err = c.execute(sql, [id]).unwrap_err().to_string();
        assert!(err.contains("immutable"), "{sql}: {err}");
    }
    c.execute(
        "UPDATE problems SET title = 'renamed', frontend_id = frontend_id WHERE id = ?1",
        [p],
    )
    .unwrap();
    c.execute("UPDATE tasks SET uid = uid WHERE id = ?1", [t])
        .unwrap();
    c.execute("UPDATE topics SET merged_into = NULL WHERE id = ?1", [tp])
        .unwrap();
}

#[test]
fn applying_remote_rows_is_not_echoed() {
    let mut c = db();
    capture(&c, true);
    let tx = c.transaction().unwrap();
    capture(&tx, false);
    problem(&tx, "9001");
    capture(&tx, true);
    tx.commit().unwrap();
    assert!(outbox(&c).is_empty());

    problem(&c, "9002");
    assert_eq!(outbox(&c), vec![e("problem", "9002", "upsert")]);
}
