use super::{Hit, error, http, types};
use anyhow::{Result, ensure};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use reqwest::Url;
use rig::{completion::ToolDefinition, tool::Tool};
use scraper::{Html, Selector};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};
use tokio::sync::OnceCell;

pub struct Web {
    events: Option<crate::Events>,
    // Each Rig agent lives for a single user prompt. Concurrent calls share the lookup.
    queries: Mutex<HashMap<String, Arc<OnceCell<String>>>>,
}

impl Web {
    pub fn new(events: Option<crate::Events>) -> Self {
        Self {
            events,
            queries: Mutex::default(),
        }
    }
    fn notify(&self, msg: crate::Progress) {
        if let Some(tx) = &self.events {
            let _ = tx.send(msg);
        }
    }
}
impl Tool for Web {
    const NAME: &'static str = "web_search";
    type Error = std::io::Error;
    type Args = Value;
    type Output = String;
    async fn definition(&self, _: String) -> ToolDefinition {
        ToolDefinition {
            name: Self::NAME.into(),
            description: "Search public web sources. Use a standalone query with the full subject from context, expanding initials if known. Never send private details. Cite relevant results with their original URLs.".into(),
            parameters: json!({"type":"object","properties":{"query":{"type":"string"}},"required":["query"]}),
        }
    }
    async fn call(&self, args: Value) -> Result<String, Self::Error> {
        let q = types::clean(args["query"].as_str().unwrap_or(""));
        let key = q.to_lowercase();
        if q.len() > 512 || terms(&key).is_empty() {
            self.notify(crate::Progress::Tool(
                crate::Level::Warning,
                "Pencarian perlu topik yang lebih spesifik.".into(),
            ));
            return Ok("No search performed. Use a short query with the complete subject from conversation, not an initial or generic follow-up.".into());
        }
        let cache = self.queries.lock().unwrap().entry(key).or_default().clone();
        Ok(cache
            .get_or_init(|| async {
                self.notify(crate::Progress::Activity(format!("Mencari · {q}")));
                let (level, status, answer) = match search(&q).await {
                    Ok(hits) if hits.is_empty() => (
                        crate::Level::Info,
                        "Tidak ada hasil relevan".into(),
                        "No relevant results. Do not cite or repeat this search.".into(),
                    ),
                    Ok(hits) => (
                        crate::Level::Info,
                        format!("{} hasil web", hits.len()),
                        serde_json::to_string(&hits).unwrap(),
                    ),
                    Err(e) => (
                        crate::Level::Warning,
                        format!("Pencarian gagal · {e}"),
                        "Search unavailable. Do not claim web verification.".into(),
                    ),
                };
                self.notify(crate::Progress::Tool(level, format!("{status} · {q}")));
                answer
            })
            .await
            .clone())
    }
}

pub(super) fn terms(text: &str) -> Vec<&str> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|t| {
            t.chars().count() > 1
                && !matches!(
                    *t,
                    "profil"
                        | "profile"
                        | "biografi"
                        | "siapa"
                        | "tentang"
                        | "lebih"
                        | "deep"
                        | "lagi"
                        | "lengkap"
                        | "dan"
                        | "di"
                        | "yang"
                        | "the"
                        | "of"
                        | "untuk"
                        | "terbaru"
                        | "cari"
                        | "mendalam"
                )
        })
        .collect()
}

fn destination(link: &str) -> Option<Url> {
    let mut url = Url::parse("https://www.bing.com/").ok()?.join(link).ok()?;
    match url.domain()? {
        "bing.com" | "www.bing.com" => {
            let (_, value) = url.query_pairs().find(|(k, _)| k == "u")?;
            let bytes = URL_SAFE_NO_PAD
                .decode(value.strip_prefix("a1")?.trim_end_matches('='))
                .ok()?;
            url = Url::parse(std::str::from_utf8(&bytes).ok()?).ok()?;
        }
        "duckduckgo.com" | "html.duckduckgo.com" => {
            let (_, value) = url.query_pairs().find(|(k, _)| k == "uddg")?;
            url = Url::parse(&value).ok()?;
        }
        _ => {}
    }
    http::domain(&url).ok()?;
    url.set_fragment(None);
    Some(url)
}

fn parse(html: &str, q: &str) -> Vec<Hit> {
    let query = q.to_lowercase();
    let keywords = terms(&query);
    let doc = Html::parse_document(html);
    let item = Selector::parse(".b_algo,.result").unwrap();
    let anchor = Selector::parse("h2 a[href],a.result__a[href]").unwrap();
    let snippet = Selector::parse("p,.result__snippet").unwrap();
    let clean = |el: scraper::ElementRef<'_>| {
        el.text()
            .flat_map(str::split_whitespace)
            .collect::<Vec<_>>()
            .join(" ")
    };
    let mut hits = Vec::new();
    for el in doc.select(&item).take(30) {
        let Some(a) = el.select(&anchor).next() else {
            continue;
        };
        let Some(url) = a.attr("href").and_then(destination) else {
            continue;
        };
        if url.as_str().len() > 550
            || hits
                .iter()
                .any(|(_, h): &(usize, Hit)| h.url == url.as_str())
        {
            continue;
        }
        let title: String = clean(a).chars().take(160).collect();
        let snippet: String = el
            .select(&snippet)
            .next()
            .map(clean)
            .unwrap_or_default()
            .chars()
            .take(350)
            .collect();
        let title = types::clean(&title);
        let snippet = types::clean(&snippet);
        let text = format!("{title} {snippet}").to_lowercase();
        let words = terms(&text);
        let score = keywords.iter().filter(|t| words.contains(t)).count();
        if title.is_empty() || score == 0 || score * 2 < keywords.len() {
            continue;
        }
        let title_lower = title.to_lowercase();
        if hits
            .iter()
            .any(|(_, h)| h.title.to_lowercase() == title_lower)
        {
            continue;
        }
        let heading = terms(&title_lower);
        let rank = score + keywords.iter().filter(|t| heading.contains(t)).count() * 2;
        hits.push((
            rank,
            Hit {
                title,
                snippet,
                publisher: None,
                published: None,
                url: url.to_string(),
            },
        ));
    }
    hits.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
    hits.into_iter().take(5).map(|(_, hit)| hit).collect()
}

