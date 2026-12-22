use super::{
    http,
    types::{blocked, clean},
};
use anyhow::{Result, ensure};
use reqwest::Url;
use scraper::{ElementRef, Html, Selector};
use serde::Serialize;

#[derive(Serialize)]
pub(super) struct Article {
    pub title: String,
    pub domain: String,
    pub url: String,
    pub text: String,
}
fn extract(url: &Url, body: &str) -> Result<Article> {
    ensure!(!blocked(body), "Halaman meminta verifikasi CAPTCHA.");
    let doc = Html::parse_document(body);
    let select = |s: &str| Selector::parse(s).unwrap();
    let first = |s: &str| doc.select(&select(s)).next();
    let domain = http::domain(url)?.to_owned();
    let title = first("title")
        .or_else(|| first("h1"))
        .map(|e| clean(&e.text().collect::<String>()))
        .unwrap_or_else(|| domain.clone());
    let root = first("article")
        .or_else(|| first("main, [role=main]"))
        .unwrap_or_else(|| doc.root_element());
    ensure!(
        first("input[type=password]").is_none() || first("article").is_some(),
        "Halaman memerlukan login."
    );
    let excluded = select(
        "nav,footer,aside,script,style,noscript,form,iframe,button,svg,[hidden],[aria-hidden=true],[role=navigation],.ad,.ads,.advertisement,.sponsored,.cookie-banner",
    );
    let mut seen = std::collections::HashSet::new();
    let mut lines = vec![];
    let mut size = 0;
    for el in root.select(&select("h1,h2,h3,p,li,blockquote,pre")) {
        let text = el
            .descendants()
            .filter_map(|node| {
                let t = node.value().as_text()?;
                if node
                    .ancestors()
                    .filter_map(ElementRef::wrap)
                    .any(|e| excluded.matches(&e))
                {
                    return None;
                }
                Some(t.as_ref())
            })
            .collect::<Vec<&str>>()
            .join(" ");
        let line = clean(&text);
        if !line.is_empty() && seen.insert(line.clone()) {
            size += line.len();
            lines.push(line);
            if size >= 12000 {
                break;
            }
        }
    }
    ensure!(
        !lines.is_empty() && lines.iter().any(|s| s != &title),
        "Teks artikel tidak ditemukan. Situs mungkin memerlukan JavaScript atau login."
    );
    let text = lines.join("\n\n").chars().take(6000).collect::<String>();
    ensure!(
        ![
            "enable javascript",
            "javascript is required",
            "aktifkan javascript"
        ]
        .iter()
        .any(|s| text.len() < 500 && text.to_lowercase().contains(s)),
        "Situs memerlukan JavaScript."
    );
    Ok(Article {
        title: title.chars().take(200).collect(),
        domain,
        url: url.to_string(),
        text,
    })
}
pub(super) async fn read(raw: &str) -> Result<Article> {
    let url = Url::parse(raw.trim())?;
    let (url, body) = http::page(url).await?;
    extract(&url, &body)
}
#[test]
fn article_only() {
    let url = Url::parse("https://example.org").unwrap();
    let a=extract(&url,"<title>Judul</title><p>Outside</p><article><p>Isi <script>x</script> artikel</p><p>Isi artikel</p><aside><p>Ad</p></aside></article>").unwrap();
    assert_eq!(a.text, "Isi artikel");
    for body in [
        "<script>app()</script>",
        "<title>CAPTCHA</title><p>oops</p>",
        "<input type=password><p>login</p>",
    ] {
        assert!(extract(&url, body).is_err());
    }
}
