//! Problem catalog: problems the user has entered, backed by a built-in
//! offline list (LeetCode Hot 100). User data wins on conflicts.

use std::sync::LazyLock;

use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};

use crate::error::AppResult;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogProblem {
    pub frontend_id: String,
    pub title: String,
    pub difficulty: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
}

static BUILTIN: LazyLock<Vec<CatalogProblem>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../resources/catalog/hot100.json"))
        .expect("built-in catalog is valid JSON")
});

const SELECT: &str = "SELECT frontend_id, title, difficulty, tags FROM problems";

fn to_problem(r: &Row) -> rusqlite::Result<CatalogProblem> {
    let tags: String = r.get(3)?;
    Ok(CatalogProblem {
        frontend_id: r.get(0)?,
        title: r.get(1)?,
        difficulty: r.get(2)?,
        tags: serde_json::from_str(&tags).unwrap_or_default(),
    })
}

/// The whole built-in list, in its original order.
pub fn builtin_all() -> &'static [CatalogProblem] {
    &BUILTIN
}

/// Entry of the built-in list only.
pub fn builtin(frontend_id: &str) -> Option<&'static CatalogProblem> {
    let id = frontend_id.trim();
    BUILTIN
        .iter()
        .find(|p| p.frontend_id.eq_ignore_ascii_case(id))
}

pub fn lookup(conn: &Connection, frontend_id: &str) -> AppResult<Option<CatalogProblem>> {
    let id = frontend_id.trim();
    let user = conn
        .query_row(
            &format!("{SELECT} WHERE frontend_id = ?1 COLLATE NOCASE"),
            [id],
            to_problem,
        )
        .optional()?;
    Ok(user.or_else(|| builtin(id).cloned()))
}

/// Prefix match on the problem id, substring match on the title.
pub fn search(conn: &Connection, query: &str, limit: usize) -> AppResult<Vec<CatalogProblem>> {
    let q = query.trim();
    if q.is_empty() {
        return Ok(Vec::new());
    }
    let mut stmt = conn.prepare(&format!(
        "{SELECT} WHERE frontend_id LIKE ?1 || '%' OR title LIKE '%' || ?1 || '%'
         ORDER BY length(frontend_id), frontend_id LIMIT ?2"
    ))?;
    let mut found: Vec<CatalogProblem> = stmt
        .query_map(params![q, limit as i64], to_problem)?
        .collect::<Result<_, _>>()?;

    let lower = q.to_lowercase();
    let extra = BUILTIN
        .iter()
        .filter(|p| p.frontend_id.starts_with(q) || p.title.to_lowercase().contains(&lower));
    for p in extra {
        if found.len() >= limit {
            break;
        }
        if !found.iter().any(|f| f.frontend_id == p.frontend_id) {
            found.push(p.clone());
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::open_in_memory;

    #[test]
    fn falls_back_to_builtin_and_prefers_user_data() {
        let conn = open_in_memory().unwrap();
        assert_eq!(lookup(&conn, "206").unwrap().unwrap().title, "反转链表");
        assert!(lookup(&conn, "99999").unwrap().is_none());

        conn.execute(
            "INSERT INTO problems (frontend_id, title, created_at) VALUES ('206', '反转链表（自定义）', 't')",
            [],
        )
        .unwrap();
        assert_eq!(
            lookup(&conn, "206").unwrap().unwrap().title,
            "反转链表（自定义）"
        );

        let hits = search(&conn, "链表", 50).unwrap();
        assert_eq!(hits.iter().filter(|p| p.frontend_id == "206").count(), 1);
    }
}
