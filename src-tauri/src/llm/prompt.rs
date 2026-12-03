//! Versioned prompt templates, embedded from `docs/prompts/*.md`.
//!
//! Each template has a `## System` and a `## User` section whose first fenced
//! block is the text sent to the model. `{{name}}` placeholders are filled by
//! [`Prompt::render_user`]. Changing a template requires a new version file,
//! so the job `input_hash` (which includes [`Prompt::version`]) changes too.

use std::sync::OnceLock;

#[derive(Debug)]
pub struct Prompt {
    /// e.g. `lc-classify.v1`; stored as `prompt_version`.
    pub version: &'static str,
    pub system: String,
    user: String,
}

impl Prompt {
    fn parse(version: &'static str, src: &str) -> Option<Self> {
        Some(Self {
            version,
            system: fenced_block(src, "## System")?,
            user: fenced_block(src, "## User")?,
        })
    }

    pub fn render_user(&self, vars: &[(&str, &str)]) -> String {
        vars.iter().fold(self.user.clone(), |acc, (k, v)| {
            acc.replace(&format!("{{{{{k}}}}}"), v)
        })
    }
}

/// First fenced code block after the given heading line.
fn fenced_block(src: &str, heading: &str) -> Option<String> {
    let mut lines = src.lines().skip_while(|l| l.trim() != heading).skip(1);
    lines.find(|l| l.trim_start().starts_with("```"))?;
    let body: Vec<&str> = lines
        .take_while(|l| !l.trim_start().starts_with("```"))
        .collect();
    let text = body.join("\n").trim().to_string();
    (!text.is_empty()).then_some(text)
}

const LC_CLASSIFY_SRC: &str = include_str!("../../../docs/prompts/lc-classify.v1.md");

pub fn lc_classify() -> &'static Prompt {
    static P: OnceLock<Prompt> = OnceLock::new();
    P.get_or_init(|| {
        Prompt::parse("lc-classify.v1", LC_CLASSIFY_SRC)
            .expect("lc-classify.v1.md must have System and User blocks")
    })
}

const BAGU_NORMALIZE_SRC: &str = include_str!("../../../docs/prompts/bagu-normalize.v1.md");

pub fn bagu_normalize() -> &'static Prompt {
    static P: OnceLock<Prompt> = OnceLock::new();
    P.get_or_init(|| {
        Prompt::parse("bagu-normalize.v1", BAGU_NORMALIZE_SRC)
            .expect("bagu-normalize.v1.md must have System and User blocks")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lc_classify_template_parses_and_renders() {
        let p = lc_classify();
        assert_eq!(p.version, "lc-classify.v1");
        assert!(p.system.contains("JSON"));
        let user = p.render_user(&[
            ("frontend_id", "704"),
            ("title", "二分查找"),
            ("patterns", "二分查找、链表"),
        ]);
        assert!(user.contains("题号：704"));
        assert!(user.contains("题名：二分查找"));
        assert!(!user.contains("{{"));
    }

    #[test]
    fn missing_section_is_rejected() {
        assert!(Prompt::parse("x", "## System\n```\nhi\n```\n").is_none());
    }
}
