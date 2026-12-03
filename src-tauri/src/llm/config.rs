//! LLM configuration from environment variables and `.env` files.
//!
//! Precedence: process environment > `app_config_dir/.env` > project root
//! `.env` (debug builds only). Empty values count as unset. The API key is
//! never stored in the database, logged or exported.

use std::collections::HashMap;
use std::fmt;
use std::path::Path;

use serde::Serialize;

use super::LlmError;

pub const ENABLED: &str = "GRINDLOG_LLM_ENABLED";
pub const BASE_URL: &str = "GRINDLOG_LLM_BASE_URL";
pub const MODEL: &str = "GRINDLOG_LLM_MODEL";
pub const API_KEY: &str = "GRINDLOG_LLM_API_KEY";
pub const TIMEOUT_SECS: &str = "GRINDLOG_LLM_TIMEOUT_SECS";
pub const MAX_CALLS_PER_DAY: &str = "GRINDLOG_LLM_MAX_CALLS_PER_DAY";

/// Defaults mirror `.env.example`.
pub const DEFAULT_BASE_URL: &str = "https://api.deepseek.com";
pub const DEFAULT_MODEL: &str = "deepseek-v4.1-flash";
pub const DEFAULT_TIMEOUT_SECS: u64 = 20;
pub const DEFAULT_MAX_CALLS_PER_DAY: u32 = 200;
const MAX_TIMEOUT_SECS: u64 = 120;

#[derive(Clone)]
pub struct LlmConfig {
    pub enabled: bool,
    pub base_url: String,
    pub model: String,
    api_key: Option<String>,
    pub timeout_secs: u64,
    pub max_calls_per_day: u32,
}

impl fmt::Debug for LlmConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LlmConfig")
            .field("enabled", &self.enabled)
            .field("base_url", &self.base_url)
            .field("model", &self.model)
            .field("api_key", &self.api_key.as_ref().map(|_| "<redacted>"))
            .field("timeout_secs", &self.timeout_secs)
            .field("max_calls_per_day", &self.max_calls_per_day)
            .finish()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum LlmState {
    /// `GRINDLOG_LLM_ENABLED` is false: no network access at all.
    Disabled,
    /// Enabled but missing an API key or a usable base URL.
    Unconfigured,
    Ready,
}

/// Read-only summary for the settings page. Never contains the key.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LlmStatus {
    pub state: LlmState,
    pub base_url: String,
    pub model: String,
    pub max_calls_per_day: u32,
    pub calls_today: u32,
}

fn non_empty(v: String) -> Option<String> {
    let t = v.trim();
    (!t.is_empty()).then(|| t.to_string())
}

fn read_env_file(path: &Path) -> Option<HashMap<String, String>> {
    let iter = dotenvy::from_path_iter(path).ok()?;
    Some(iter.filter_map(Result::ok).collect())
}

/// First non-empty value: `env`, then each file layer in order.
fn chain(
    env: impl Fn(&str) -> Option<String>,
    layers: Vec<HashMap<String, String>>,
) -> impl Fn(&str) -> Option<String> {
    move |key| {
        env(key).and_then(non_empty).or_else(|| {
            layers
                .iter()
                .find_map(|l| l.get(key).cloned().and_then(non_empty))
        })
    }
}

fn parse_enabled(v: &str) -> bool {
    // Anything unrecognised disables: a typo must never turn networking on.
    matches!(
        v.trim().to_ascii_lowercase().as_str(),
        "true" | "1" | "yes" | "on"
    )
}

impl LlmConfig {
    /// Load from the process environment and the `.env` files.
    pub fn load(config_dir: Option<&Path>) -> Self {
        let mut files = Vec::new();
        if let Some(dir) = config_dir {
            files.push(dir.join(".env"));
        }
        #[cfg(debug_assertions)]
        files.push(Path::new(env!("CARGO_MANIFEST_DIR")).join("../.env"));
        let layers = files.iter().filter_map(|p| read_env_file(p)).collect();
        Self::from_lookup(chain(|k| std::env::var(k).ok(), layers))
    }

    pub fn from_lookup(get: impl Fn(&str) -> Option<String>) -> Self {
        Self {
            enabled: get(ENABLED).is_none_or(|v| parse_enabled(&v)),
            base_url: get(BASE_URL)
                .unwrap_or_else(|| DEFAULT_BASE_URL.into())
                .trim_end_matches('/')
                .to_string(),
            model: get(MODEL).unwrap_or_else(|| DEFAULT_MODEL.into()),
            api_key: get(API_KEY),
            timeout_secs: get(TIMEOUT_SECS)
                .and_then(|v| v.parse().ok())
                .unwrap_or(DEFAULT_TIMEOUT_SECS)
                .clamp(1, MAX_TIMEOUT_SECS),
            max_calls_per_day: get(MAX_CALLS_PER_DAY)
                .and_then(|v| v.parse().ok())
                .unwrap_or(DEFAULT_MAX_CALLS_PER_DAY),
        }
    }

