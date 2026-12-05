//! Local row <-> sync body (`data` of a `RowBody`). See docs/sync.md「记录标识」.
//!
//! Foreign keys travel as the parent's sync key and are resolved to local
//! integer ids on apply. Callers apply inside one transaction with
//! `sync_local.capture = '0'`, so applied rows are not echoed back.

use rusqlite::{Connection, ErrorCode, OptionalExtension, params};
use serde_json::{Value, json};

use crate::db;
use crate::error::{AppError, AppResult};

/// Separator inside composite sync keys (`char(31)` in SQL).
pub const SEP: char = '\u{1f}';
pub const SYNCED_SETTINGS: &[&str] = &["day_cutoff", "checkin_rule", "half_life_days"];

const TOPIC_KEY: &str = "category || char(31) || subject || char(31) || point";
const NOW: &str = "strftime('%Y-%m-%dT%H:%M:%fZ', 'now')";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Entity {
    Problem,
    Topic,
    Alias,
    Pattern,
    Task,
    Attempt,
    Review,
    List,
    ListItem,
    Setting,
    StudyPack,
    StudyProgress,
    StudyFavorite,
}

impl Entity {
    /// Parent tables first.
    pub const ALL: [Entity; 13] = [
        Self::Problem,
        Self::Topic,
        Self::Alias,
        Self::Pattern,
        Self::Task,
        Self::Attempt,
        Self::Review,
        Self::List,
        Self::ListItem,
        Self::Setting,
        Self::StudyPack,
        Self::StudyProgress,
        Self::StudyFavorite,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Problem => "problem",
            Self::Topic => "topic",
            Self::Alias => "alias",
            Self::Pattern => "pattern",
            Self::Task => "task",
            Self::Attempt => "attempt",
            Self::Review => "review",
            Self::List => "list",
            Self::ListItem => "list_item",
            Self::Setting => "setting",
            Self::StudyPack => "study_pack",
            Self::StudyProgress => "study_progress",
            Self::StudyFavorite => "study_favorite",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|e| e.as_str() == s)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Op {
    Upsert,
    // Tombstones are written by the SQL triggers; kept for symmetry with the schema.
    #[allow(dead_code)]
    Delete,
}

impl Op {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Upsert => "upsert",
            Self::Delete => "delete",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Applied {
    Done,
    /// A referenced parent has not arrived yet; retry after the batch.
    MissingParent(String),
}

fn bad(msg: impl Into<String>) -> AppError {
    AppError::Invalid(msg.into())
}

fn split<const N: usize>(key: &str) -> AppResult<[&str; N]> {
    let parts: Vec<&str> = key.splitn(N, SEP).collect();
    parts
        .try_into()
        .map_err(|_| bad(format!("malformed sync key {key:?}")))
}

fn setting_key(key: &str) -> AppResult<()> {
    if SYNCED_SETTINGS.contains(&key) {
        Ok(())
    } else {
        Err(bad(format!("setting `{key}` is not synced")))
    }
}

fn id_of<P: rusqlite::Params>(c: &Connection, sql: &str, p: P) -> AppResult<Option<i64>> {
    Ok(c.query_row(sql, p, |r| r.get(0)).optional()?)
}

fn problem_id(c: &Connection, fid: &str) -> AppResult<Option<i64>> {
    id_of(c, "SELECT id FROM problems WHERE frontend_id = ?1", [fid])
}

fn topic_id(c: &Connection, key: &str) -> AppResult<Option<i64>> {
    let [cat, sub, pt] = split::<3>(key)?;
    id_of(
        c,
        "SELECT id FROM topics WHERE category = ?1 AND subject = ?2 AND point = ?3",
        [cat, sub, pt],
    )
}

fn task_id(c: &Connection, uid: &str) -> AppResult<Option<i64>> {
    id_of(c, "SELECT id FROM tasks WHERE uid = ?1", [uid])
}

fn list_id(c: &Connection, uid: &str) -> AppResult<Option<i64>> {
    id_of(c, "SELECT id FROM problem_lists WHERE uid = ?1", [uid])
}

/// Record a change in the outbox directly (used where capture is off).
pub fn mark(c: &Connection, entity: Entity, key: &str, op: Op) -> AppResult<()> {
    c.execute(
        "DELETE FROM sync_outbox WHERE entity = ?1 AND key = ?2",
        params![entity.as_str(), key],
    )?;
    c.execute(
        &format!(
            "INSERT INTO sync_outbox (entity, key, op, changed_at) VALUES (?1, ?2, ?3, {NOW})"
        ),
        params![entity.as_str(), key, op.as_str()],
    )?;
    Ok(())
}

/// Queue every existing synced row for upload (first time sync is enabled).
pub fn seed_outbox(c: &Connection) -> AppResult<usize> {
    let sources: [(&str, String, &str); 13] = [
        ("problem", "frontend_id".into(), "problems"),
        ("topic", TOPIC_KEY.into(), "topics"),
        (
            "alias",
            "category || char(31) || alias_key".into(),
            "topic_aliases",
        ),
        (
            "pattern",
            "p.frontend_id".into(),
            "problem_patterns pp JOIN problems p ON p.id = pp.problem_id",
        ),
        ("task", "uid".into(), "tasks WHERE uid IS NOT NULL"),
        ("attempt", "uid".into(), "attempts WHERE uid IS NOT NULL"),
        ("review", "uid".into(), "reviews WHERE uid IS NOT NULL"),
        ("list", "uid".into(), "problem_lists WHERE uid IS NOT NULL"),
        (
            "list_item",
            "l.uid || char(31) || p.frontend_id".into(),
            "problem_list_items i JOIN problem_lists l ON l.id = i.list_id \
             JOIN problems p ON p.id = i.problem_id WHERE l.uid IS NOT NULL",
        ),
        (
            "setting",
            "key".into(),
            "meta WHERE key IN ('day_cutoff', 'checkin_rule', 'half_life_days')",
        ),
        ("study_pack", "id".into(), "study_packs"),
        ("study_progress", "id".into(), "study_progress"),
        ("study_favorite", "id".into(), "study_favorites"),
    ];
    for (entity, expr, from) in sources {
        c.execute(
            &format!(
                "INSERT OR REPLACE INTO sync_outbox (entity, key, op, changed_at)
                 SELECT '{entity}', {expr}, 'upsert', {NOW} FROM {from}"
            ),
            [],
        )?;
    }
    let n: i64 = c.query_row("SELECT count(*) FROM sync_outbox", [], |r| r.get(0))?;
    Ok(n as usize)
}

/// Current content of a synced row; `None` if it does not exist (a tombstone).
pub fn read(c: &Connection, entity: Entity, key: &str) -> AppResult<Option<Value>> {
    let v = match entity {
        Entity::Problem => c
            .query_row(
                "SELECT title, difficulty, tags, url, created_at FROM problems WHERE frontend_id = ?1",
                [key],
                |r| {
                    Ok(json!({
                        "title": r.get::<_, String>(0)?,
                        "difficulty": r.get::<_, Option<String>>(1)?,
                        "tags": r.get::<_, String>(2)?,
                        "url": r.get::<_, Option<String>>(3)?,
                        "created_at": r.get::<_, String>(4)?,
                    }))
                },
            )
            .optional()?,
        Entity::Topic => {
            let [cat, sub, pt] = split::<3>(key)?;
            c.query_row(
                &format!(
                    "SELECT (SELECT {TOPIC_KEY} FROM topics m WHERE m.id = t.merged_into), t.created_at
                     FROM topics t WHERE t.category = ?1 AND t.subject = ?2 AND t.point = ?3"
                ),
                [cat, sub, pt],
                |r| {
                    Ok(json!({
                        "merged_into": r.get::<_, Option<String>>(0)?,
                        "created_at": r.get::<_, String>(1)?,
                    }))
                },
            )
            .optional()?
        }
        Entity::Alias => {
            let [cat, alias] = split::<2>(key)?;
            c.query_row(
                &format!(
                    "SELECT (SELECT {TOPIC_KEY} FROM topics WHERE id = a.topic_id), a.source, a.created_at
                     FROM topic_aliases a WHERE a.category = ?1 AND a.alias_key = ?2"
                ),
                [cat, alias],
                |r| {
                    Ok(json!({
                        "topic": r.get::<_, Option<String>>(0)?,
                        "source": r.get::<_, String>(1)?,
                        "created_at": r.get::<_, String>(2)?,
                    }))
                },
            )
            .optional()?
        }
        Entity::Pattern => c
            .query_row(
                "SELECT pp.primary_pattern, pp.secondary_pattern, pp.source, pp.confidence,
                        pp.prompt_version, pp.updated_at
                 FROM problem_patterns pp JOIN problems p ON p.id = pp.problem_id
                 WHERE p.frontend_id = ?1",
                [key],
                |r| {
                    Ok(json!({
                        "primary_pattern": r.get::<_, String>(0)?,
                        "secondary_pattern": r.get::<_, Option<String>>(1)?,
                        "source": r.get::<_, String>(2)?,
                        "confidence": r.get::<_, Option<f64>>(3)?,
                        "prompt_version": r.get::<_, Option<String>>(4)?,
                        "updated_at": r.get::<_, String>(5)?,
                    }))
                },
            )
            .optional()?,
        Entity::Task => c
            .query_row(
                &format!(
                    "SELECT t.day, t.kind, (SELECT frontend_id FROM problems WHERE id = t.problem_id),
                            (SELECT {TOPIC_KEY} FROM topics WHERE id = t.topic_id), t.raw_text, t.mode,
                            t.status, t.source, t.carried_from, t.sort_order, t.completed_at,
                            t.created_at, t.updated_at, t.deleted_at
                     FROM tasks t WHERE t.uid = ?1"
                ),
                [key],
                |r| {
                    Ok(json!({
                        "day": r.get::<_, String>(0)?,
                        "kind": r.get::<_, String>(1)?,
                        "problem": r.get::<_, Option<String>>(2)?,
                        "topic": r.get::<_, Option<String>>(3)?,
                        "raw_text": r.get::<_, Option<String>>(4)?,
                        "mode": r.get::<_, String>(5)?,
                        "status": r.get::<_, String>(6)?,
                        "source": r.get::<_, String>(7)?,
                        "carried_from": r.get::<_, Option<String>>(8)?,
                        "sort_order": r.get::<_, i64>(9)?,
                        "completed_at": r.get::<_, Option<String>>(10)?,
                        "created_at": r.get::<_, String>(11)?,
                        "updated_at": r.get::<_, String>(12)?,
                        "deleted_at": r.get::<_, Option<String>>(13)?,
                    }))
                },
            )
            .optional()?,
        Entity::Attempt => c
            .query_row(
                "SELECT (SELECT uid FROM tasks WHERE id = a.task_id), a.attempt_no, a.duration_min,
                        a.independent, a.note, a.created_at
                 FROM attempts a WHERE a.uid = ?1",
                [key],
                |r| {
                    Ok(json!({
                        "task": r.get::<_, Option<String>>(0)?,
                        "attempt_no": r.get::<_, i64>(1)?,
                        "duration_min": r.get::<_, Option<i64>>(2)?,
                        "independent": r.get::<_, Option<i64>>(3)?,
                        "note": r.get::<_, String>(4)?,
                        "created_at": r.get::<_, String>(5)?,
                    }))
                },
            )
            .optional()?,
        Entity::Review => c
            .query_row(
                &format!(
                    "SELECT r.kind, (SELECT frontend_id FROM problems WHERE id = r.problem_id),
                            (SELECT {TOPIC_KEY} FROM topics WHERE id = r.topic_id), r.due_day, r.done_at,
                            (SELECT uid FROM tasks WHERE id = r.created_from_task_id)
                     FROM reviews r WHERE r.uid = ?1"
                ),
                [key],
                |r| {
                    Ok(json!({
                        "kind": r.get::<_, String>(0)?,
                        "problem": r.get::<_, Option<String>>(1)?,
                        "topic": r.get::<_, Option<String>>(2)?,
                        "due_day": r.get::<_, String>(3)?,
                        "done_at": r.get::<_, Option<String>>(4)?,
                        "created_from_task": r.get::<_, Option<String>>(5)?,
                    }))
                },
            )
            .optional()?,
        Entity::List => c
            .query_row(
                "SELECT name, description, created_at FROM problem_lists WHERE uid = ?1",
                [key],
                |r| {
                    Ok(json!({
                        "name": r.get::<_, String>(0)?,
                        "description": r.get::<_, String>(1)?,
                        "created_at": r.get::<_, String>(2)?,
                    }))
                },
            )
            .optional()?,
        Entity::ListItem => {
            let [list, fid] = split::<2>(key)?;
            c.query_row(
                "SELECT i.position FROM problem_list_items i
                 JOIN problem_lists l ON l.id = i.list_id JOIN problems p ON p.id = i.problem_id
                 WHERE l.uid = ?1 AND p.frontend_id = ?2",
                [list, fid],
                |r| Ok(json!({"list": list, "problem": fid, "position": r.get::<_, i64>(0)?})),
            )
            .optional()?
        }
        Entity::StudyFavorite => crate::services::study::read_favorite(c, key)?,
        Entity::StudyPack | Entity::StudyProgress => crate::services::study::read_sync(c, entity == Entity::StudyPack, key)?,
        Entity::Setting => {
            setting_key(key)?;
            db::get_meta(c, key)?.map(|v| json!({ "value": v }))
        }
    };
    Ok(v)
}

/// Apply a remote row: upsert by sync key, or delete for a tombstone.
pub fn apply(
    c: &Connection,
    entity: Entity,
    key: &str,
    deleted: bool,
    data: &Value,
) -> AppResult<Applied> {
    if deleted {
        delete(c, entity, key)?;
        return Ok(Applied::Done);
    }
    if !data.is_object() {
        return Err(bad("row data must be an object"));
    }
    upsert(c, entity, key, &D(data))
}

/// Field access with type checks; JSON null and a missing field both mean `None`.
struct D<'a>(&'a Value);

impl D<'_> {
    fn get(&self, k: &str) -> Option<&Value> {
        self.0.get(k).filter(|v| !v.is_null())
    }

