//! Interview-prep topic normalization (`normalize_topic`).
//!
//! Pipeline, cheapest first, stopping at the first hit:
//! local cleaning + dictionary → alias → exact topic → n-gram candidates
//! (≥ 0.85 forces reuse) → LLM decision checked by guardrails.
//!
//! The result only re-points the task to a canonical topic; the user's
//! text stays in `tasks.raw_text` and the original topic row is kept, so
//! every decision in `normalize_log` can be undone. Existing topics are
//! never renamed.

use std::collections::HashMap;
use std::path::Path;
use std::sync::OnceLock;

use chrono::{DateTime, SecondsFormat, Utc};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Value, json};

use super::jobs::{self, Mode};
use crate::error::AppResult;
use crate::llm::{LlmClient, LlmError, prompt};

pub const NORMALIZE_TOPIC: &str = "normalize_topic";
/// Optional user additions in `app_config_dir`, same format as the built-in file.
pub const USER_DICTIONARY_FILE: &str = "bagu-dictionary.json";
const BUILTIN_DICTIONARY: &str = include_str!("../../../resources/bagu/dictionary.json");

const MAX_NAME_CHARS: usize = 24;
const FORCE_REUSE_SIMILARITY: f64 = 0.85;
const MIN_CONFIDENCE: f64 = 0.6;
const MAX_CANDIDATES: usize = 10;
/// Share of the input's Chinese bigrams a model-proposed name must keep.
const MIN_CJK_OVERLAP: f64 = 1.0 / 3.0;
const TRAILING_PUNCT: &[char] = &[
    '。', '，', ',', '.', '!', '！', '?', '？', ';', '；', ':', '：', '、', '~', '～',
];
const COLLOQUIAL_TAILS: &[&str] = &[
    "相关知识",
    "相关问题",
    "的问题",
    "相关",
    "是什么",
    "是啥",
    "有哪些",
];
/// Question words ignored when checking that a model-proposed name kept the
/// meaning of the input.
const FILLER_WORDS: &[&str] = &[
    "是怎么",
    "怎么",
    "为什么",
    "为啥",
    "如何",
    "是什么",
    "是啥",
    "有哪些",
    "的",
];
/// Separators that make a topic name an enumeration of several points.
const LIST_SEPARATORS: &[char] = &['、', '/', '与', '和', '及', ',', '，'];

// ---------- Dictionary ----------

#[derive(Debug, Default, Deserialize)]
pub struct Dictionary {
    #[serde(default)]
    pub terms: Vec<String>,
    #[serde(default)]
    pub categories: Vec<CategoryEntry>,
}

#[derive(Debug, Default, Deserialize)]
pub struct CategoryEntry {
    pub name: String,
    #[serde(default)]
    pub aliases: Vec<String>,
    #[serde(default)]
    pub subjects: Vec<SubjectEntry>,
}

#[derive(Debug, Default, Deserialize)]
pub struct SubjectEntry {
    pub name: String,
    #[serde(default)]
    pub aliases: Vec<String>,
}

pub fn builtin_dictionary() -> Dictionary {
    serde_json::from_str(BUILTIN_DICTIONARY).expect("resources/bagu/dictionary.json is valid")
}

/// Lookup tables built from one or more dictionaries; later ones win.
#[derive(Debug, Default)]
pub struct Lexicon {
    /// lowercase → canonical spelling
    terms: HashMap<String, String>,
    /// compact key → category name
    categories: HashMap<String, String>,
    /// (category, compact key) → canonical subject
    subjects: HashMap<(String, String), String>,
}

static LEXICON: OnceLock<Lexicon> = OnceLock::new();

fn load_lexicon(config_dir: Option<&Path>) -> Lexicon {
    let mut dicts = vec![builtin_dictionary()];
    if let Some(dir) = config_dir {
        let path = dir.join(USER_DICTIONARY_FILE);
        match std::fs::read_to_string(&path) {
            Ok(text) => match serde_json::from_str(&text) {
                Ok(d) => dicts.push(d),
                Err(e) => eprintln!("grindlog: ignoring {}: {e}", path.display()),
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => eprintln!("grindlog: cannot read {}: {e}", path.display()),
        }
    }
    Lexicon::from_dictionaries(&dicts)
}

/// Load the built-in dictionary plus the user's additions. First call wins.
pub fn install(config_dir: Option<&Path>) {
    let _ = LEXICON.set(load_lexicon(config_dir));
}

pub fn lexicon() -> &'static Lexicon {
    LEXICON.get_or_init(|| load_lexicon(None))
}

// ---------- Text helpers ----------

fn halfwidth(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '\u{3000}' => ' ',
            '\u{FF01}'..='\u{FF5E}' => char::from_u32(c as u32 - 0xFEE0).unwrap_or(c),
            _ => c,
        })
        .collect()
}

