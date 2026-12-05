//! Portable knowledge packs and a small, deterministic spaced review scheduler.
use chrono::Utc;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashSet;

use crate::error::{AppError, AppResult};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Card {
    pub id: String,
    pub category: String,
    pub kind: String,
    pub question: String,
    pub answer: String,
    #[serde(default)]
    pub sources: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_names: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub explanation: Option<Vec<ExplanationSection>>,
    #[serde(default)]
    pub company: Option<String>,
    #[serde(default)]
    pub role: Option<String>,
    #[serde(default)]
    pub choices: Vec<String>,
    #[serde(default)]
    pub correct: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExplanationSection {
    pub title: String,
    pub content: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Pack {
    pub format: String,
    pub version: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_revision: Option<u32>,
    pub id: String,
    pub title: String,
    pub description: String,
    pub cards: Vec<Card>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Progress {
    pub id: String,
    pub reviews: u32,
    pub streak: u32,
    pub lapses: u32,
    pub ease: f64,
    pub interval_days: u32,
    pub due_at: i64,
    pub reviewed_at: i64,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Rating {
    Again,
    Hard,
    Good,
    Easy,
}

#[derive(Serialize)]
pub struct Snapshot {
    pub packs: Vec<Pack>,
    pub progress: Vec<Progress>,
    pub favorites: Vec<Favorite>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Favorite {
    pub id: String,
    pub active: bool,
    pub updated_at: i64,
}

pub fn validate_favorite(p: &Favorite) -> AppResult<()> {
    let parts: Vec<_> = p.id.split('/').collect();
    if parts.len() != 2
        || !parts.iter().all(|s| id_ok(s))
        || !(0..=4_102_444_800_000).contains(&p.updated_at)
    {
        return Err(invalid("收藏记录无效"));
    }
    Ok(())
}

pub fn read_favorite(c: &Connection, id: &str) -> AppResult<Option<Value>> {
    let raw: Option<String> = c
        .query_row("SELECT data FROM study_favorites WHERE id=?1", [id], |r| {
            r.get(0)
        })
        .optional()?;
    raw.map(|s| serde_json::from_str(&s).map_err(|_| invalid("收藏记录无效")))
        .transpose()
}
pub fn apply_favorite(c: &Connection, id: &str, value: &Value) -> AppResult<()> {
    let f: Favorite = serde_json::from_value(value.clone()).map_err(|_| invalid("收藏字段无效"))?;
    validate_favorite(&f)?;
    if f.id != id {
        return Err(invalid("收藏标识不一致"));
    }
    write(c, "study_favorites", id, value)
}
pub fn set_favorite(c: &Connection, id: &str, active: bool) -> AppResult<Favorite> {
    let (pack_id, card_id) = id.split_once('/').ok_or_else(|| invalid("卡片标识无效"))?;
    if active {
        let pack = read_sync(c, true, pack_id)?.ok_or(AppError::NotFound("knowledge pack"))?;
        let pack: Pack = serde_json::from_value(pack).map_err(|_| invalid("知识包无效"))?;
        if !pack.cards.iter().any(|v| v.id == card_id) {
            return Err(AppError::NotFound("card"));
        }
    }
    let f = Favorite {
        id: id.into(),
        active,
        updated_at: Utc::now().timestamp_millis(),
    };
    apply_favorite(c, id, &serde_json::to_value(&f).unwrap())?;
    Ok(f)
}

fn invalid(msg: &str) -> AppError {
    AppError::Invalid(msg.into())
}

fn id_ok(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 96
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
}

pub fn validate_pack(p: &Pack) -> AppResult<()> {
    if p.format != "grindlog-knowledge-pack"
        || p.version != 1
        || p.content_revision
            .is_some_and(|r| !(1..=1_000_000).contains(&r))
        || !id_ok(&p.id)
        || p.title.trim().is_empty()
        || p.title.len() > 200
        || p.description.len() > 2000
        || p.cards.is_empty()
        || p.cards.len() > 100
    {
        return Err(invalid("知识包格式无效；每包需包含 1–100 张卡片"));
    }
    let mut seen = HashSet::new();
    for c in &p.cards {
        let choice_ok = if c.choices.is_empty() {
            c.correct.is_none()
        } else {
            (2..=6).contains(&c.choices.len()) && c.correct.is_some_and(|i| i < c.choices.len())
        };
        if !id_ok(&c.id)
            || !seen.insert(&c.id)
            || c.question.trim().is_empty()
            || c.answer.trim().is_empty()
            || c.question.len() > 2000
            || c.answer.len() > 8000
            || c.category.trim().is_empty()
            || c.category.len() > 100
            || !["knowledge", "scenario", "project", "interview"].contains(&c.kind.as_str())
            || !choice_ok
            || c.choices
                .iter()
                .any(|s| s.trim().is_empty() || s.len() > 1000)
            || c.sources.len() > 10
            || c.source_names.as_ref().is_some_and(|names| {
                names.len() != c.sources.len()
                    || names.iter().any(|s| s.trim().is_empty() || s.len() > 600)
            })
            || c.explanation.as_ref().is_some_and(|sections| {
                sections.len() > 8
                    || sections.iter().any(|s| {
                        s.title.trim().is_empty()
                            || s.title.len() > 300
                            || s.content.trim().is_empty()
                            || s.content.len() > 12000
                    })
            })
            || c.sources
                .iter()
                .any(|s| !s.starts_with("https://") || s.len() > 1000)
            || c.company.as_ref().is_some_and(|s| s.len() > 200)
            || c.role.as_ref().is_some_and(|s| s.len() > 200)
        {
            return Err(invalid("卡片包含重复 id、空内容或无效字段"));
        }
    }
    if serde_json::to_vec(p)
        .map_err(|_| invalid("知识包无法编码"))?
        .len()
        > 192 * 1024
    {
        return Err(invalid("知识包超过 192 KiB，请拆分后导入"));
    }
    Ok(())
}

fn validate_progress(p: &Progress) -> AppResult<()> {
    let parts: Vec<_> = p.id.split('/').collect();
    if parts.len() != 2
        || !parts.iter().all(|s| id_ok(s))
        || p.reviews > 1_000_000
        || p.streak > p.reviews
        || p.lapses > p.reviews
        || !p.ease.is_finite()
        || !(1.3..=3.0).contains(&p.ease)
        || p.interval_days > 365
        || !(0..=4_102_444_800_000).contains(&p.reviewed_at)
        || p.due_at < p.reviewed_at
        || p.due_at > 4_134_067_200_000
    {
        return Err(invalid("卡片复习状态无效"));
    }
    Ok(())
}

pub fn ensure_builtin(c: &Connection) -> AppResult<()> {
    let p: Pack = serde_json::from_str(include_str!("../../../resources/study/core-v1.json"))
        .map_err(|_| invalid("内置知识包无效"))?;
    validate_pack(&p)?;
    let current = read_sync(c, true, &p.id)?;
    if let Some(value) = current {
        let mut current: Pack =
            serde_json::from_value(value).map_err(|_| invalid("内置知识包数据无效"))?;
        if current.content_revision.unwrap_or(1) >= p.content_revision.unwrap_or(1) {
            return Ok(());
        }
        let previous: Pack = serde_json::from_str(include_str!(
            "../../../resources/study/core-v1.previous.json"
        ))
        .map_err(|_| invalid("内置知识包升级基线无效"))?;
        for card in &mut current.cards {
            let old = previous.cards.iter().find(|v| v.id == card.id);
            let updated = p.cards.iter().find(|v| v.id == card.id);
            if let (Some(old), Some(updated)) = (old, updated) {
                if card.question != old.question
                    || (card.answer != old.answer && card.answer != updated.answer)
                {
                    continue;
                }
                if card.answer == old.answer {
                    card.answer = updated.answer.clone();
                }
                if card.explanation.as_ref().is_none_or(|s| s.is_empty()) {
                    card.explanation = updated.explanation.clone();
                }
                if card.sources == old.sources {
                    card.sources = updated.sources.clone();
                }
                if card.source_names.is_none() && card.sources == updated.sources {
                    card.source_names = updated.source_names.clone();
                }
            }
        }
        current.content_revision = p.content_revision;
        validate_pack(&current)?;
        write(
            c,
            "study_packs",
            &p.id,
            &serde_json::to_value(current).unwrap(),
        )?;
    } else {
        write(c, "study_packs", &p.id, &serde_json::to_value(&p).unwrap())?;
    }
    Ok(())
}

fn all<T: serde::de::DeserializeOwned>(c: &Connection, table: &str) -> AppResult<Vec<T>> {
    let mut st = c.prepare(&format!("SELECT id, data FROM {table} ORDER BY id"))?;
    let rows = st
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
        .collect::<Result<Vec<_>, _>>()?;
    rows.iter()
        .map(|(id, s)| {
            let v: Value =
                serde_json::from_str(s).map_err(|_| invalid("学习数据损坏，请从备份恢复"))?;
            if v.get("id").and_then(Value::as_str) != Some(id.as_str()) {
                return Err(invalid("学习数据标识损坏"));
            }
            serde_json::from_value(v).map_err(|_| invalid("学习数据损坏，请从备份恢复"))
        })
        .collect()
}

pub fn snapshot(c: &Connection) -> AppResult<Snapshot> {
    let snapshot = Snapshot {
        packs: all(c, "study_packs")?,
        progress: all(c, "study_progress")?,
        favorites: all(c, "study_favorites")?,
    };
    for p in &snapshot.packs {
        validate_pack(p)?;
    }
    for p in &snapshot.progress {
        validate_progress(p)?;
    }
    for f in &snapshot.favorites {
        validate_favorite(f)?;
    }
    Ok(snapshot)
}

pub fn import_pack(c: &Connection, text: &str) -> AppResult<Pack> {
    if text.len() > 256 * 1024 {
        return Err(invalid("知识包文件过大"));
    }
    let p: Pack = serde_json::from_str(text).map_err(|_| invalid("不是有效的知识包 JSON"))?;
    validate_pack(&p)?;
    write(c, "study_packs", &p.id, &serde_json::to_value(&p).unwrap())?;
    Ok(p)
}

/// SM-2 inspired intervals, with short relearning steps and a one-year cap.
pub fn next(id: &str, old: Option<&Progress>, rating: Rating, now: i64) -> Progress {
    let mut p = old.cloned().unwrap_or(Progress {
        id: id.into(),
        reviews: 0,
        streak: 0,
        lapses: 0,
        ease: 2.5,
        interval_days: 0,
        due_at: now,
        reviewed_at: now,
    });
    p.reviews = p.reviews.saturating_add(1);
    let minutes = match rating {
        Rating::Again => {
            p.streak = 0;
            p.lapses += 1;
            p.ease = (p.ease - 0.2).max(1.3);
            p.interval_days = 0;
            1
        }
        Rating::Hard => {
            p.ease = (p.ease - 0.15).max(1.3);
            p.interval_days = if p.interval_days == 0 {
                0
            } else {
                ((p.interval_days as f64 * 1.2).ceil() as u32).min(365)
            };
            10
        }
        Rating::Good | Rating::Easy => {
            p.streak += 1;
            let easy = matches!(rating, Rating::Easy);
            p.interval_days = if p.streak == 1 {
                if easy { 4 } else { 1 }
            } else if p.streak == 2 {
                if easy { 7 } else { 3 }
            } else {
                ((p.interval_days.max(1) as f64 * p.ease * if easy { 1.3 } else { 1.0 }).round()
                    as u32)
                    .clamp(1, 365)
            };
            if easy {
                p.ease = (p.ease + 0.15).min(3.0);
            }
            0
        }
    };
    p.reviewed_at = now;
    p.due_at = now
        + if p.interval_days == 0 {
            minutes * 60_000
        } else {
            p.interval_days as i64 * 86_400_000
        };
    p
}

pub fn grade(
    c: &mut Connection,
    id: &str,
    rating: Rating,
    expected: Option<i64>,
) -> AppResult<Progress> {
    let tx = c.transaction()?;
    let (pack_id, card_id) = id.split_once('/').ok_or_else(|| invalid("卡片 id 无效"))?;
    let raw: String = tx
        .query_row("SELECT data FROM study_packs WHERE id=?1", [pack_id], |r| {
            r.get(0)
        })
        .optional()?
        .ok_or(AppError::NotFound("knowledge pack"))?;
    let pack: Pack = serde_json::from_str(&raw).map_err(|_| invalid("知识包无效"))?;
    if !pack.cards.iter().any(|c| c.id == card_id) {
        return Err(AppError::NotFound("card"));
    }
    let old = read_sync(&tx, false, id)?
        .map(serde_json::from_value::<Progress>)
        .transpose()
        .map_err(|_| invalid("卡片进度无效"))?;
    if old.as_ref().map(|p| p.reviewed_at) != expected {
        return Err(invalid("进度已在其他窗口或设备更新，请刷新后重试"));
    }
    let now = Utc::now()
        .timestamp_millis()
        .max(old.as_ref().map_or(0, |p| p.reviewed_at + 1));
    let p = next(id, old.as_ref(), rating, now);
    validate_progress(&p)?;
    write(
        &tx,
        "study_progress",
        id,
        &serde_json::to_value(&p).unwrap(),
    )?;
    tx.commit()?;
    Ok(p)
}

fn write(c: &Connection, table: &str, id: &str, data: &Value) -> AppResult<()> {
    c.execute(&format!("INSERT INTO {table}(id,data) VALUES (?1,?2) ON CONFLICT(id) DO UPDATE SET data=excluded.data"),
        params![id, data.to_string()])?;
    Ok(())
}

pub fn read_sync(c: &Connection, pack: bool, id: &str) -> AppResult<Option<Value>> {
    let table = if pack {
        "study_packs"
    } else {
        "study_progress"
    };
    let raw: Option<String> = c
        .query_row(
            &format!("SELECT data FROM {table} WHERE id=?1"),
            [id],
            |r| r.get(0),
        )
        .optional()?;
    raw.map(|s| serde_json::from_str(&s).map_err(|_| invalid("学习数据无效")))
        .transpose()
}

pub fn apply_sync(c: &Connection, pack: bool, id: &str, value: &Value) -> AppResult<()> {
    if pack {
        let p: Pack =
            serde_json::from_value(value.clone()).map_err(|_| invalid("知识包字段无效"))?;
        validate_pack(&p)?;
        if p.id != id {
            return Err(invalid("知识包 id 不一致"));
        }
    } else {
        let p: Progress =
            serde_json::from_value(value.clone()).map_err(|_| invalid("复习进度字段无效"))?;
        validate_progress(&p)?;
        if p.id != id {
            return Err(invalid("卡片 id 不一致"));
        }
    }
    write(
        c,
        if pack {
            "study_packs"
        } else {
            "study_progress"
        },
        id,
        value,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        db::open_in_memory,
        sync::codec::{self, Entity},
    };

    #[test]
    fn favorites_are_independent_of_grading_and_roundtrip_in_backup() {
        let mut c = open_in_memory().unwrap();
        ensure_builtin(&c).unwrap();
        let id = "backend-core-v1/java-equals";
        set_favorite(&c, id, true).unwrap();
        grade(&mut c, id, Rating::Good, None).unwrap();
        assert!(snapshot(&c).unwrap().favorites[0].active);
        let mut other = open_in_memory().unwrap();
        crate::services::transfer::import(
            &mut other,
            &crate::services::transfer::export(&c).unwrap(),
        )
        .unwrap();
        assert!(snapshot(&other).unwrap().favorites[0].active);
        set_favorite(&c, id, false).unwrap();
        assert!(!snapshot(&c).unwrap().favorites[0].active);
        assert_eq!(snapshot(&c).unwrap().progress.len(), 1);
        assert!(set_favorite(&c, "missing/card", true).is_err());
        assert!(
            apply_favorite(
                &c,
                id,
                &serde_json::json!({"id":"bad","active":true,"updatedAt":0})
            )
            .is_err()
        );
    }

    #[test]
    fn enriches_legacy_pack_without_resetting_progress_or_custom_answers() {
        let mut c = open_in_memory().unwrap();
        let mut previous: Pack = serde_json::from_str(include_str!(
            "../../../resources/study/core-v1.previous.json"
        ))
        .unwrap();
        previous.cards[0].answer = "我的自定义回答".into();
        previous.cards[1].sources = vec!["https://example.com/my-reference".into()];
        import_pack(&c, &serde_json::to_string(&previous).unwrap()).unwrap();
        let progress = grade(&mut c, "backend-core-v1/java-equals", Rating::Good, None).unwrap();
        c.execute("UPDATE sync_local SET value='1' WHERE key='capture'", [])
            .unwrap();
        ensure_builtin(&c).unwrap();
        let after = snapshot(&c).unwrap();
        assert_eq!(after.progress, vec![progress]);
        let pack = &after.packs[0];
        assert_eq!(pack.content_revision, Some(2));
        assert_eq!(pack.cards[0].answer, "我的自定义回答");
        assert!(pack.cards[0].explanation.is_none());
        assert_eq!(
            pack.cards[1].sources,
            vec!["https://example.com/my-reference"]
        );
        let generic = pack.cards.iter().find(|v| v.id == "java-generics").unwrap();
        assert_eq!(generic.explanation.as_ref().unwrap().len(), 4);
        assert!(generic.answer.contains("`instanceof List<String>`"));
        assert!(generic.sources[0].contains("/generics/erasure.html"));
        let saved = read_sync(&c, true, &pack.id).unwrap();
        ensure_builtin(&c).unwrap();
        assert_eq!(read_sync(&c, true, &pack.id).unwrap(), saved);
        let pending: i64 = c
            .query_row(
                "SELECT count(*) FROM sync_outbox WHERE entity='study_pack'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(pending, 1);
        let mut bad = pack.clone();
        bad.cards[2].explanation.as_mut().unwrap()[0]
            .content
            .clear();
        assert!(import_pack(&c, &serde_json::to_string(&bad).unwrap()).is_err());
        assert_eq!(read_sync(&c, true, &pack.id).unwrap(), saved);
    }

    #[test]
    fn review_save_is_atomic_and_survives_export_and_sync() {
        let mut a = open_in_memory().unwrap();
        ensure_builtin(&a).unwrap();
        let pack = snapshot(&a).unwrap().packs.remove(0);
        let id = format!("{}/{}", pack.id, pack.cards[0].id);
        a.execute("UPDATE sync_local SET value='1' WHERE key='capture'", [])
            .unwrap();
        let p = grade(&mut a, &id, Rating::Good, None).unwrap();
        assert_eq!(p.interval_days, 1);
        assert!(grade(&mut a, &id, Rating::Again, None).is_err());
        let n: i64 = a
            .query_row(
                "SELECT count(*) FROM sync_outbox WHERE entity='study_progress'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 1);
        let mut b = open_in_memory().unwrap();
        crate::services::transfer::import(&mut b, &crate::services::transfer::export(&a).unwrap())
            .unwrap();
        assert_eq!(snapshot(&b).unwrap().progress[0], p);
        let value = codec::read(&a, Entity::StudyProgress, &id)
            .unwrap()
            .unwrap();
        codec::apply(&b, Entity::StudyProgress, &id, false, &value).unwrap();
        assert_eq!(snapshot(&b).unwrap().progress[0], p);
        let failed = next(&id, Some(&p), Rating::Again, p.reviewed_at + 1);
        assert_eq!(
            (failed.streak, failed.interval_days, failed.lapses),
            (0, 0, 1)
        );
        assert_eq!(failed.due_at - failed.reviewed_at, 60_000);
    }

    #[test]
    fn rejects_invalid_packs_without_modifying_existing_pack() {
        let c = open_in_memory().unwrap();
        ensure_builtin(&c).unwrap();
        let mut p = snapshot(&c).unwrap().packs.remove(0);
        p.cards.push(p.cards[0].clone());
        assert!(import_pack(&c, &serde_json::to_string(&p).unwrap()).is_err());
        assert_eq!(snapshot(&c).unwrap().packs.len(), 1);
        assert!(apply_sync(&c, false, "bad", &serde_json::json!({})).is_err());
    }
}