    fn opt_str(&self, k: &str) -> AppResult<Option<String>> {
        self.get(k)
            .map(|v| {
                v.as_str()
                    .map(str::to_owned)
                    .ok_or_else(|| bad(format!("`{k}` must be a string")))
            })
            .transpose()
    }

    fn str(&self, k: &str) -> AppResult<String> {
        self.opt_str(k)?
            .ok_or_else(|| bad(format!("`{k}` is required")))
    }

    fn opt_i64(&self, k: &str) -> AppResult<Option<i64>> {
        self.get(k)
            .map(|v| {
                v.as_i64()
                    .ok_or_else(|| bad(format!("`{k}` must be an integer")))
            })
            .transpose()
    }

    fn i64(&self, k: &str) -> AppResult<i64> {
        self.opt_i64(k)?
            .ok_or_else(|| bad(format!("`{k}` is required")))
    }

    fn opt_f64(&self, k: &str) -> AppResult<Option<f64>> {
        self.get(k)
            .map(|v| {
                v.as_f64()
                    .ok_or_else(|| bad(format!("`{k}` must be a number")))
            })
            .transpose()
    }
}

/// Resolve a parent id or report the parent as missing.
macro_rules! need {
    ($found:expr, $what:expr) => {
        match $found {
            Some(id) => id,
            None => return Ok(Applied::MissingParent($what)),
        }
    };
}

