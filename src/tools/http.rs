use super::error;
use anyhow::{Context, Result, bail, ensure};
use reqwest::{Client, Response, Url, header, redirect::Policy};
use std::{net::IpAddr, time::Duration};
use tokio::sync::OnceCell;

const MAX: usize = 2_000_000;
static CLIENT: OnceCell<Client> = OnceCell::const_new();

fn builder() -> reqwest::ClientBuilder {
    Client::builder()
        .redirect(Policy::none())
        .connect_timeout(Duration::from_secs(4))
        .timeout(Duration::from_secs(15))
        .user_agent("Mozilla/5.0 Peron/1.0")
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
pub(super) fn domain(url: &Url) -> Result<&str> {
    ensure!(
        url.scheme() == "https"
            && url.port().is_none()
            && url.username().is_empty()
            && url.password().is_none(),
        "Gunakan HTTPS publik port 443 tanpa kredensial."
    );
    let host = url.domain().context("Gunakan nama domain publik.")?;
    ensure!(
        !matches!(
            host.trim_end_matches('.'),
            "localhost" | "localhost.localdomain"
        ),
        "Alamat lokal ditolak."
    );
    Ok(host)
}

async fn request(client: &Client, url: &Url) -> Result<Response> {
    for attempt in 0..=1 {
        let response = client.get(url.clone()).send().await;
        let transient = match &response {
            Ok(r) => {
                matches!(r.status().as_u16(), 502..=504)
                    && !r.headers().contains_key(header::RETRY_AFTER)
            }
            Err(e) => e.is_connect() || e.is_timeout(),
        };
        if transient && attempt == 0 {
            tokio::time::sleep(Duration::from_millis(200)).await;
            continue;
        }
        let r = response.map_err(|e| {
            if e.is_timeout() {
                anyhow::anyhow!("Koneksi melewati batas waktu.")
            } else {
                anyhow::anyhow!("Koneksi gagal. Periksa jaringan dan akses ke sumber.")
            }
        })?;
        if !r.status().is_success() && !r.status().is_redirection() {
            return Err(error::status(r.status().as_u16()));
        }
        return Ok(r);
    }
    unreachable!()
}

async fn read(mut response: Response) -> Result<String> {
    ensure!(response.status().is_success(), "Sumber meminta pengalihan.");
    ensure!(
        response.content_length().unwrap_or(0) <= MAX as u64,
        "Halaman melebihi 2 MB."
    );
    let mut bytes = vec![];
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| anyhow::anyhow!("Unduhan terputus."))?
    {
        ensure!(bytes.len() + chunk.len() <= MAX, "Halaman melebihi 2 MB.");
        bytes.extend_from_slice(&chunk);
    }
    ensure!(!bytes.starts_with(b"%PDF-"), "Berkas PDF belum didukung.");
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

// Only called with hard-coded providers. Never use this path for model/user URLs.
pub(super) async fn provider(url: Url) -> Result<String> {
    let client = CLIENT
        .get_or_try_init(|| async {
            tokio::task::spawn_blocking(|| builder().build())
                .await?
                .map_err(anyhow::Error::from)
        })
        .await?;
    read(request(client, &url).await?).await
}

fn redirect(url: &Url, location: &str, count: usize) -> Result<Url> {
    ensure!(count < 3, "Terlalu banyak pengalihan.");
    let next = url.join(location)?;
    domain(&next)?;
    Ok(next)
}

pub(super) async fn page(mut url: Url) -> Result<(Url, String)> {
    for count in 0..=3 {
        let host = domain(&url)?.to_owned();
        let addr = tokio::net::lookup_host((host.as_str(), 443))
            .await
            .map_err(|_| anyhow::anyhow!("DNS gagal. Periksa nama domain dan jaringan."))?
            .find(|a| public(a.ip()))
            .context("Domain tidak memiliki IPv4 publik yang diizinkan.")?;
        // Rebuild per hop so neither a proxy nor a second DNS lookup can change the peer.
        let client =
            tokio::task::spawn_blocking(move || builder().no_proxy().resolve(&host, addr).build())
                .await??;
        let res = request(&client, &url).await?;
        if res.status().is_redirection() {
            let location = res
                .headers()
                .get(header::LOCATION)
                .context("Pengalihan tanpa tujuan.")?
                .to_str()?;
            url = redirect(&url, location, count)?;
            continue;
        }
        let kind = res
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("text/html")
            .to_ascii_lowercase();
        ensure!(
            kind.starts_with("text/html") || kind.starts_with("application/xhtml+xml"),
            "Hanya artikel HTML yang didukung. PDF dan berkas lain belum didukung."
        );
        return Ok((url, read(res).await?));
    }
    bail!("Terlalu banyak pengalihan.")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn page_and_network() {
        for ip in [
            "127.0.0.1",
            "10.0.0.2",
            "169.254.169.254",
            "::1",
            "100.64.0.1",
            "198.18.0.1",
            "192.168.0.1",
        ] {
            assert!(!public(ip.parse().unwrap()))
        }
        assert!(public("1.1.1.1".parse().unwrap()));
        let origin = Url::parse("https://example.com/").unwrap();
        for url in [
            "http://example.com",
            "//localhost/",
            "https://127.0.0.1/",
            "https://a:b@example.org",
            "https://example.org:8080",
            "//[::1]/",
        ] {
            assert!(redirect(&origin, url, 0).is_err())
        }
        assert!(redirect(&origin, "/next", 3).is_err());
        assert_eq!(redirect(&origin, "/next", 2).unwrap().path(), "/next");
    }

    #[tokio::test]
    async fn blocked_and_rate_limited_are_not_retried() {
        use axum::{Router, routing::get};
        use std::sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        };
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let calls = Arc::new(AtomicUsize::new(0));
        let counter = calls.clone();
        let app = Router::new().route(
            "/{code}",
            get(
                move |axum::extract::Path(code): axum::extract::Path<u16>| async move {
                    counter.fetch_add(1, Ordering::SeqCst);
                    axum::http::StatusCode::from_u16(code).unwrap()
                },
            ),
        );
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let client = builder().no_proxy().build().unwrap();
        for code in [403, 429, 503] {
            let url = Url::parse(&format!("http://{addr}/{code}")).unwrap();
            assert!(
                request(&client, &url)
                    .await
                    .unwrap_err()
                    .to_string()
                    .contains(&code.to_string())
            );
        }
        assert_eq!(calls.load(Ordering::SeqCst), 4);
        server.abort();
    }
}
