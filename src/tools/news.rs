use super::{
    error, http,
    types::{Hit, blocked, clean},
};
use anyhow::{Context, Result, ensure};
use chrono::DateTime;
use reqwest::Url;
use serde::Deserialize;

#[derive(Deserialize)]
struct Feed {
    channel: Channel,
}
#[derive(Deserialize)]
struct Channel {
    #[serde(default, rename = "item")]
    items: Vec<Item>,
}
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Item {
    title: String,
    link: String,
    pub_date: String,
    source: String,
}

fn parse(body: &str, q: &str) -> Result<Vec<Hit>> {
    ensure!(!blocked(body), "Akses berita dibatasi.");
    let feed: Feed = quick_xml::de::from_str(body).context("Format RSS tidak dikenali.")?;
    let keywords = q.to_lowercase();
    let keys = super::web::terms(&keywords);
    let mut rows = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for item in feed.channel.items.into_iter().take(100) {
        let Ok(mut link) = Url::parse(item.link.trim()) else {
            continue;
        };
        if http::domain(&link).is_err() {
            continue;
        }
        link.set_fragment(None);
        let mut title = clean(&item.title);
        let mut publisher = clean(&item.source);
        if let Some((name, source)) = title.rsplit_once(" - ")
            && (publisher.is_empty() || publisher == source)
        {
            publisher = source.to_owned();
            title = name.to_owned();
        }
        let lower = title.to_lowercase();
        if title.is_empty() || seen.contains(&lower) || seen.contains(link.as_str()) {
            continue;
        }
        seen.insert(lower.clone());
        seen.insert(link.to_string());
        let score = keys.iter().filter(|k| lower.contains(**k)).count();
        if !keys.is_empty() && score == 0 {
            continue;
        }
        let date = DateTime::parse_from_rfc2822(&item.pub_date)
            .or_else(|_| DateTime::parse_from_rfc3339(&item.pub_date))
            .ok();
        rows.push((
            score,
            date.map(|d| d.timestamp()),
            Hit {
                title: title.chars().take(250).collect(),
                url: link.to_string(),
                snippet: String::new(),
                publisher: Some(if publisher.is_empty() {
                    link.domain().unwrap().to_owned()
                } else {
                    publisher
                }),
                published: date.map(|d| d.to_rfc3339()),
            },
        ));
    }
    rows.sort_by_key(|(score, date, _)| std::cmp::Reverse((*score, *date)));
    Ok(rows.into_iter().take(5).map(|(_, _, hit)| hit).collect())
}

pub(super) async fn search(q: &str) -> Result<Vec<Hit>> {
    search_with(q, http::provider).await
}

async fn search_with(
    q: &str,
    mut load: impl AsyncFnMut(Url) -> Result<String>,
) -> Result<Vec<Hit>> {
    let urls = [
        Url::parse_with_params(
            "https://news.google.com/rss/search",
            &[("q", q), ("hl", "id"), ("gl", "ID"), ("ceid", "ID:id")],
        )?,
        Url::parse_with_params(
            "https://www.bing.com/news/search",
            &[("q", q), ("format", "rss"), ("mkt", "id-ID")],
        )?,
    ];
    let mut errors = vec![];
    for url in urls {
        match error::limit(5, load(url)).await.and_then(|s| parse(&s, q)) {
            Ok(items) if !items.is_empty() => return Ok(items),
            Ok(_) => {}
            Err(e) => errors.push(e.to_string()),
        }
    }
    ensure!(
        errors.len() < 2,
        "Google News dan Bing News gagal. {}",
        error::summary(errors)
    );
    Ok(vec![])
}

#[test]
fn rss_order_and_entities() {
    let body = r#"<rss><channel>
    <item><title>AI lama</title><link>https://example.org/old</link><pubDate>Thu, 01 Jan 2026 01:00:00 GMT</pubDate></item>
    <item><title>AI &amp; Rust - Kabar</title><link>https://example.org/new</link><source url="https://example.org">Kabar</source><pubDate>Fri, 02 Jan 2026 02:00:00 GMT</pubDate></item>
    <item><title>AI lama</title><link>https://example.org/duplicate</link></item>
    </channel></rss>"#;
    let hits = parse(body, "AI").unwrap();
    assert_eq!(hits.len(), 2);
    assert_eq!(hits[0].title, "AI & Rust");
    assert_eq!(hits[0].publisher.as_deref(), Some("Kabar"));
    assert!(hits[0].published.is_some());
    assert!(parse("<html/>", "AI").is_err());
}

#[tokio::test]
async fn news_fallback_and_empty_feed() {
    let hits=search_with("Rust", async |url| {
        if url.domain()==Some("news.google.com"){
            assert!(url.query_pairs().any(|(k,v)| k=="gl" && v=="ID"));
            return Err(error::status(403));
        }
        assert_eq!(url.domain(),Some("www.bing.com"));
        Ok("<rss><channel><item><title>Rust</title><link>https://example.org/</link></item></channel></rss>".into())
    }).await.unwrap();
    assert_eq!(hits.len(), 1);
    assert!(
        search_with("Rust", async |_| Ok("<rss><channel/></rss>".into()))
            .await
            .unwrap()
            .is_empty()
    );
    assert!(
        search_with("Rust", async |_| Err(error::status(429)))
            .await
            .unwrap_err()
            .to_string()
            .contains("429")
    );
}