fn opt_problem(c: &Connection, d: &D, k: &str) -> AppResult<Result<Option<i64>, String>> {
    Ok(match d.opt_str(k)? {
        None => Ok(None),
        Some(fid) => problem_id(c, &fid)?
            .map(Some)
            .ok_or(format!("problem {fid}")),
    })
}

fn opt_topic(c: &Connection, d: &D, k: &str) -> AppResult<Result<Option<i64>, String>> {
    Ok(match d.opt_str(k)? {
        None => Ok(None),
        Some(t) => topic_id(c, &t)?.map(Some).ok_or(format!("topic {t}")),
    })
}

fn opt_task(c: &Connection, d: &D, k: &str) -> AppResult<Result<Option<i64>, String>> {
    Ok(match d.opt_str(k)? {
        None => Ok(None),
        Some(u) => task_id(c, &u)?.map(Some).ok_or(format!("task {u}")),
    })
}

macro_rules! resolved {
    ($r:expr) => {
        match $r? {
            Ok(id) => id,
            Err(missing) => return Ok(Applied::MissingParent(missing)),
        }
    };
}

/// Name for the losing one of two same-named lists: deterministic on every device.
fn suffixed(name: &str, uid: &str) -> String {
    format!("{name} · {}", &uid[uid.len().saturating_sub(4)..])
}

