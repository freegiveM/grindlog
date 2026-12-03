//! LeetCode solution-pattern classification (`problem_patterns`).
//!
//! Source priority: manual > catalog tag mapping > LLM. Each problem is
//! classified once and cached; rows with `source = 'manual'` are never
//! overwritten. The LLM only sees the problem id and title, and may only
//! choose from [`PATTERNS`], so the statistics never drift.

use chrono::{DateTime, SecondsFormat, Utc};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};

use super::catalog;
use super::jobs::{self, Mode};
use crate::error::{AppError, AppResult};
use crate::llm::{LlmClient, LlmError, prompt};

pub const CLASSIFY_PROBLEM: &str = "classify_problem";

/// Below this LLM confidence only the primary pattern is kept.
const SECONDARY_MIN_CONFIDENCE: f64 = 0.6;

/// Fixed taxonomy: (pattern, colour group for the galaxy view).
pub const PATTERNS: &[(&str, &str)] = &[
    ("数组与双指针", "线性结构"),
    ("滑动窗口", "线性结构"),
    ("二分查找", "搜索"),
    ("哈希表", "线性结构"),
    ("栈与单调栈", "线性结构"),
    ("堆 / 优先队列", "线性结构"),
    ("链表", "线性结构"),
    ("二叉树", "树"),
    ("二叉搜索树", "树"),
    ("图论（BFS / DFS）", "图"),
    ("并查集", "图"),
    ("拓扑排序", "图"),
    ("最短路", "图"),
    ("回溯", "搜索"),
    ("贪心", "动态规划与贪心"),
    ("动态规划", "动态规划与贪心"),
    ("前缀和与差分", "线性结构"),
    ("位运算", "数学"),
    ("字符串匹配", "字符串"),
    ("前缀树", "字符串"),
    ("区间问题", "线性结构"),
    ("设计题", "设计"),
    ("数学", "数学"),
];

/// LeetCode tag slug → pattern, most specific first. The first match is the
/// primary pattern, the next distinct non-generic match the secondary one.
const TAG_RULES: &[(&str, &str)] = &[
    ("design", "设计题"),
    ("topological-sort", "拓扑排序"),
    ("shortest-path", "最短路"),
    ("trie", "前缀树"),
    ("sliding-window", "滑动窗口"),
    ("monotonic-stack", "栈与单调栈"),
    ("monotonic-queue", "栈与单调栈"),
    ("backtracking", "回溯"),
    ("binary-search-tree", "二叉搜索树"),
    ("greedy", "贪心"),
    ("dynamic-programming", "动态规划"),
    ("binary-search", "二分查找"),
    ("prefix-sum", "前缀和与差分"),
    ("heap", "堆 / 优先队列"),
    ("heap-priority-queue", "堆 / 优先队列"),
    ("priority-queue", "堆 / 优先队列"),
    ("linked-list", "链表"),
    ("binary-tree", "二叉树"),
    ("tree", "二叉树"),
    ("string-matching", "字符串匹配"),
    ("bit-manipulation", "位运算"),
    ("stack", "栈与单调栈"),
    ("graph", "图论（BFS / DFS）"),
    ("bfs", "图论（BFS / DFS）"),
    ("breadth-first-search", "图论（BFS / DFS）"),
    ("dfs", "图论（BFS / DFS）"),
    ("depth-first-search", "图论（BFS / DFS）"),
    ("two-pointers", "数组与双指针"),
    ("hash-table", "哈希表"),
    ("union-find", "并查集"),
    ("math", "数学"),
    ("array", "数组与双指针"),
    ("matrix", "数组与双指针"),
    ("simulation", "数组与双指针"),
];

/// Too broad to be worth a secondary pattern.
const GENERIC_TAGS: &[&str] = &["array", "matrix", "simulation", "math"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Classification {
    pub primary: &'static str,
    pub secondary: Option<&'static str>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Already classified (any source), or the problem no longer exists.
    Skipped,
    Catalog,
    Llm,
}

/// The taxonomy entry with exactly this name.
pub fn canonical(name: &str) -> Option<&'static str> {
    let name = name.trim();
    PATTERNS.iter().find(|(p, _)| *p == name).map(|(p, _)| *p)
}

