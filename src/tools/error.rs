use anyhow::{Result, bail};
use std::time::Duration;

pub(super) async fn limit<T>(seconds: u64, job: impl Future<Output = Result<T>>) -> Result<T> {
    match tokio::time::timeout(Duration::from_secs(seconds), job).await {
        Ok(result) => result,
        Err(_) => bail!("Batas waktu {seconds} detik terlampaui."),
    }
}

pub(super) fn status(code: u16) -> anyhow::Error {
    let hint = match code {
        401 | 403 => "Akses ditolak oleh sumber.",
        404 => "Data tidak ditemukan.",
        429 => "Terlalu banyak permintaan. Coba lagi nanti.",
        _ => "Sumber tidak dapat diakses.",
    };
    anyhow::anyhow!("HTTP {code} · {hint}")
}

pub(super) fn summary(mut reasons: Vec<String>) -> String {
    reasons.dedup();
    reasons.join(" · ")
}

#[tokio::test]
async fn deadline() {
    assert!(limit::<()>(0, std::future::pending()).await.is_err());
}