fn upsert(c: &Connection, entity: Entity, key: &str, d: &D) -> AppResult<Applied> {
    match entity {
        Entity::Problem => {
            c.execute(
                "INSERT INTO problems (frontend_id, title, difficulty, tags, url, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                 ON CONFLICT(frontend_id) DO UPDATE SET title = excluded.title,
                   difficulty = excluded.difficulty, tags = excluded.tags, url = excluded.url",
                params![
                    key,
                    d.str("title")?,
                    d.opt_str("difficulty")?,
                    d.str("tags")?,
                    d.opt_str("url")?,
                    d.str("created_at")?
                ],
            )?;
        }
        Entity::Topic => {
            let [cat, sub, pt] = split::<3>(key)?;
            let merged = resolved!(opt_topic(c, d, "merged_into"));
            c.execute(
                "INSERT INTO topics (category, subject, point, merged_into, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(category, subject, point) DO UPDATE SET merged_into = excluded.merged_into",
                params![cat, sub, pt, merged, d.str("created_at")?],
            )?;
        }
        Entity::Alias => {
            let [cat, alias] = split::<2>(key)?;
            let topic = d.str("topic")?;
            let topic_id = need!(topic_id(c, &topic)?, format!("topic {topic}"));
            c.execute(
                "INSERT INTO topic_aliases (category, alias_key, topic_id, source, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(category, alias_key) DO UPDATE SET topic_id = excluded.topic_id,
                   source = excluded.source",
                params![cat, alias, topic_id, d.str("source")?, d.str("created_at")?],
            )?;
        }
        Entity::Pattern => {
            let pid = need!(problem_id(c, key)?, format!("problem {key}"));
            c.execute(
                "INSERT INTO problem_patterns (problem_id, primary_pattern, secondary_pattern, source,
                                               confidence, prompt_version, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                 ON CONFLICT(problem_id) DO UPDATE SET primary_pattern = excluded.primary_pattern,
                   secondary_pattern = excluded.secondary_pattern, source = excluded.source,
                   confidence = excluded.confidence, prompt_version = excluded.prompt_version,
                   updated_at = excluded.updated_at",
                params![
                    pid,
                    d.str("primary_pattern")?,
                    d.opt_str("secondary_pattern")?,
                    d.str("source")?,
                    d.opt_f64("confidence")?,
                    d.opt_str("prompt_version")?,
                    d.str("updated_at")?
                ],
            )?;
        }
        Entity::Task => {
            let problem = resolved!(opt_problem(c, d, "problem"));
            let topic = resolved!(opt_topic(c, d, "topic"));
            c.execute(
                "INSERT INTO tasks (uid, day, kind, problem_id, topic_id, raw_text, mode, status, source,
                                    carried_from, sort_order, completed_at, created_at, updated_at, deleted_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)
                 ON CONFLICT(uid) DO UPDATE SET day = excluded.day, kind = excluded.kind,
                   problem_id = excluded.problem_id, topic_id = excluded.topic_id,
                   raw_text = excluded.raw_text, mode = excluded.mode, status = excluded.status,
                   source = excluded.source, carried_from = excluded.carried_from,
                   sort_order = excluded.sort_order, completed_at = excluded.completed_at,
                   updated_at = excluded.updated_at, deleted_at = excluded.deleted_at",
                params![
                    key,
                    d.str("day")?,
                    d.str("kind")?,
                    problem,
                    topic,
                    d.opt_str("raw_text")?,
                    d.str("mode")?,
                    d.str("status")?,
                    d.str("source")?,
                    d.opt_str("carried_from")?,
                    d.i64("sort_order")?,
                    d.opt_str("completed_at")?,
                    d.str("created_at")?,
                    d.str("updated_at")?,
                    d.opt_str("deleted_at")?
                ],
            )?;
        }
        Entity::Attempt => {
            let task = d.str("task")?;
            let tid = need!(task_id(c, &task)?, format!("task {task}"));
            c.execute(
                "INSERT INTO attempts (uid, task_id, attempt_no, duration_min, independent, note, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                 ON CONFLICT(uid) DO UPDATE SET task_id = excluded.task_id,
                   attempt_no = excluded.attempt_no, duration_min = excluded.duration_min,
                   independent = excluded.independent, note = excluded.note",
                params![
                    key,
                    tid,
                    d.i64("attempt_no")?,
                    d.opt_i64("duration_min")?,
                    d.opt_i64("independent")?,
                    d.str("note")?,
                    d.str("created_at")?
                ],
            )?;
        }
        Entity::Review => {
            let problem = resolved!(opt_problem(c, d, "problem"));
            let topic = resolved!(opt_topic(c, d, "topic"));
            let from_task = resolved!(opt_task(c, d, "created_from_task"));
            c.execute(
                "INSERT INTO reviews (uid, kind, problem_id, topic_id, due_day, done_at, created_from_task_id)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                 ON CONFLICT(uid) DO UPDATE SET kind = excluded.kind, problem_id = excluded.problem_id,
                   topic_id = excluded.topic_id, due_day = excluded.due_day, done_at = excluded.done_at,
                   created_from_task_id = excluded.created_from_task_id",
                params![
                    key,
                    d.str("kind")?,
                    problem,
                    topic,
                    d.str("due_day")?,
                    d.opt_str("done_at")?,
                    from_task
                ],
            )?;
        }
        Entity::List => {
            let name = d.str("name")?;
            // `name` is UNIQUE, but each device creates its own lists (and the
            // builtin one): the smaller uid keeps the name, the other is suffixed.
            let rival: Option<(i64, String)> = c
                .query_row(
                    "SELECT id, uid FROM problem_lists WHERE name = ?1 AND uid IS NOT ?2",
                    params![name, key],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            let name = match rival {
                None => name,
                Some((_, ref other)) if other.as_str() < key => suffixed(&name, key),
                Some((other_id, other)) => {
                    c.execute(
                        "UPDATE problem_lists SET name = ?1 WHERE id = ?2",
                        params![suffixed(&name, &other), other_id],
                    )?;
                    mark(c, Entity::List, &other, Op::Upsert)?;
                    name
                }
            };
            c.execute(
                "INSERT INTO problem_lists (uid, name, description, created_at) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(uid) DO UPDATE SET name = excluded.name, description = excluded.description",
                params![key, name, d.str("description")?, d.str("created_at")?],
            )?;
        }
        Entity::ListItem => {
            let [list, fid] = split::<2>(key)?;
            let lid = need!(list_id(c, list)?, format!("list {list}"));
            let pid = need!(problem_id(c, fid)?, format!("problem {fid}"));
            c.execute(
                "INSERT INTO problem_list_items (list_id, problem_id, position) VALUES (?1, ?2, ?3)
                 ON CONFLICT(list_id, problem_id) DO UPDATE SET position = excluded.position",
                params![lid, pid, d.i64("position")?],
            )?;
        }
        Entity::StudyFavorite => {
            crate::services::study::apply_favorite(c, key, d.0)?;
        }
        Entity::StudyPack | Entity::StudyProgress => {
            crate::services::study::apply_sync(c, entity == Entity::StudyPack, key, d.0)?;
        }
        Entity::Setting => {
            setting_key(key)?;
            db::set_meta(c, key, &d.str("value")?)?;
        }
    }
    Ok(Applied::Done)
}