fn is_cjk(c: char) -> bool {
    matches!(c, '\u{3400}'..='\u{4DBF}' | '\u{4E00}'..='\u{9FFF}' | '\u{F900}'..='\u{FAFF}')
}

fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '+' | '#')
}

fn collapse(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Comparison key: lowercase, letters and digits only (keeps `+ # _`).
pub fn compact(s: &str) -> String {
    halfwidth(s)
        .chars()
        .filter(|c| c.is_alphanumeric() || matches!(c, '+' | '#' | '_'))
        .flat_map(char::to_lowercase)
        .collect()
}

/// Space between Chinese and Latin runs: `hashmap扩容` → `hashmap 扩容`.
fn space_scripts(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    let mut prev: Option<char> = None;
    for c in s.chars() {
        if let Some(p) = prev
            && ((is_cjk(p) && is_word(c)) || (is_word(p) && is_cjk(c)))
        {
            out.push(' ');
        }
        out.push(c);
        prev = Some(c);
    }
    out
}

fn display(subject: &str, point: &str) -> String {
    if point.is_empty() {
        subject.to_string()
    } else {
        format!("{subject} {point}")
    }
}

fn bigrams(s: &str) -> HashMap<(char, char), u32> {
    let cs: Vec<char> = s.chars().collect();
    let mut m = HashMap::new();
    if cs.len() == 1 {
        m.insert((cs[0], '\0'), 1);
    }
    for w in cs.windows(2) {
        *m.entry((w[0], w[1])).or_insert(0) += 1;
    }
    m
}

/// Dice coefficient over character bigrams of the compact keys.
pub fn similarity(a: &str, b: &str) -> f64 {
    let (a, b) = (compact(a), compact(b));
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    if a == b {
        return 1.0;
    }
    let (ga, gb) = (bigrams(&a), bigrams(&b));
    let inter: u32 = ga
        .iter()
        .map(|(k, n)| (*n).min(gb.get(k).copied().unwrap_or(0)))
        .sum();
    let total: u32 = ga.values().sum::<u32>() + gb.values().sum::<u32>();
    2.0 * f64::from(inter) / f64::from(total)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Local {
    pub category: String,
    pub subject: String,
    pub point: String,
}

impl Lexicon {
    pub fn from_dictionaries(dicts: &[Dictionary]) -> Self {
        let mut lex = Self::default();
        for d in dicts {
            for t in &d.terms {
                let t = t.trim();
                if !t.is_empty() {
                    lex.terms.insert(t.to_lowercase(), t.to_string());
                }
            }
            for c in &d.categories {
                let name = c.name.trim();
                if name.is_empty() {
                    continue;
                }
                for a in std::iter::once(name).chain(c.aliases.iter().map(String::as_str)) {
                    lex.categories.insert(compact(a), name.to_string());
                }
                for s in &c.subjects {
                    let subject = s.name.trim();
                    if subject.is_empty() {
                        continue;
                    }
                    for a in std::iter::once(subject).chain(s.aliases.iter().map(String::as_str)) {
                        lex.subjects
                            .insert((name.to_string(), compact(a)), subject.to_string());
                    }
                }
            }
        }
        lex
    }

    fn case_terms(&self, s: &str) -> String {
        let mut out = String::with_capacity(s.len());
        let mut word = String::new();
        for c in s.chars().chain(std::iter::once('\0')) {
            if is_word(c) {
                word.push(c);
                continue;
            }
            if !word.is_empty() {
                match self.terms.get(&word.to_lowercase()) {
                    Some(t) => out.push_str(t),
                    None => out.push_str(&word),
                }
                word.clear();
            }
            if c != '\0' {
                out.push(c);
            }
        }
        out
    }

    /// Local cleaning: half-width, spacing, trailing punctuation and
    /// colloquial tails, canonical casing of known terms.
    pub fn clean(&self, raw: &str) -> String {
        let mut s = collapse(&halfwidth(raw));
        loop {
            let before = s.len();
            s = s.trim_end_matches(TRAILING_PUNCT).trim_end().to_string();
            for tail in COLLOQUIAL_TAILS {
                if let Some(rest) = s.strip_suffix(tail)
                    && !rest.trim().is_empty()
                {
                    s = rest.trim_end().to_string();
                }
            }
            if s.len() == before {
                break;
            }
        }
        collapse(&self.case_terms(&space_scripts(&s)))
    }

    pub fn category(&self, raw: &str) -> String {
        let cleaned = self.clean(raw);
        self.categories
            .get(&compact(&cleaned))
            .cloned()
            .unwrap_or(cleaned)
    }

    fn subject_alias(&self, category: &str, text: &str) -> Option<&str> {
        self.subjects
            .get(&(category.to_string(), compact(text)))
            .map(String::as_str)
    }

    /// The topic after local rules only.
    pub fn local(&self, category: &str, subject: &str, point: &str) -> Local {
        let category = self.category(category);
        let subject = self.clean(subject);
        let point = self.clean(point);
        if let Some(s) = self.subject_alias(&category, &display(&subject, &point)) {
            return Local {
                subject: s.to_string(),
                point: String::new(),
                category,
            };
        }
        let subject = self
            .subject_alias(&category, &subject)
            .map_or(subject, str::to_string);
        Local {
            category,
            subject,
            point,
        }
    }
}

// ---------- Guardrails ----------

/// Every Latin term of the input, and enough of its Chinese, must survive.
fn core_terms_kept(input: &str, name: &str) -> bool {
    let have = compact(name);
    let words_kept = input
        .split(|c: char| !is_word(c))
        .filter(|w| !w.is_empty())
        .all(|w| have.contains(&w.to_lowercase()));
    if !words_kept {
        return false;
    }
    let (mut total, mut kept) = (0u32, 0u32);
    let mut stripped = input.to_string();
    for w in FILLER_WORDS {
        stripped = stripped.replace(w, " ");
    }
    let chars: Vec<char> = stripped.chars().collect();
    for run in chars.split(|c| !is_cjk(*c)).filter(|r| !r.is_empty()) {
        if run.len() == 1 {
            total += 1;
            kept += u32::from(name.contains(run[0]));
        }
        for w in run.windows(2) {
            total += 1;
            let pair: String = w.iter().collect();
            kept += u32::from(name.contains(pair.as_str()));
        }
    }
    total == 0 || f64::from(kept) >= f64::from(total) * MIN_CJK_OVERLAP
}

/// Split a model-proposed name into (subject, point) at the known subject.
fn split_name(name: &str, subject: &str) -> (String, String) {
    let want = compact(subject);
    if !want.is_empty() {
        let ends = name
            .char_indices()
            .map(|(i, _)| i)
            .skip(1)
            .chain(std::iter::once(name.len()));
        for end in ends {
            let head = &name[..end];
            let key = compact(head);
            if key == want {
                let last = head.chars().last();
                let next = name[end..].chars().next();
                let boundary =
                    !matches!((last, next), (Some(l), Some(n)) if is_word(l) && is_word(n));
                if boundary {
                    let rest = name[end..]
                        .trim_start_matches(|c: char| {
                            c.is_whitespace() || matches!(c, '·' | '-' | ':' | '：' | '/')
                        })
                        .trim();
                    return (head.trim().to_string(), rest.to_string());
                }
            } else if !want.starts_with(&key) {
                break;
            }
        }
    }
    (name.trim().to_string(), String::new())
}

#[derive(Debug)]
struct Verdict {
    reuse: Option<i64>,
    name: String,
    confidence: f64,
}

fn parse_verdict(v: &Value) -> Result<Verdict, LlmError> {
    let confidence = v
        .get("confidence")
        .and_then(Value::as_f64)
        .filter(|c| c.is_finite())
        .unwrap_or(0.0)
        .clamp(0.0, 1.0);
    let name = v
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    let reuse = match v.get("action").and_then(Value::as_str).unwrap_or("") {
        "reuse" => Some(
            v.get("topic_id")
                .and_then(Value::as_i64)
                .ok_or_else(|| LlmError::BadResponse("reuse without topic_id".into()))?,
        ),
        "create" => None,
        other => return Err(LlmError::BadResponse(format!("unknown action `{other}`"))),
    };
    Ok(Verdict {
        reuse,
        name,
        confidence,
    })
}

#[derive(Debug, Clone)]
struct Candidate {
    id: i64,
    name: String,
    score: f64,
}

#[derive(Debug, PartialEq)]
enum Judged {
    Reuse(i64),
    Create(String),
    Reject,
}

/// Program-side checks; the model's own judgement is never trusted alone.
/// True when `topic` enumerates several points and `input` names only some of
/// them: a single point must not be folded into a wider list topic.
fn narrows_list(topic: &str, input: &str) -> bool {
    let have = compact(input);
    let parts: Vec<String> = topic
        .split(|c: char| LIST_SEPARATORS.contains(&c))
        .map(compact)
        .filter(|p| !p.is_empty())
        .collect();
    parts.len() >= 2 && !parts.iter().all(|p| have.contains(p.as_str()))
}

fn judge(v: &Verdict, candidates: &[Candidate], input: &str) -> Judged {
    if v.confidence < MIN_CONFIDENCE {
        return Judged::Reject;
    }
    if let Some(id) = v.reuse {
        return if candidates
            .iter()
            .any(|c| c.id == id && !narrows_list(&c.name, input))
        {
            Judged::Reuse(id)
        } else {
            Judged::Reject
        };
    }
    let name = v.name.trim_end_matches(TRAILING_PUNCT).trim();
    let n = name.chars().count();
    if n == 0
        || n > MAX_NAME_CHARS
        || n > 2 * input.chars().count()
        || !core_terms_kept(input, name)
    {
        return Judged::Reject;
    }
    if let Some(c) = candidates.iter().find(|c| {
        similarity(&c.name, name) >= FORCE_REUSE_SIMILARITY && !narrows_list(&c.name, input)
    }) {
        return Judged::Reuse(c.id);
    }
    Judged::Create(name.to_string())
}

// ---------- Pipeline ----------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    Reuse,
    Create,
    Fallback,
}

impl Decision {
    fn as_str(self) -> &'static str {
        match self {
            Self::Reuse => "reuse",
            Self::Create => "create",
            Self::Fallback => "fallback",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Source {
    Rule,
    Alias,
    Llm,
}

impl Source {
    fn as_str(self) -> &'static str {
        match self {
            Self::Rule => "rule",
            Self::Alias => "alias",
            Self::Llm => "llm",
        }
    }
}

struct TaskTopic {
    topic_id: i64,
    raw: String,
    category: String,
    subject: String,
    point: String,
}

enum Target {
    Existing(i64),
    New(Local),
}

struct Plan {
    target: Target,
    decision: Decision,
    source: Source,
    confidence: Option<f64>,
    prompt_version: Option<&'static str>,
    /// Remember the input so the same text skips the pipeline next time.
    alias: bool,
}

impl Plan {
    fn rule(target: Target, decision: Decision, source: Source, alias: bool) -> Self {
        Self {
            target,
            decision,
            source,
            confidence: None,
            prompt_version: None,
            alias,
        }
    }
}

struct Ctx<'a> {
    task: &'a TaskTopic,
    task_id: i64,
    category: &'a str,
    key: &'a str,
    now: DateTime<Utc>,
}

fn ts(t: DateTime<Utc>) -> String {
    t.to_rfc3339_opts(SecondsFormat::Secs, true)
}

/// A bagu task that has not been normalized yet.
fn load(conn: &Connection, task_id: i64) -> AppResult<Option<TaskTopic>> {
    Ok(conn
        .query_row(
            "SELECT t.topic_id, COALESCE(t.raw_text, ''), tp.category, tp.subject, tp.point
             FROM tasks t JOIN topics tp ON tp.id = t.topic_id
             WHERE t.id = ?1 AND t.kind = 'bagu' AND t.deleted_at IS NULL
               AND NOT EXISTS (SELECT 1 FROM normalize_log l WHERE l.task_id = t.id)",
            [task_id],
            |r| {
                let (subject, point): (String, String) = (r.get(3)?, r.get(4)?);
                let raw: String = r.get(1)?;
                Ok(TaskTopic {
                    topic_id: r.get(0)?,
                    raw: if raw.is_empty() {
                        display(&subject, &point)
                    } else {
                        raw
                    },
                    category: r.get(2)?,
                    subject,
                    point,
                })
            },
        )
        .optional()?)
}

fn resolve_merged(conn: &Connection, mut id: i64) -> AppResult<i64> {
    for _ in 0..16 {
        let next: Option<i64> = conn
            .query_row("SELECT merged_into FROM topics WHERE id = ?1", [id], |r| {
                r.get(0)
            })
            .optional()?
            .flatten();
        match next {
            Some(n) if n != id => id = n,
            _ => break,
        }
    }
    Ok(id)
}

fn exact_topic(conn: &Connection, l: &Local) -> AppResult<Option<i64>> {
    Ok(conn
        .query_row(
            "SELECT id FROM topics WHERE category = ?1 AND subject = ?2 AND point = ?3",
            params![l.category, l.subject, l.point],
            |r| r.get(0),
        )
        .optional()?)
}

fn used_elsewhere(conn: &Connection, topic_id: i64, task_id: i64) -> AppResult<bool> {
    Ok(conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM tasks WHERE topic_id = ?1 AND id <> ?2 AND deleted_at IS NULL)",
        params![topic_id, task_id],
        |r| r.get(0),
    )?)
}