    pub fn state(&self) -> LlmState {
        let url_ok = self.base_url.starts_with("https://") || self.base_url.starts_with("http://");
        if !self.enabled {
            LlmState::Disabled
        } else if self.api_key.is_none() || !url_ok || self.model.is_empty() {
            LlmState::Unconfigured
        } else {
            LlmState::Ready
        }
    }

    /// The key, only when the client is allowed to make requests.
    pub(crate) fn usable_key(&self) -> Result<&str, LlmError> {
        match self.state() {
            LlmState::Disabled => Err(LlmError::Unavailable("disabled")),
            LlmState::Unconfigured => Err(LlmError::Unavailable("not configured")),
            LlmState::Ready => Ok(self.api_key.as_deref().unwrap_or_default()),
        }
    }

    pub fn status(&self, calls_today: u32) -> LlmStatus {
        LlmStatus {
            state: self.state(),
            base_url: self.base_url.clone(),
            model: self.model.clone(),
            max_calls_per_day: self.max_calls_per_day,
            calls_today,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn defaults_without_key_are_unconfigured() {
        let c = LlmConfig::from_lookup(|_| None);
        assert!(c.enabled);
        assert_eq!(c.base_url, DEFAULT_BASE_URL);
        assert_eq!(c.timeout_secs, DEFAULT_TIMEOUT_SECS);
        assert_eq!(c.max_calls_per_day, DEFAULT_MAX_CALLS_PER_DAY);
        assert_eq!(c.state(), LlmState::Unconfigured);
        assert!(matches!(c.usable_key(), Err(LlmError::Unavailable(_))));
    }

    #[test]
    fn env_beats_config_dir_beats_project_root() {
        let app = map(&[(API_KEY, "app-key"), (MODEL, "app-model"), (BASE_URL, "")]);
        let root = map(&[
            (MODEL, "root-model"),
            (BASE_URL, "http://localhost:11434/v1/"),
        ]);
        let get = chain(
            |k| (k == API_KEY).then(|| "env-key".to_string()),
            vec![app, root],
        );
        let c = LlmConfig::from_lookup(get);
        assert_eq!(c.usable_key().unwrap(), "env-key");
        assert_eq!(c.model, "app-model");
        // Empty in the higher layer falls through; trailing slash trimmed.
        assert_eq!(c.base_url, "http://localhost:11434/v1");
        assert_eq!(c.state(), LlmState::Ready);
    }

    #[test]
    fn enabled_flag_only_accepts_explicit_truthy_values() {
        for (v, want) in [
            ("false", false),
            ("0", false),
            ("ture", false),
            ("TRUE", true),
            ("on", true),
        ] {
            let c = LlmConfig::from_lookup(|k| match k {
                ENABLED => Some(v.into()),
                API_KEY => Some("k".into()),
                _ => None,
            });
            assert_eq!(c.enabled, want, "{v}");
        }
        let off = LlmConfig::from_lookup(|k| match k {
            ENABLED => Some("false".into()),
            API_KEY => Some("k".into()),
            _ => None,
        });
        assert_eq!(off.state(), LlmState::Disabled);
    }

    #[test]
    fn numbers_fall_back_and_clamp() {
        let c = LlmConfig::from_lookup(|k| match k {
            TIMEOUT_SECS => Some("9999".into()),
            MAX_CALLS_PER_DAY => Some("abc".into()),
            _ => None,
        });
        assert_eq!(c.timeout_secs, MAX_TIMEOUT_SECS);
        assert_eq!(c.max_calls_per_day, DEFAULT_MAX_CALLS_PER_DAY);
    }

    #[test]
    fn debug_output_redacts_the_key() {
        let c = LlmConfig::from_lookup(|k| (k == API_KEY).then(|| "sk-secret".to_string()));
        let s = format!("{c:?}");
        assert!(!s.contains("sk-secret"));
        assert!(s.contains("<redacted>"));
        let status = serde_json::to_string(&c.status(0)).unwrap();
        assert!(!status.contains("sk-secret"));
    }

    #[test]
    fn reads_dotenv_files() {
        let dir = std::env::temp_dir().join(format!("grindlog-llm-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join(".env"),
            "# comment\nGRINDLOG_LLM_MODEL=file-model\nGRINDLOG_LLM_API_KEY=\n",
        )
        .unwrap();
        let layer = read_env_file(&dir.join(".env")).unwrap();
        let c = LlmConfig::from_lookup(chain(|_| None, vec![layer]));
        assert_eq!(c.model, "file-model");
        assert_eq!(c.state(), LlmState::Unconfigured);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
