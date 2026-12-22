use super::{browse::Article, finance::Quote};
use anyhow::{Result, ensure};
use serde::Serialize;

#[derive(Debug, Serialize, Clone)]
pub struct Hit {
    pub title: String,
    pub url: String,
    pub snippet: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub publisher: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub published: Option<String>,
}
impl Hit {
    pub fn description(&self) -> String {
        [
            self.publisher.as_deref(),
            self.published.as_deref(),
            Some(&self.snippet),
        ]
        .into_iter()
        .flatten()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
    }
}
#[derive(Serialize)]
#[serde(untagged)]
pub(super) enum Output {
    Hits(Vec<Hit>),
    Quote(Quote),
    Article(Article),
}

pub(super) fn clean(s: &str) -> String {
    s.split_whitespace()
        .map(|v| v.chars().filter(|c| !c.is_control()).collect::<String>())
        .collect::<Vec<_>>()
        .join(" ")
}
pub(super) fn query(s: &str) -> Result<String> {
    let q = clean(s);
    ensure!(
        !q.is_empty() && q.len() <= 512,
        "Masukkan topik yang singkat dan spesifik."
    );
    Ok(q)
}
pub(super) fn blocked(html: &str) -> bool {
    let lower = html.to_ascii_lowercase();
    [
        "verify you are human",
        "unusual traffic",
        "cf-chl-",
        "<title>captcha",
        "anomaly-modal",
        "<title>just a moment",
    ]
    .iter()
    .any(|x| lower.contains(x))
}