/// Live topics of the category, most similar first.
fn candidates(
    conn: &Connection,
    category: &str,
    exclude: i64,
    name: &str,
) -> AppResult<Vec<Candidate>> {
    let mut stmt = conn.prepare(
        "SELECT tp.id, tp.subject, tp.point FROM topics tp
         WHERE tp.category = ?1 AND tp.merged_into IS NULL AND tp.id <> ?2
           AND EXISTS (SELECT 1 FROM tasks t WHERE t.topic_id = tp.id AND t.deleted_at IS NULL)",
    )?;
    let mut out = stmt
        .query_map(params![category, exclude], |r| {
            let (id, s, p): (i64, String, String) = (r.get(0)?, r.get(1)?, r.get(2)?);
            let n = display(&s, &p);
            Ok(Candidate {
                id,
                score: similarity(name, &n),
                name: n,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    out.retain(|c| c.score > 0.0);
    out.sort_by(|a, b| b.score.total_cmp(&a.score).then(a.id.cmp(&b.id)));
    out.truncate(MAX_CANDIDATES);
    Ok(out)
}

/// Old topic's reviews follow once no live task uses it; at most one open
/// review per topic remains (the earliest due).
fn move_reviews(conn: &Connection, from: i64, to: i64, stamp: &str) -> AppResult<()> {
    conn.execute(
        "UPDATE reviews SET topic_id = ?2 WHERE topic_id = ?1
           AND NOT EXISTS (SELECT 1 FROM tasks WHERE topic_id = ?1 AND deleted_at IS NULL)",
        params![from, to],
    )?;
    conn.execute(
        "UPDATE reviews SET done_at = ?2
         WHERE topic_id = ?1 AND done_at IS NULL
           AND id <> (SELECT id FROM reviews WHERE topic_id = ?1 AND done_at IS NULL
                      ORDER BY due_day, id LIMIT 1)",
        params![to, stamp],
    )?;
    Ok(())
}

fn apply(conn: &mut Connection, ctx: &Ctx, plan: Plan) -> AppResult<Decision> {
    let stamp = ts(ctx.now);
    let tx = conn.transaction()?;
    let target = match &plan.target {
        Target::Existing(id) => *id,
        Target::New(l) => {
            let id: i64 = tx.query_row(
                "INSERT INTO topics (category, subject, point, created_at) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(category, subject, point) DO UPDATE SET category = excluded.category
                 RETURNING id",
                params![l.category, l.subject, l.point, stamp],
                |r| r.get(0),
            )?;
            resolve_merged(&tx, id)?
        }
    };
    tx.execute(
        "UPDATE tasks SET topic_id = ?2 WHERE id = ?1",
        params![ctx.task_id, target],
    )?;
    if target != ctx.task.topic_id {
        move_reviews(&tx, ctx.task.topic_id, target, &stamp)?;
    }
    if plan.alias {
        tx.execute(
            "INSERT INTO topic_aliases (category, alias_key, topic_id, source, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5) ON CONFLICT(category, alias_key) DO NOTHING",
            params![ctx.category, ctx.key, target, plan.source.as_str(), stamp],
        )?;
    }
    tx.execute(
        "INSERT INTO normalize_log (task_id, raw, topic_id, decision, source, confidence,
                                    prompt_version, created_at, from_topic_id, alias_key)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        params![
            ctx.task_id,
            ctx.task.raw,
            target,
            plan.decision.as_str(),
            plan.source.as_str(),
            plan.confidence,
            plan.prompt_version,
            stamp,
            ctx.task.topic_id,
            plan.alias.then_some(ctx.key)
        ],
    )?;
    tx.commit()?;
    Ok(plan.decision)
}

/// Normalize one task. `Ok(None)`: nothing to do (gone, not bagu, or done).
///
/// An unconfigured LLM, an exhausted quota or an unusable answer falls back
/// to the locally cleaned topic without writing an alias. Network errors are
/// returned so the job backs off and retries.
pub fn normalize(
    conn: &mut Connection,
    lex: &Lexicon,
    llm: &LlmClient,
    task_id: i64,
    now: DateTime<Utc>,
) -> Result<Option<Decision>, LlmError> {
    let Some(task) = load(conn, task_id)? else {
        return Ok(None);
    };
    let local = lex.local(&task.category, &task.subject, &task.point);
    let name = display(&local.subject, &local.point);
    let key = compact(&name);
    if key.is_empty() {
        return Ok(None);
    }
    let ctx = Ctx {
        task: &task,
        task_id,
        category: &local.category,
        key: &key,
        now,
    };

    let alias: Option<i64> = conn
        .query_row(
            "SELECT topic_id FROM topic_aliases WHERE category = ?1 AND alias_key = ?2",
            params![local.category, key],
            |r| r.get(0),
        )
        .optional()
        .map_err(crate::error::AppError::from)?;
    if let Some(id) = alias {
        let id = resolve_merged(conn, id)?;
        let plan = Plan::rule(Target::Existing(id), Decision::Reuse, Source::Alias, false);
        return Ok(Some(apply(conn, &ctx, plan)?));
    }

    if let Some(id) = exact_topic(conn, &local)? {
        let id = resolve_merged(conn, id)?;
        if used_elsewhere(conn, id, task_id)? {
            let plan = Plan::rule(Target::Existing(id), Decision::Reuse, Source::Rule, true);
            return Ok(Some(apply(conn, &ctx, plan)?));
        }
    }

    let cands = candidates(conn, &local.category, task.topic_id, &name)?;
    if let Some(best) = cands.first()
        && best.score >= FORCE_REUSE_SIMILARITY
    {
        let plan = Plan::rule(
            Target::Existing(best.id),
            Decision::Reuse,
            Source::Rule,
            true,
        );
        return Ok(Some(apply(conn, &ctx, plan)?));
    }

    let fallback = |confidence: Option<f64>, version: Option<&'static str>| Plan {
        confidence,
        prompt_version: version,
        ..Plan::rule(
            Target::New(local.clone()),
            Decision::Fallback,
            Source::Rule,
            false,
        )
    };
    let p = prompt::bagu_normalize();
    let listed = if cands.is_empty() {
        "（无）".to_string()
    } else {
        cands
            .iter()
            .map(|c| format!("{}: {}", c.id, c.name))
            .collect::<Vec<_>>()
            .join("\n")
    };
    let user = p.render_user(&[
        ("category", local.category.as_str()),
        ("raw", name.as_str()),
        ("candidates", listed.as_str()),
    ]);
    let day = super::today(conn)?;
    let verdict = match llm
        .chat_json(conn, &day, &p.system, &user)
        .and_then(|v| parse_verdict(&v))
    {
        Ok(v) => v,
        Err(e @ (LlmError::Request(_) | LlmError::App(_))) => return Err(e),
        Err(_) => return Ok(Some(apply(conn, &ctx, fallback(None, None))?)),
    };
    let llm_plan = |target: Target, decision: Decision| Plan {
        confidence: Some(verdict.confidence),
        prompt_version: Some(p.version),
        ..Plan::rule(target, decision, Source::Llm, true)
    };
    let plan = match judge(&verdict, &cands, &name) {
        Judged::Reuse(id) => llm_plan(Target::Existing(id), Decision::Reuse),
        Judged::Create(n) => {
            let (subject, point) = split_name(&n, &local.subject);
            let target = Target::New(Local {
                category: local.category.clone(),
                subject,
                point,
            });
            llm_plan(target, Decision::Create)
        }
        Judged::Reject => fallback(Some(verdict.confidence), Some(p.version)),
    };
    Ok(Some(apply(conn, &ctx, plan)?))
}

/// Job handler for [`NORMALIZE_TOPIC`].
pub fn run(
    conn: &mut Connection,
    payload: &Value,
    llm: &LlmClient,
    now: DateTime<Utc>,
) -> Result<(), String> {
    let id = payload
        .get("taskId")
        .and_then(Value::as_i64)
        .ok_or("missing `taskId` in payload")?;
    normalize(conn, lexicon(), llm, id, now)
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// Queue every bagu task that has no normalization decision yet.
pub fn enqueue_missing(conn: &Connection, now: DateTime<Utc>) -> AppResult<usize> {
    let version = prompt::bagu_normalize().version;
    let ids = conn
        .prepare(
            "SELECT t.id FROM tasks t
             WHERE t.kind = 'bagu' AND t.deleted_at IS NULL
               AND NOT EXISTS (SELECT 1 FROM normalize_log l WHERE l.task_id = t.id)",
        )?
        .query_map([], |r| r.get::<_, i64>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    let mut queued = 0;
    for id in ids {
        let input = format!("task:{id}|{version}");
        if jobs::enqueue(
            conn,
            NORMALIZE_TOPIC,
            &input,
            &json!({ "taskId": id }),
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
    use crate::services::tasks::{self, Mode as TaskMode, NewTask, Subject};
    use chrono::TimeZone;

    fn lex() -> Lexicon {
        Lexicon::from_dictionaries(&[builtin_dictionary()])
    }

    fn offline() -> LlmClient {
        LlmClient::new(LlmConfig::from_lookup(|_| None))
    }

    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 3, 12, 0, 0).unwrap()
    }

    fn bagu(conn: &mut Connection, category: &str, subject: &str, point: &str) -> i64 {
        tasks::add(
            conn,
            NewTask {
                day: "2026-12-03".into(),
                subject: Subject::Bagu {
                    category: category.into(),
                    subject: subject.into(),
                    point: point.into(),
                },
                mode: TaskMode::Learn,
                note: String::new(),
                done: true,
                duration_min: None,
                independent: None,
            },
        )
        .unwrap()
        .id
    }

    fn topic_of(conn: &Connection, task: i64) -> (i64, String, String, String) {
        conn.query_row(
            "SELECT tp.id, tp.category, tp.subject, tp.point FROM tasks t
             JOIN topics tp ON tp.id = t.topic_id WHERE t.id = ?1",
            [task],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .unwrap()
    }

    fn log_of(conn: &Connection, task: i64) -> (String, String) {
        conn.query_row(
            "SELECT decision, source FROM normalize_log WHERE task_id = ?1",
            [task],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap()
    }

    #[test]
    fn builtin_dictionary_is_usable() {
        let d = builtin_dictionary();
        assert!(d.categories.len() >= 10);
        let mut names: Vec<&str> = d.categories.iter().map(|c| c.name.as_str()).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), d.categories.len(), "category names are unique");
    }

    #[test]
    fn cleans_spacing_casing_and_tails() {
        let l = lex();
        assert_eq!(l.clean("hashmap扩容"), "HashMap 扩容");
        assert_eq!(l.clean("  ｍｙｓｑｌ  索引失效的问题。"), "MySQL 索引失效");
        assert_eq!(l.clean("redis持久化 rdb aof"), "Redis 持久化 RDB AOF");
        assert_eq!(l.clean("time_wait 过多"), "TIME_WAIT 过多");
        assert_eq!(l.clean("相关"), "相关");
        assert_eq!(l.clean("三次握手"), "三次握手");
    }

    #[test]
    fn maps_categories_and_subject_aliases() {
        let l = lex();
        assert_eq!(l.category("mysql"), "MySQL");
        assert_eq!(l.category("操作系统"), "OS");
        assert_eq!(l.category("计网"), "网络");
        assert_eq!(l.category("Rust"), "Rust");
        let tcp = l.local("计网", "三次握手", "");
        assert_eq!(
            (tcp.category.as_str(), tcp.subject.as_str()),
            ("网络", "TCP 三次握手")
        );
        let rdb = l.local("redis", "rdb", "aof");
        assert_eq!(
            (rdb.subject.as_str(), rdb.point.as_str()),
            ("Redis 持久化（RDB / AOF）", "")
        );
        // A bare term is not widened to a larger topic.
        assert_eq!(l.local("java", "hashmap", "").subject, "HashMap");
    }

    #[test]
    fn similarity_and_guardrails() {
        assert!((similarity("HashMap 扩容", "hashmap扩容") - 1.0).abs() < 1e-9);
        assert!(similarity("HashMap 扩容", "HashMap 扩容机制") >= FORCE_REUSE_SIMILARITY);
        assert!(similarity("MVCC", "事务隔离级别") < 0.1);

        assert!(core_terms_kept("HashMap 扩容", "HashMap 扩容机制"));
        assert!(!core_terms_kept("HashMap 扩容", "Java 集合"));
        assert!(core_terms_kept("三次握手为啥不是两次", "TCP 三次握手"));
        assert!(!core_terms_kept("Redis 持久化 RDB AOF", "Redis 持久化"));

        assert_eq!(
            split_name("HashMap 扩容机制", "HashMap"),
            ("HashMap".into(), "扩容机制".into())
        );
        assert_eq!(
            split_name("TCP 三次握手", "三次握手"),
            ("TCP 三次握手".into(), String::new())
        );
        assert_eq!(
            split_name("HashMap 扩容", "Hash"),
            ("HashMap 扩容".into(), String::new())
        );
    }

    #[test]
    fn judges_model_answers() {
        let cands = vec![Candidate {
            id: 12,
            name: "HashMap 扩容机制".into(),
            score: 0.5,
        }];
        let v = |reuse: Option<i64>, name: &str, confidence: f64| Verdict {
            reuse,
            name: name.into(),
            confidence,
        };
        let input = "HashMap 扩容";
        assert_eq!(
            judge(&v(Some(12), "", 0.9), &cands, input),
            Judged::Reuse(12)
        );
        assert_eq!(judge(&v(Some(99), "", 0.9), &cands, input), Judged::Reject);
        assert_eq!(
            judge(&v(None, "HashMap 扩容", 0.4), &cands, input),
            Judged::Reject
        );
        assert_eq!(
            judge(&v(None, "Java 集合框架", 0.9), &cands, input),
            Judged::Reject
        );
        assert_eq!(
            judge(
                &v(None, "HashMap 扩容机制详解与源码分析大全", 0.9),
                &cands,
                input
            ),
            Judged::Reject
        );
        assert_eq!(
            judge(&v(None, "HashMap 扩容机制。", 0.9), &cands, input),
            Judged::Reuse(12)
        );
        assert_eq!(
            judge(&v(None, "TCP 三次握手", 0.85), &[], "三次握手为啥不是两次"),
            Judged::Create("TCP 三次握手".into())
        );
        // Filler words do not count against the kept-meaning check.
        assert_eq!(
            judge(&v(None, "MVCC 实现原理", 0.9), &[], "mvcc 怎么实现的"),
            Judged::Create("MVCC 实现原理".into())
        );
        // A single point is not folded into an enumerating topic.
        let list = vec![Candidate {
            id: 9,
            name: "缓存穿透、击穿与雪崩".into(),
            score: 0.4,
        }];
        assert_eq!(
            judge(&v(Some(9), "", 0.9), &list, "缓存雪崩"),
            Judged::Reject
        );
        assert_eq!(
            judge(&v(Some(9), "", 0.9), &list, "缓存穿透 击穿 雪崩"),
            Judged::Reuse(9)
        );
        assert!(parse_verdict(&json!({"action": "rename"})).is_err());
        assert!(parse_verdict(&json!({"action": "reuse"})).is_err());
        let ok = parse_verdict(&json!({"action": "create", "name": " AQS 原理 ", "confidence": 3}))
            .unwrap();
        assert_eq!(
            (ok.reuse, ok.name.as_str(), ok.confidence),
            (None, "AQS 原理", 1.0)
        );
    }

    #[test]
    fn pipeline_reuses_before_creating_and_moves_reviews() {
        let mut conn = open_in_memory().unwrap();
        let (l, llm) = (lex(), offline());

        let a = bagu(&mut conn, "java", "hashmap", "扩容");
        let raw_topic = topic_of(&conn, a).0;
        conn.execute(
            "INSERT INTO reviews (kind, topic_id, due_day, created_from_task_id)
             VALUES ('bagu', ?1, '2026-12-10', ?2)",
            params![raw_topic, a],
        )
        .unwrap();
        // Offline: the locally cleaned topic, no alias.
        assert_eq!(
            normalize(&mut conn, &l, &llm, a, now()).unwrap(),
            Some(Decision::Fallback)
        );
        let (canon, cat, subject, point) = topic_of(&conn, a);
        assert_eq!(
            (cat.as_str(), subject.as_str(), point.as_str()),
            ("Java", "HashMap", "扩容")
        );
        let review_topic: i64 = conn
            .query_row("SELECT topic_id FROM reviews", [], |r| r.get(0))
            .unwrap();
        assert_eq!(review_topic, canon);
        assert_eq!(
            normalize(&mut conn, &l, &llm, a, now()).unwrap(),
            None,
            "only once"
        );

        // Similar enough: reused by rule, alias remembered.
        let b = bagu(&mut conn, "Java", "HashMap", "扩容机制");
        assert_eq!(
            normalize(&mut conn, &l, &llm, b, now()).unwrap(),
            Some(Decision::Reuse)
        );
        assert_eq!(log_of(&conn, b), ("reuse".into(), "rule".into()));
        assert_eq!(topic_of(&conn, b).0, canon);

        // Same text again: alias hit.
        let c = bagu(&mut conn, "JAVA", "hashMap", "扩容机制");
        normalize(&mut conn, &l, &llm, c, now()).unwrap();
        assert_eq!(log_of(&conn, c), ("reuse".into(), "alias".into()));
        assert_eq!(topic_of(&conn, c).0, canon);

        // Typed exactly like the canonical topic.
        let d = bagu(&mut conn, "Java", "HashMap", "扩容");
        normalize(&mut conn, &l, &llm, d, now()).unwrap();
        assert_eq!(log_of(&conn, d), ("reuse".into(), "rule".into()));

        // Dictionary alias across categories.
        let e = bagu(&mut conn, "计网", "三次握手", "");
        normalize(&mut conn, &l, &llm, e, now()).unwrap();
        let (_, cat, subject, _) = topic_of(&conn, e);
        assert_eq!((cat.as_str(), subject.as_str()), ("网络", "TCP 三次握手"));
        let raw: String = conn
            .query_row(
                "SELECT raw FROM normalize_log WHERE task_id = ?1",
                [e],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(raw, "三次握手", "original text is kept");
    }

    #[test]
    fn enqueues_each_unnormalized_task_once() {
        let mut conn = open_in_memory().unwrap();
        let a = bagu(&mut conn, "Redis", "持久化", "");
        bagu(&mut conn, "OS", "零拷贝", "");
        assert_eq!(enqueue_missing(&conn, now()).unwrap(), 2);
        enqueue_missing(&conn, now()).unwrap();
        let jobs: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM jobs WHERE kind = ?1",
                [NORMALIZE_TOPIC],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(jobs, 2);
        normalize(&mut conn, &lex(), &offline(), a, now()).unwrap();
        assert_eq!(enqueue_missing(&conn, now()).unwrap(), 1);
        assert!(run(&mut conn, &json!({}), &offline(), now()).is_err());
    }
}