/// A row that is still referenced locally (e.g. a problem used by a task) is kept.
fn delete_lenient<P: rusqlite::Params>(c: &Connection, sql: &str, p: P) -> AppResult<()> {
    match c.execute(sql, p) {
        Ok(_) => Ok(()),
        Err(rusqlite::Error::SqliteFailure(e, _)) if e.code == ErrorCode::ConstraintViolation => {
            Ok(())
        }
        Err(e) => Err(e.into()),
    }
}

fn delete(c: &Connection, entity: Entity, key: &str) -> AppResult<()> {
    match entity {
        Entity::Problem => {
            delete_lenient(c, "DELETE FROM problems WHERE frontend_id = ?1", [key])?;
        }
        Entity::Topic => {
            let [cat, sub, pt] = split::<3>(key)?;
            delete_lenient(
                c,
                "DELETE FROM topics WHERE category = ?1 AND subject = ?2 AND point = ?3",
                [cat, sub, pt],
            )?;
        }
        Entity::Alias => {
            let [cat, alias] = split::<2>(key)?;
            c.execute(
                "DELETE FROM topic_aliases WHERE category = ?1 AND alias_key = ?2",
                [cat, alias],
            )?;
        }
        Entity::Pattern => {
            c.execute(
                "DELETE FROM problem_patterns
                 WHERE problem_id = (SELECT id FROM problems WHERE frontend_id = ?1)",
                [key],
            )?;
        }
        Entity::Task => {
            if let Some(id) = task_id(c, key)? {
                c.execute(
                    "UPDATE reviews SET created_from_task_id = NULL WHERE created_from_task_id = ?1",
                    [id],
                )?;
                c.execute("DELETE FROM normalize_log WHERE task_id = ?1", [id])?;
                delete_lenient(c, "DELETE FROM tasks WHERE id = ?1", [id])?;
            }
        }
        Entity::Attempt => {
            c.execute("DELETE FROM attempts WHERE uid = ?1", [key])?;
        }
        Entity::Review => {
            c.execute("DELETE FROM reviews WHERE uid = ?1", [key])?;
        }
        Entity::List => {
            c.execute("DELETE FROM problem_lists WHERE uid = ?1", [key])?;
        }
        Entity::ListItem => {
            let [list, fid] = split::<2>(key)?;
            c.execute(
                "DELETE FROM problem_list_items
                 WHERE list_id = (SELECT id FROM problem_lists WHERE uid = ?1)
                   AND problem_id = (SELECT id FROM problems WHERE frontend_id = ?2)",
                [list, fid],
            )?;
        }
        Entity::StudyFavorite => {
            c.execute("DELETE FROM study_favorites WHERE id=?1", [key])?;
        }
        Entity::StudyPack | Entity::StudyProgress => {
            let table = if entity == Entity::StudyPack {
                "study_packs"
            } else {
                "study_progress"
            };
            c.execute(&format!("DELETE FROM {table} WHERE id = ?1"), [key])?;
        }
        Entity::Setting => {
            setting_key(key)?;
            c.execute("DELETE FROM meta WHERE key = ?1", [key])?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;
    use crate::db::open_in_memory;
    use crate::services::tasks::{NewTask, Status, add, set_status};
    use crate::services::{lists, reviews};

    const T: &str = "2026-12-04T00:00:00Z";

    fn outbox(c: &Connection) -> Vec<(Entity, String)> {
        let mut st = c.prepare("SELECT entity, key FROM sync_outbox").unwrap();
        let mut v: Vec<(Entity, String)> = st
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
            .unwrap()
            .map(|r| {
                let (e, k) = r.unwrap();
                (Entity::parse(&e).unwrap(), k)
            })
            .collect();
        v.sort_by_key(|(e, k)| (Entity::ALL.iter().position(|x| x == e), k.clone()));
        v
    }

    /// Apply rows parent-first, retrying those whose parents arrive later.
    fn replicate(from: &Connection, to: &Connection, rows: &[(Entity, String)]) {
        let mut pending: Vec<&(Entity, String)> = rows.iter().collect();
        while !pending.is_empty() {
            let before = pending.len();
            pending.retain(|(e, k)| {
                let data = read(from, *e, k).unwrap().expect("row exists");
                apply(to, *e, k, false, &data).unwrap() != Applied::Done
            });
            assert!(pending.len() < before, "stuck on {pending:?}");
        }
    }

    fn sample() -> Connection {
        let mut a = open_in_memory().unwrap();
        lists::ensure_builtin(&mut a).unwrap();
        let t = add(&mut a, NewTask::lc("2026-11-01", "206")).unwrap();
        set_status(&a, t.id, Status::Done).unwrap();
        reviews::schedule(&mut a, t.id, "2026-11-04").unwrap();
        a.execute_batch(&format!(
            "INSERT INTO topics (category, subject, point, created_at)
               VALUES ('java', '集合', 'hashmap', '{T}'), ('java', '集合', 'HashMap', '{T}');
             UPDATE topics SET merged_into = (SELECT id FROM topics WHERE point = 'hashmap')
               WHERE point = 'HashMap';
             INSERT INTO topic_aliases (category, alias_key, topic_id, source, created_at)
               SELECT 'java', 'hm', id, 'manual', '{T}' FROM topics WHERE point = 'hashmap';
             INSERT OR REPLACE INTO problem_patterns (problem_id, primary_pattern, source, confidence, updated_at)
               SELECT id, 'linked_list', 'llm', 0.9, '{T}' FROM problems WHERE frontend_id = '206';
             INSERT INTO tasks (day, kind, topic_id, raw_text, created_at, updated_at)
               SELECT '2026-11-01', 'bagu', id, 'HashMap 扩容', '{T}', '{T}' FROM topics WHERE point = 'hashmap';
             INSERT INTO attempts (task_id, duration_min, independent, note, created_at)
               VALUES ({}, 25, 1, '双指针', '{T}');",
            t.id
        ))
        .unwrap();
        db::set_meta(&a, "day_cutoff", "05:00").unwrap();
        crate::services::study::ensure_builtin(&a).unwrap();
        crate::services::study::grade(
            &mut a,
            "backend-core-v1/java-equals",
            crate::services::study::Rating::Good,
            None,
        )
        .unwrap();
        crate::services::study::set_favorite(&a, "backend-core-v1/java-equals", true).unwrap();
        a
    }

    #[test]
    fn every_entity_round_trips_through_sync_keys() {
        let a = sample();
        let n = seed_outbox(&a).unwrap();
        let rows = outbox(&a);
        assert_eq!(n, rows.len());
        let kinds: HashSet<Entity> = rows.iter().map(|r| r.0).collect();
        assert_eq!(kinds.len(), Entity::ALL.len(), "{kinds:?}");

        let b = open_in_memory().unwrap();
        replicate(&a, &b, &rows);
        for (e, k) in &rows {
            assert_eq!(
                read(&b, *e, k).unwrap(),
                read(&a, *e, k).unwrap(),
                "{e:?} {k}"
            );
        }
        assert!(outbox(&b).is_empty(), "applied rows are not echoed");
    }

    #[test]
    fn missing_parents_wait_and_deletes_respect_references() {
        let a = sample();
        seed_outbox(&a).unwrap();
        let rows = outbox(&a);
        let b = open_in_memory().unwrap();

        let (e, k) = rows.iter().find(|r| r.0 == Entity::Attempt).unwrap();
        let data = read(&a, *e, k).unwrap().unwrap();
        let early = apply(&b, *e, k, false, &data).unwrap();
        assert!(
            matches!(&early, Applied::MissingParent(p) if p.starts_with("task ")),
            "{early:?}"
        );

        replicate(&a, &b, &rows);
        let task = data["task"].as_str().unwrap().to_owned();
        assert_eq!(
            apply(&b, Entity::Task, &task, true, &Value::Null).unwrap(),
            Applied::Done
        );
        assert!(read(&b, Entity::Task, &task).unwrap().is_none());
        assert!(read(&b, *e, k).unwrap().is_none(), "attempts cascade");

        assert_eq!(
            apply(&b, Entity::Problem, "206", true, &Value::Null).unwrap(),
            Applied::Done
        );
        assert!(
            read(&b, Entity::Problem, "206").unwrap().is_some(),
            "still referenced by its review"
        );
    }

    #[test]
    fn same_named_lists_converge_on_both_devices() {
        let a = open_in_memory().unwrap();
        let b = open_in_memory().unwrap();
        for c in [&a, &b] {
            c.execute(
                "INSERT INTO problem_lists (name, created_at) VALUES ('Hot', ?1)",
                [T],
            )
            .unwrap();
        }
        let uid = |c: &Connection| -> String {
            c.query_row("SELECT uid FROM problem_lists", [], |r| r.get(0))
                .unwrap()
        };
        let (ua, ub) = (uid(&a), uid(&b));
        let da = read(&a, Entity::List, &ua).unwrap().unwrap();
        let db_ = read(&b, Entity::List, &ub).unwrap().unwrap();
        capture_off_apply(&a, &ub, &db_);
        capture_off_apply(&b, &ua, &da);

        let names = |c: &Connection| -> Vec<(String, String)> {
            let mut st = c
                .prepare("SELECT uid, name FROM problem_lists ORDER BY uid")
                .unwrap();
            st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
                .unwrap()
                .collect::<Result<_, _>>()
                .unwrap()
        };
        let (small, big) = if ua < ub { (&ua, &ub) } else { (&ub, &ua) };
        assert_eq!(names(&a), names(&b));
        assert_eq!(names(&a)[0], (small.clone(), "Hot".to_string()));
        assert_eq!(names(&a)[1], (big.clone(), suffixed("Hot", big)));

        let (loser, winner) = if big == &ua { (&a, &b) } else { (&b, &a) };
        assert_eq!(
            outbox(loser),
            vec![(Entity::List, big.clone())],
            "rename is pushed"
        );
        assert!(outbox(winner).is_empty());
    }

    fn capture_off_apply(c: &Connection, key: &str, data: &Value) {
        assert_eq!(
            apply(c, Entity::List, key, false, data).unwrap(),
            Applied::Done
        );
    }

    #[test]
    fn only_user_settings_sync_and_bad_data_is_rejected() {
        let c = open_in_memory().unwrap();
        assert!(read(&c, Entity::Setting, "schema_version").is_err());
        assert!(
            apply(
                &c,
                Entity::Setting,
                "schema_version",
                false,
                &json!({"value": "9"})
            )
            .is_err()
        );
        apply(
            &c,
            Entity::Setting,
            "half_life_days",
            false,
            &json!({"value": "21"}),
        )
        .unwrap();
        assert_eq!(
            db::get_meta(&c, "half_life_days").unwrap().as_deref(),
            Some("21")
        );

        assert!(apply(&c, Entity::Problem, "1", false, &json!({"title": 3})).is_err());
        assert!(apply(&c, Entity::Problem, "1", false, &json!([1])).is_err());
        assert!(read(&c, Entity::Topic, "no-separator").is_err());
        assert_eq!(Entity::parse("list_item"), Some(Entity::ListItem));
        assert_eq!(Entity::parse("nope"), None);
    }
}
