use crate::reminders::{Action, run};
use anyhow::{Result, ensure};
use reqwest::{Client, Url, redirect::Policy};
use rig::{completion::ToolDefinition, tool::Tool};
use scraper::{Html, Selector};
use serde_json::{Value, json};
use std::{net::IpAddr, time::Duration};

macro_rules! tool {
 ($kind:ident,$name:literal,$desc:literal,[$($key:literal),*])=>{
 pub struct $kind(pub Option<crate::Events>);
 impl Tool for $kind{
 const NAME:&'static str=$name;
 type Error=std::io::Error;
 type Args=Value;
 type Output=String;
 async fn definition(&self,_:String)->ToolDefinition{
 ToolDefinition{name:$name.into(),description:$desc.into(),parameters:json!({
 "type":"object","properties":{$($key:{"type":"string"}),*},"required":[$($key),*]
 })}
 }
 async fn call(&self,args:Value)->Result<String,Self::Error>{
 let report=|state:&str| if let Some(tx)=&self.0 {let _=tx.send(crate::Progress::Tool(format!("{} · {state}",$name)));};
 report("mulai");
 let result=execute($name,args).await;
 report(if result.is_ok(){"selesai"}else{"gagal"});
 Ok(result.unwrap_or_else(|e|format!("Tool error: {e}")))
 }
 }
 };
}
tool!(
    Set,
    "set_reminder",
    "Schedule a one-time local reminder at HH:MM",
    ["time", "message"]
);
tool!(List, "get_reminders", "List pending reminders", []);
tool!(
    Delete,
    "delete_reminder",
    "Delete all reminders at HH:MM",
    ["time"]
);
tool!(Web, "web_search", "Search the web with Bing", ["query"]);
tool!(
    News,
    "news_search",
    "Find recent Google News headlines",
    ["query"]
);
tool!(
    Finance,
    "finance_lookup",
    "Get the latest Yahoo Finance quote for a ticker or index",
    ["symbol"]
);
tool!(
    Browse,
    "browse_url",
    "Read text from a public HTTPS page",
    ["url"]
);

async fn execute(name: &str, args: Value) -> Result<String> {
    let arg = |key: &str| {
        args[key]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| anyhow::anyhow!("Missing {key}"))
    };
    let items = match name {
        "set_reminder" => run(Action::Set(arg("time")?, arg("message")?))?,
        "get_reminders" => run(Action::List)?,
        "delete_reminder" => run(Action::Remove(arg("time")?))?,
        "finance_lookup" => {
            let ticker = arg("symbol")?.to_uppercase();
            let symbol = match ticker.as_str() {
                "IHSG" => "^JKSE",
                "NASDAQ" => "^IXIC",
                "DJI" | "DOW" => "^DJI",
                "S&P500" | "S&P 500" => "^GSPC",
                s => s,
            };
            let mut url = Url::parse("https://query1.finance.yahoo.com/v8/finance/chart/")?;
            url.path_segments_mut().unwrap().pop_if_empty().push(symbol);
            let data: Value = serde_json::from_str(&fetch(url, false).await?)?;
            let meta = &data["chart"]["result"][0]["meta"];
            ensure!(!meta.is_null(), "Quote unavailable");
            return Ok(meta.to_string());
        }
        "browse_url" => {
            return Ok(extract(
                &fetch(Url::parse(arg("url")?)?, true).await?,
                "h1,h2,p,li",
            ));
        }
        _ => {
            let (base, selector) = if name == "news_search" {
                ("https://news.google.com/rss/search", "item title")
            } else {
                ("https://www.bing.com/search", ".b_algo h2,.b_algo p")
            };
            let url = Url::parse_with_params(base, &[("q", arg("query")?)])?;
            return Ok(extract(&fetch(url, false).await?, selector));
        }
    };
    Ok(serde_json::to_string(&items)?)
}

fn extract(body: &str, selector: &str) -> String {
    let doc = Html::parse_document(body);
    let mut lines = vec![];
    for el in doc.select(&Selector::parse(selector).unwrap()).take(40) {
        let text = el.text().collect::<Vec<_>>().join(" ");
        let link = el
            .select(&Selector::parse("a[href]").unwrap())
            .next()
            .and_then(|a| a.attr("href"))
            .unwrap_or("");
        lines.push(format!("{text} {link}"));
    }
    if lines.is_empty() {
        return "No results".into();
    }
    lines.join("\n").chars().take(6000).collect()
}

fn public(ip: IpAddr) -> bool {
    // Restrict arbitrary browsing to globally routable IPv4, including DNS answers.
    let IpAddr::V4(v) = ip else { return false };
    let [a, b, c, _] = v.octets();
    !(v.is_private()
        || v.is_loopback()
        || v.is_link_local()
        || v.is_documentation()
        || a == 0
        || a >= 224
        || (a == 100 && (64..128).contains(&b))
        || (a == 198 && (18..=19).contains(&b))
        || (a == 192 && ((b == 0 && c == 0) || (b == 88 && c == 99))))
}

async fn fetch(url: Url, custom: bool) -> Result<String> {
    let mut builder = Client::builder()
        .timeout(Duration::from_secs(15))
        .redirect(Policy::none())
        .user_agent("Mozilla/5.0 Peron/1.0");
    if custom {
        ensure!(
            url.scheme() == "https"
                && url.port().is_none()
                && url.username().is_empty()
                && url.password().is_none(),
            "Only public HTTPS on port 443"
        );
        let host = url
            .domain()
            .ok_or_else(|| anyhow::anyhow!("Domain required"))?;
        let addr = tokio::net::lookup_host((host, 443))
            .await?
            .find(|a| public(a.ip()))
            .ok_or_else(|| anyhow::anyhow!("No public IPv4"))?;
        builder = builder.no_proxy().resolve(host, addr);
    }
    let mut response = builder.build()?.get(url).send().await?;
    ensure!(response.status().is_success(), "HTTP {}", response.status());
    let mut bytes = vec![];
    while let Some(chunk) = response.chunk().await? {
        ensure!(bytes.len() + chunk.len() <= 2_000_000, "Page too large");
        bytes.extend_from_slice(&chunk);
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

#[test]
fn page_and_network() {
    for ip in [
        "127.0.0.1",
        "10.0.0.2",
        "169.254.169.254",
        "::1",
        "100.64.0.1",
    ] {
        assert!(!public(ip.parse().unwrap()))
    }
    assert!(public("1.1.1.1".parse().unwrap()));
    assert_eq!(
        extract("<item><title>News</title></item>", "item title").trim(),
        "News"
    );
}