/// Classify from catalog tags (and the title for interval problems).
pub fn from_tags(tags: &[String], title: &str) -> Option<Classification> {
    let has = |slug: &str| tags.iter().any(|t| t.trim().eq_ignore_ascii_case(slug));
    let mut matched = TAG_RULES.iter().filter(|(slug, _)| has(slug));
    let mut found = match matched.next() {
        Some((_, p)) => Classification {
            primary: p,
            secondary: None,
        },
        None if title.contains("区间") => {
            return Some(Classification {
                primary: "区间问题",
                secondary: None,
            });
        }
        None => return None,
    };
    found.secondary = matched
        .filter(|(slug, p)| !GENERIC_TAGS.contains(slug) && *p != found.primary)
        .map(|(_, p)| *p)
        .next();
    if title.contains("区间") && found.primary != "区间问题" {
        let demoted = found.primary;
        found = Classification {
            primary: "区间问题",
            secondary: (demoted != "数组与双指针")
                .then_some(demoted)
                .or(found.secondary),
        };
    }
    Some(found)
}

/// Validate a model answer against the taxonomy.
fn parse_llm(v: &Value) -> Result<(Classification, f64), LlmError> {
    let primary = v
        .get("primary")
        .and_then(Value::as_str)
        .and_then(canonical)
        .ok_or_else(|| {
            LlmError::BadResponse(format!("unknown primary pattern {}", v["primary"]))
        })?;
    let confidence = v
        .get("confidence")
        .and_then(Value::as_f64)
        .filter(|c| c.is_finite())
        .unwrap_or(0.5)
        .clamp(0.0, 1.0);
    let secondary = v
        .get("secondary")
        .and_then(Value::as_str)
        .and_then(canonical)
        .filter(|s| *s != primary && confidence >= SECONDARY_MIN_CONFIDENCE);
    Ok((Classification { primary, secondary }, confidence))
}

