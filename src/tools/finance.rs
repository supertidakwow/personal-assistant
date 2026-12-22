use super::{error, http, types::clean};
use anyhow::{Context, Result, ensure};
use reqwest::Url;
use serde::Serialize;
use serde_json::Value;

#[derive(Serialize, Debug)]
pub(super) struct Quote {
    symbol: String,
    name: String,
    price: f64,
    currency: String,
    change: Option<f64>,
    change_percent: Option<f64>,
    updated: Option<String>,
}
impl Quote {
    pub fn summary(&self) -> String {
        let value =
            |v: Option<f64>, unit: &str| v.map_or("n/a".into(), |n| format!("{n:+.2}{unit}"));
        format!(
            "{} · {}\nHarga terakhir   {} {}\nPerubahan        {} ({})\nPembaruan        {}\nYahoo Finance · Data bisa tertunda.",
            self.symbol,
            self.name,
            self.price,
            self.currency,
            value(self.change, ""),
            value(self.change_percent, "%"),
            self.updated.as_deref().unwrap_or("n/a")
        )
    }
}
fn symbol(raw: &str) -> Result<String> {
    let input = raw.trim().to_uppercase();
    let s = match input.as_str() {
        "IHSG" => "^JKSE",
        "NASDAQ" => "^IXIC",
        "DJI" | "DOW" => "^DJI",
        "S&P500" | "S&P 500" => "^GSPC",
        s => s,
    };
    ensure!(
        s.len() <= 32
            && s.chars().any(|c| c.is_ascii_alphanumeric())
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || ".^-=".contains(c)),
        "Gunakan simbol seperti IHSG, BBCA.JK, BTC-USD atau USDIDR=X."
    );
    Ok(s.into())
}
fn parse(body: &str) -> Result<Quote> {
    let data: Value = serde_json::from_str(body).context("Format harga tidak dikenali.")?;
    let meta = &data["chart"]["result"][0]["meta"];
    ensure!(
        !meta.is_null(),
        "Simbol tidak ditemukan atau data tidak tersedia."
    );
    let price = meta["regularMarketPrice"]
        .as_f64()
        .context("Harga terakhir tidak tersedia.")?;
    let previous = meta["previousClose"]
        .as_f64()
        .or_else(|| meta["chartPreviousClose"].as_f64());
    let symbol = meta["symbol"].as_str().context("Simbol tidak tersedia.")?;
    Ok(Quote {
        symbol: clean(symbol),
        name: clean(
            meta["longName"]
                .as_str()
                .or_else(|| meta["shortName"].as_str())
                .unwrap_or(symbol),
        ),
        price,
        currency: clean(meta["currency"].as_str().unwrap_or("n/a")),
        change: previous.map(|p| price - p),
        change_percent: previous
            .filter(|&p| p != 0.)
            .map(|p| 100. * (price - p) / p),
        updated: meta["regularMarketTime"]
            .as_i64()
            .and_then(|ts| chrono::DateTime::from_timestamp(ts, 0))
            .map(|dt| dt.with_timezone(&chrono::Local).to_rfc3339()),
    })
}
pub(super) async fn lookup(raw: &str) -> Result<Quote> {
    lookup_with(raw, http::provider).await
}
async fn lookup_with(raw: &str, mut load: impl AsyncFnMut(Url) -> Result<String>) -> Result<Quote> {
    let ticker = symbol(raw)?;
    let mut errors = vec![];
    for server in ["query1", "query2"] {
        let mut url = Url::parse(&format!(
            "https://{server}.finance.yahoo.com/v8/finance/chart/"
        ))?;
        url.path_segments_mut()
            .unwrap()
            .pop_if_empty()
            .push(&ticker);
        url.set_query(Some("range=1d&interval=1d"));
        match error::limit(5, load(url)).await.and_then(|s| parse(&s)) {
            Ok(q) => return Ok(q),
            Err(e) => errors.push(e.to_string()),
        }
    }
    anyhow::bail!("Harga {ticker} tidak tersedia. {}", error::summary(errors))
}
#[test]
fn prices() {
    assert_eq!(symbol("ihsg").unwrap(), "^JKSE");
    assert_eq!(symbol("S&P 500").unwrap(), "^GSPC");
    for s in ["BBCA.JK", "BTC-USD", "USDIDR=X", "AAPL"] {
        assert_eq!(symbol(s).unwrap(), s)
    }
    assert!(symbol("../foo").is_err());
    let q=parse(r#"{"chart":{"result":[{"meta":{"symbol":"BBCA.JK","regularMarketPrice":105,"chartPreviousClose":100,"regularMarketTime":100}}]}}"#).unwrap();
    assert_eq!(q.change_percent, Some(5.));
    assert!(q.updated.is_some());
    assert!(parse("{}").is_err());
    assert!(parse("invalid").is_err());
}

#[tokio::test]
async fn quote_uses_fallback_without_fabricating_missing_fields() {
    let q = lookup_with("IHSG", async |url| {
        if url.domain() == Some("query1.finance.yahoo.com") {
            return Err(error::status(503));
        }
        assert_eq!(url.domain(), Some("query2.finance.yahoo.com"));
        Ok(
            r#"{"chart":{"result":[{"meta":{"symbol":"^JKSE","regularMarketPrice":7000}}]}}"#
                .into(),
        )
    })
    .await
    .unwrap();
    assert!(q.change.is_none() && q.updated.is_none());
    assert_eq!(q.symbol, "^JKSE");
}
