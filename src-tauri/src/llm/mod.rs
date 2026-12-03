//! Optional LLM client (OpenAI Chat Completions protocol, default DeepSeek).
//!
//! Blocking by design: it is only called from the job worker thread. When the
//! client is disabled, unconfigured or over its daily quota, calls return
//! [`LlmError::Unavailable`] / [`LlmError::QuotaExceeded`] and handlers fall
//! back to local rules. Only topic names, problem ids and titles are ever
//! sent; notes never leave the machine.

// The first handler (`classify_problem`) lands in the next commit.
#![cfg_attr(not(test), allow(dead_code))]

pub mod config;
pub mod prompt;

use std::sync::OnceLock;
use std::time::Duration;

use reqwest::blocking::Client;
use rusqlite::Connection;
use serde_json::{Value, json};

pub use config::{LlmConfig, LlmStatus};

use crate::db;
use crate::error::AppError;

pub const CALLS_DAY_KEY: &str = "llm_calls_day";
pub const CALLS_COUNT_KEY: &str = "llm_calls_count";
const ERROR_BODY_LIMIT: usize = 200;

#[derive(Debug, thiserror::Error)]
pub enum LlmError {
    #[error("llm unavailable: {0}")]
    Unavailable(&'static str),
    #[error("daily llm call limit reached")]
    QuotaExceeded,
    #[error("llm request failed: {0}")]
    Request(String),
    #[error("llm returned an invalid response: {0}")]
    BadResponse(String),
    #[error(transparent)]
    App(#[from] AppError),
}

impl LlmError {
    /// Whether a handler should use its local fallback instead of retrying.
    pub fn is_fallback(&self) -> bool {
        matches!(self, Self::Unavailable(_) | Self::QuotaExceeded)
    }
}

pub struct LlmClient {
    config: LlmConfig,
    /// Built on first use, inside the worker thread.
    http: OnceLock<Result<Client, String>>,
}

impl LlmClient {
    pub fn new(config: LlmConfig) -> Self {
        Self {
            config,
            http: OnceLock::new(),
        }
    }

    pub fn config(&self) -> &LlmConfig {
        &self.config
    }

    /// One chat completion at temperature 0 that must return a JSON object.
    /// Counts against the daily quota of logical day `day`.
    pub fn chat_json(
        &self,
        conn: &Connection,
        day: &str,
        system: &str,
        user: &str,
    ) -> Result<Value, LlmError> {
        let key = self.config.usable_key()?;
        if !take_quota(conn, day, self.config.max_calls_per_day)? {
            return Err(LlmError::QuotaExceeded);
        }
        let http = self
            .http
            .get_or_init(|| {
                Client::builder()
                    .timeout(Duration::from_secs(self.config.timeout_secs))
                    .build()
                    .map_err(|e| e.to_string())
            })
            .as_ref()
            .map_err(|e| LlmError::Request(e.clone()))?;
        let resp = http
            .post(endpoint(&self.config.base_url))
            .bearer_auth(key)
            .json(&request_body(&self.config.model, system, user))
            .send()
            .map_err(|e| LlmError::Request(e.without_url().to_string()))?;
        let status = resp.status();
        if !status.is_success() {
            let body = resp.text().unwrap_or_default();
            return Err(LlmError::Request(format!(
                "HTTP {}: {}",
                status.as_u16(),
                truncate(&body, ERROR_BODY_LIMIT)
            )));
        }
        let v: Value = resp
            .json()
            .map_err(|e| LlmError::BadResponse(e.without_url().to_string()))?;
        parse_completion(&v)
    }
}

/// Reserve one call for `day`; the counter resets on a new logical day.
pub fn take_quota(conn: &Connection, day: &str, max: u32) -> Result<bool, AppError> {
    let used = calls_today(conn, day)?;
    if used >= max {
        return Ok(false);
    }
    db::set_meta(conn, CALLS_DAY_KEY, day)?;
    db::set_meta(conn, CALLS_COUNT_KEY, &(used + 1).to_string())?;
    Ok(true)
}

pub fn calls_today(conn: &Connection, day: &str) -> Result<u32, AppError> {
    if db::get_meta(conn, CALLS_DAY_KEY)?.as_deref() != Some(day) {
        return Ok(0);
    }
    Ok(db::get_meta(conn, CALLS_COUNT_KEY)?
        .and_then(|v| v.parse().ok())
        .unwrap_or(0))
}

fn endpoint(base_url: &str) -> String {
    format!("{}/chat/completions", base_url.trim_end_matches('/'))
}

fn request_body(model: &str, system: &str, user: &str) -> Value {
    json!({
        "model": model,
        "temperature": 0,
        "response_format": { "type": "json_object" },
        "messages": [
            { "role": "system", "content": system },
            { "role": "user", "content": user },
        ],
    })
}

fn truncate(s: &str, max: usize) -> String {
    match s.char_indices().nth(max) {
        Some((i, _)) => format!("{}…", &s[..i]),
        None => s.to_string(),
    }
}

fn parse_completion(v: &Value) -> Result<Value, LlmError> {
    let content = v
        .pointer("/choices/0/message/content")
        .and_then(Value::as_str)
        .ok_or_else(|| LlmError::BadResponse("missing message content".into()))?;
    extract_json(content)
}

/// Parse a JSON object, tolerating code fences or text around it.
fn extract_json(content: &str) -> Result<Value, LlmError> {
    let t = content.trim();
    let slice = match (t.find('{'), t.rfind('}')) {
        (Some(a), Some(b)) if a < b => &t[a..=b],
        _ => return Err(LlmError::BadResponse("no JSON object".into())),
    };
    match serde_json::from_str::<Value>(slice) {
        Ok(v @ Value::Object(_)) => Ok(v),
        Ok(_) => Err(LlmError::BadResponse("not a JSON object".into())),
        Err(e) => Err(LlmError::BadResponse(e.to_string())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::open_in_memory;

    #[test]
    fn quota_counts_per_logical_day() {
        let conn = open_in_memory().unwrap();
        assert!(take_quota(&conn, "2026-12-03", 2).unwrap());
        assert!(take_quota(&conn, "2026-12-03", 2).unwrap());
        assert!(!take_quota(&conn, "2026-12-03", 2).unwrap());
        assert_eq!(calls_today(&conn, "2026-12-03").unwrap(), 2);
        assert_eq!(calls_today(&conn, "2026-12-04").unwrap(), 0);
        assert!(take_quota(&conn, "2026-12-04", 2).unwrap());
        assert_eq!(calls_today(&conn, "2026-12-04").unwrap(), 1);
    }

    #[test]
    fn unavailable_client_never_touches_quota_or_network() {
        let conn = open_in_memory().unwrap();
        let client = LlmClient::new(LlmConfig::from_lookup(|_| None));
        let err = client.chat_json(&conn, "2026-12-03", "s", "u").unwrap_err();
        assert!(err.is_fallback());
        assert_eq!(calls_today(&conn, "2026-12-03").unwrap(), 0);
    }

    #[test]
    fn exhausted_quota_falls_back() {
        let conn = open_in_memory().unwrap();
        let client = LlmClient::new(LlmConfig::from_lookup(|k| match k {
            config::API_KEY => Some("k".into()),
            config::MAX_CALLS_PER_DAY => Some("0".into()),
            _ => None,
        }));
        let err = client.chat_json(&conn, "2026-12-03", "s", "u").unwrap_err();
        assert!(matches!(err, LlmError::QuotaExceeded));
    }

    #[test]
    fn request_shape() {
        assert_eq!(
            endpoint("https://api.deepseek.com/"),
            "https://api.deepseek.com/chat/completions"
        );
        let body = request_body("m", "sys", "usr");
        assert_eq!(body["temperature"], 0);
        assert_eq!(body["messages"][1]["content"], "usr");
    }

    #[test]
    fn parses_completion_content() {
        let v = json!({"choices": [{"message": {"content":
            "```json\n{\"primary\":\"链表\",\"secondary\":null,\"confidence\":0.9}\n```"}}]});
        let out = parse_completion(&v).unwrap();
        assert_eq!(out["primary"], "链表");
        assert!(parse_completion(&json!({"choices": []})).is_err());
        assert!(extract_json("[1, 2]").is_err());
        assert!(extract_json("sorry").is_err());
    }

    #[test]
    fn truncates_on_char_boundary() {
        assert_eq!(truncate("错误信息很长", 2), "错误…");
        assert_eq!(truncate("ok", 5), "ok");
    }
}