fn save(
    conn: &Connection,
    problem_id: i64,
    c: &Classification,
    source: &str,
    confidence: Option<f64>,
    prompt_version: Option<&str>,
    now: DateTime<Utc>,
) -> AppResult<()> {
    conn.execute(
        "INSERT INTO problem_patterns
           (problem_id, primary_pattern, secondary_pattern, source, confidence, prompt_version, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
         ON CONFLICT(problem_id) DO UPDATE SET
           primary_pattern = excluded.primary_pattern,
           secondary_pattern = excluded.secondary_pattern,
           source = excluded.source,
           confidence = excluded.confidence,
           prompt_version = excluded.prompt_version,
           updated_at = excluded.updated_at
         WHERE problem_patterns.source <> 'manual'",
        params![
            problem_id,
            c.primary,
            c.secondary,
            source,
            confidence,
            prompt_version,
            now.to_rfc3339_opts(SecondsFormat::Secs, true)
        ],
    )?;
    Ok(())
}

/// Classify one problem unless it already has a pattern.
///
/// Errors (including an unavailable LLM or an exhausted quota) leave nothing
/// written, so the job backs off and the daily sweep retries it later.
pub fn classify(
    conn: &Connection,
    problem_id: i64,
    llm: &LlmClient,
    now: DateTime<Utc>,
) -> Result<Outcome, LlmError> {
    let classified: Option<i64> = conn
        .query_row(
            "SELECT 1 FROM problem_patterns WHERE problem_id = ?1",
            [problem_id],
            |r| r.get(0),
        )
        .optional()
        .map_err(AppError::from)?;
    if classified.is_some() {
        return Ok(Outcome::Skipped);
    }
    let row: Option<(String, String, String)> = conn
        .query_row(
            "SELECT frontend_id, title, tags FROM problems WHERE id = ?1",
            [problem_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()
        .map_err(AppError::from)?;
    let Some((frontend_id, title, tags)) = row else {
        return Ok(Outcome::Skipped);
    };
    let mut tags: Vec<String> = serde_json::from_str(&tags).unwrap_or_default();
    if tags.is_empty()
        && let Some(p) = catalog::builtin(&frontend_id)
    {
        tags = p.tags.clone();
    }
    if let Some(c) = from_tags(&tags, &title) {
        save(conn, problem_id, &c, "catalog", None, None, now)?;
        return Ok(Outcome::Catalog);
    }

    let p = prompt::lc_classify();
    let names: Vec<&str> = PATTERNS.iter().map(|(n, _)| *n).collect();
    let joined = names.join("、");
    let user = p.render_user(&[
        ("frontend_id", frontend_id.as_str()),
        ("title", title.as_str()),
        ("patterns", joined.as_str()),
    ]);
    let day = super::today(conn)?;
    let answer = llm.chat_json(conn, &day, &p.system, &user)?;
    let (c, confidence) = parse_llm(&answer)?;
    save(
        conn,
        problem_id,
        &c,
        "llm",
        Some(confidence),
        Some(p.version),
        now,
    )?;
    Ok(Outcome::Llm)
}

/// Job handler for [`CLASSIFY_PROBLEM`].
pub fn run(
    conn: &Connection,
    payload: &Value,
    llm: &LlmClient,
    now: DateTime<Utc>,
) -> Result<(), String> {
    let id = payload
        .get("problemId")
        .and_then(Value::as_i64)
        .ok_or("missing `problemId` in payload")?;
    classify(conn, id, llm, now).map(|_| ()).map_err(|e| {
        if e.is_fallback() {
            format!("deferred: {e}")
        } else {
            e.to_string()
        }
    })
}

/// Queue classification for every practised problem without a pattern yet.
/// Cheap to call after each save; queued jobs are de-duplicated.
pub fn enqueue_missing(conn: &Connection, now: DateTime<Utc>) -> AppResult<usize> {
    let version = prompt::lc_classify().version;
    let ids = conn
        .prepare(
            "SELECT DISTINCT t.problem_id FROM tasks t
             WHERE t.problem_id IS NOT NULL AND t.deleted_at IS NULL
               AND NOT EXISTS (SELECT 1 FROM problem_patterns pp WHERE pp.problem_id = t.problem_id)",
        )?
        .query_map([], |r| r.get::<_, i64>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    let mut queued = 0;
    for id in ids {
        let input = format!("{id}|{version}");
        if jobs::enqueue(
            conn,
            CLASSIFY_PROBLEM,
            &input,
            &json!({ "problemId": id }),
            Mode::Once,
            now,
        )? {
            queued += 1;
        }
    }
    Ok(queued)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::open_in_memory;
    use crate::llm::LlmConfig;
    use chrono::TimeZone;

    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 3, 12, 0, 0).unwrap()
    }

    fn offline() -> LlmClient {
        LlmClient::new(LlmConfig::from_lookup(|_| None))
    }

    fn tags(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    fn problem(conn: &Connection, frontend_id: &str, title: &str, tags: &str) -> i64 {
        conn.query_row(
            "INSERT INTO problems (frontend_id, title, tags, created_at) VALUES (?1, ?2, ?3, 't')
             RETURNING id",
            params![frontend_id, title, tags],
            |r| r.get(0),
        )
        .unwrap()
    }

    fn stored(conn: &Connection, id: i64) -> Option<(String, Option<String>, String)> {
        conn.query_row(
            "SELECT primary_pattern, secondary_pattern, source FROM problem_patterns
             WHERE problem_id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()
        .unwrap()
    }

    #[test]
    fn taxonomy_is_closed() {
        assert_eq!(PATTERNS.len(), 23);
        for (slug, p) in TAG_RULES {
            assert!(canonical(p).is_some(), "{slug} maps to unknown {p}");
        }
    }

    #[test]
    fn maps_catalog_tags_by_priority() {
        let c = |t: &[&str], title: &str| from_tags(&tags(t), title).unwrap();
        assert_eq!(c(&["array", "hash-table"], "两数之和").primary, "哈希表");
        let s = c(
            &["hash-table", "string", "sliding-window"],
            "无重复字符的最长子串",
        );
        assert_eq!((s.primary, s.secondary), ("滑动窗口", Some("哈希表")));
        assert_eq!(
            c(&["design", "hash-table", "linked-list"], "LRU 缓存").primary,
            "设计题"
        );
        assert_eq!(
            c(&["greedy", "array", "dynamic-programming"], "跳跃游戏").primary,
            "贪心"
        );
        assert_eq!(
            c(&["binary-tree", "dfs"], "二叉树的最大深度").primary,
            "二叉树"
        );
        assert_eq!(
            c(&["hash-table", "union-find"], "最长连续序列").primary,
            "哈希表"
        );
        // Generic tags never become the secondary pattern.
        assert_eq!(c(&["two-pointers", "array"], "移动零").secondary, None);
        let merge = c(&["array", "sorting"], "合并区间");
        assert_eq!((merge.primary, merge.secondary), ("区间问题", None));
        assert!(from_tags(&tags(&["sorting", "string"]), "x").is_none());
        assert!(from_tags(&[], "x").is_none());
    }

    #[test]
    fn llm_answers_are_validated() {
        let (c, conf) =
            parse_llm(&json!({"primary": "设计题", "secondary": "哈希表", "confidence": 0.9}))
                .unwrap();
        assert_eq!(
            (c.primary, c.secondary, conf),
            ("设计题", Some("哈希表"), 0.9)
        );
        let (low, _) =
            parse_llm(&json!({"primary": "链表", "secondary": "哈希表", "confidence": 0.3}))
                .unwrap();
        assert_eq!(low.secondary, None);
        let (same, conf) =
            parse_llm(&json!({"primary": "链表", "secondary": "链表", "confidence": 7})).unwrap();
        assert_eq!((same.secondary, conf), (None, 1.0));
        assert!(parse_llm(&json!({"primary": "模拟"})).is_err());
        assert!(parse_llm(&json!({})).is_err());
    }

    #[test]
    fn classifies_from_stored_or_builtin_tags() {
        let conn = open_in_memory().unwrap();
        let llm = offline();
        let own = problem(&conn, "9001", "自定义二分", r#"["binary-search"]"#);
        assert!(matches!(
            classify(&conn, own, &llm, now()).unwrap(),
            Outcome::Catalog
        ));
        assert_eq!(stored(&conn, own).unwrap().0, "二分查找");
        assert_eq!(classify(&conn, own, &llm, now()).unwrap(), Outcome::Skipped);

        // Empty stored tags fall back to the built-in catalog.
        let two_sum = problem(&conn, "1", "两数之和", "[]");
        classify(&conn, two_sum, &llm, now()).unwrap();
        assert_eq!(stored(&conn, two_sum).unwrap().2, "catalog");
    }

    #[test]
    fn unknown_problem_waits_for_llm_and_manual_is_kept() {
        let conn = open_in_memory().unwrap();
        let llm = offline();
        let id = problem(&conn, "99999", "神秘题", "[]");
        let err = classify(&conn, id, &llm, now()).unwrap_err();
        assert!(err.is_fallback());
        assert!(stored(&conn, id).is_none());
        let msg = run(&conn, &json!({"problemId": id}), &llm, now()).unwrap_err();
        assert!(msg.starts_with("deferred"));

        let manual = Classification {
            primary: "数学",
            secondary: None,
        };
        save(&conn, id, &manual, "manual", None, None, now()).unwrap();
        let other = Classification {
            primary: "链表",
            secondary: None,
        };
        save(&conn, id, &other, "catalog", None, None, now()).unwrap();
        assert_eq!(
            stored(&conn, id).unwrap(),
            ("数学".into(), None, "manual".into())
        );
        assert!(run(&conn, &json!({}), &llm, now()).is_err());
    }

    #[test]
    fn enqueues_each_unclassified_practised_problem_once() {
        let mut conn = open_in_memory().unwrap();
        for id in ["1", "1", "206"] {
            super::super::tasks::add(
                &mut conn,
                super::super::tasks::NewTask::lc("2026-12-03", id),
            )
            .unwrap();
        }
        assert_eq!(enqueue_missing(&conn, now()).unwrap(), 2);
        enqueue_missing(&conn, now()).unwrap();
        let jobs: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM jobs WHERE kind = ?1",
                [CLASSIFY_PROBLEM],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(jobs, 2);

        let first: i64 = conn
            .query_row("SELECT id FROM problems WHERE frontend_id = '1'", [], |r| {
                r.get(0)
            })
            .unwrap();
        classify(&conn, first, &offline(), now()).unwrap();
        // Only 206 is left; its queued job is debounced, not duplicated.
        assert_eq!(enqueue_missing(&conn, now()).unwrap(), 1);
    }
}