pub(super) async fn search(q: &str) -> Result<Vec<Hit>> {
    ensure!(
        !terms(&q.to_lowercase()).is_empty(),
        "Gunakan topik yang lebih spesifik."
    );
    search_with(q, http::provider).await
}

async fn search_with(
    q: &str,
    mut load: impl AsyncFnMut(Url) -> Result<String>,
) -> Result<Vec<Hit>> {
    let mut reached = false;
    let mut errors = vec![];
    for engine in [
        "https://www.bing.com/search",
        "https://html.duckduckgo.com/html/",
    ] {
        let url = Url::parse_with_params(engine, &[("q", q)])?;
        match error::limit(5, load(url)).await {
            Err(e) => errors.push(e.to_string()),
            Ok(body) if types::blocked(&body) => {
                errors.push("Verifikasi CAPTCHA diperlukan.".into())
            }
            Ok(body) => {
                let hits = parse(&body, q);
                if !hits.is_empty() {
                    return Ok(hits);
                }
                reached |= body.contains("b_algo")
                    || body.contains("result__")
                    || body.contains("b_no")
                    || body.contains("no-results");
                errors.push("Format hasil tidak dikenali.".into());
            }
        }
    }
    ensure!(
        reached,
        "Bing dan DuckDuckGo gagal. {}",
        error::summary(errors)
    );
    Ok(vec![])
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn irrelevant_bing_results_trigger_second_engine() {
        let mut hosts = vec![];
        let hits=search_with("B.J. Habibie",async |url| {
            hosts.push(url.host_str().unwrap().to_owned());
            assert_eq!(url.query_pairs().next().unwrap().1,"B.J. Habibie");
            Ok(if hosts.len()==1 {
                r#"<li class="b_algo"><h2><a href="https://example.org/">Huruf B</a></h2></li>"#
            } else {
                r#"<div class="result"><a class="result__a" href="https://example.org/bio">Habibie</a></div>"#
            }.to_owned())
        }).await.unwrap();
        assert_eq!(hosts, ["www.bing.com", "html.duckduckgo.com"]);
        assert_eq!(hits[0].title, "Habibie");
        assert!(
            search_with("Habibie", async |_| anyhow::bail!("offline"))
                .await
                .is_err()
        );
        assert!(
            search_with("Habibie", async |_| Ok("<div class='b_no'></div>".into()))
                .await
                .unwrap()
                .is_empty()
        );
    }
    #[tokio::test]
    async fn reuse_lookup_and_reject_vague_followup() {
        let web = Web::new(None);
        web.queries.lock().unwrap().insert(
            "b.j. habibie".into(),
            Arc::new(OnceCell::new_with(Some("cached".into()))),
        );
        assert_eq!(
            web.call(json!({"query":"B.J.  Habibie "})).await.unwrap(),
            "cached"
        );
        let vague = web.call(json!({"query":"lebih deep lagi"})).await.unwrap();
        assert!(vague.starts_with("No search performed"));
    }

    #[test]
    fn habibie_keeps_subject_and_source() {
        let link = URL_SAFE_NO_PAD.encode("https://example.org/bio");
        let html = format!(
            r#"<li class="b_algo"><h2><a href="https://other.org/">B</a></h2><p>Profil huruf B</p></li>
        <li class="b_algo"><h2><a href="https://www.bing.com/ck/a?u=a1{link}">B.J. Habibie</a></h2><p>Presiden ketiga</p></li>
        <li class="b_algo"><h2><a href="https://example.org/bio#about">Habibie</a></h2></li>"#
        );
        let hits = parse(&html, "profil B.J. Habibie");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].snippet, "Presiden ketiga");
        assert_eq!(hits[0].url, "https://example.org/bio");
        assert!(terms("lebih deep lagi").is_empty());
    }
    #[test]
    fn fallback_links() {
        let hits = parse(
            r#"<div class="result"><a class="result__a" href="//duckduckgo.com/l/?uddg=https%3A%2F%2Fexample.org%2F">Habibie</a><a class="result__snippet">Pesawat</a></div>"#,
            "Habibie",
        );
        assert_eq!(hits[0].url, "https://example.org/");
        assert_eq!(hits[0].snippet, "Pesawat");
        assert!(destination("javascript:void(0)").is_none());
    }
}
