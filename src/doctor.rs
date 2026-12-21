use super::*;
use Level::*;
use std::{
    process::{Output, Stdio},
    time::Duration,
};
use tokio::time::timeout;

async fn ffmpeg(args: &[&str]) -> Option<Output> {
    timeout(
        Duration::from_secs(5),
        tokio::process::Command::new("ffmpeg")
            .args(args)
            .stdin(Stdio::null())
            .kill_on_drop(true)
            .output(),
    )
    .await
    .ok()?
    .ok()
}

fn database() -> Result<()> {
    use rusqlite::{Connection, OpenFlags};
    let db =
        Connection::open_with_flags("reminder/peron.sqlite3", OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let result: String = db.query_row("PRAGMA quick_check", [], |r| r.get(0))?;
    ensure!(
        result == "ok" && db.table_exists(None, "reminders")?,
        "SQLite"
    );
    Ok(())
}

pub async fn check(cfg: Result<&Config, ()>) -> Reply {
    let mut rows: Vec<(Level, String)> = vec![];
    if let Ok(cfg) = cfg {
        if cfg.provider == "api" {
            rows.push(if cfg.key.is_empty() {
                (Error, "API key kosong. Buka /settings.".into())
            } else {
                (Success, "API key tersedia.".into())
            });
        }
        match cfg.models().await {
            Ok(models) => {
                rows.push((Success, format!("{} terhubung.", cfg.provider)));
                rows.push(
                    if models.iter().any(|m| {
                        m == &cfg.model
                            || (cfg.provider == "ollama"
                                && m.strip_suffix(":latest") == Some(&cfg.model))
                    }) {
                        (Success, format!("Model {} tersedia.", cfg.model))
                    } else {
                        (
                            Warning,
                            "Model tidak terdaftar. Cek /model atau pasang model di server.".into(),
                        )
                    },
                );
            }
            Err(e) => rows.push((Error, format!("{} · {e}", cfg.provider))),
        }
    } else {
        rows.push((
            Error,
            "Konfigurasi gagal dibaca. Periksa .env dan SQLite.".into(),
        ));
    }
    rows.push(if database().is_ok() {
        (Success, "SQLite siap.".into())
    } else if !std::path::Path::new("reminder/peron.sqlite3").exists() {
        (Info, "SQLite belum dibuat. Buka dashboard.".into())
    } else {
        (
            Error,
            "Periksa izin dan integritas reminder/peron.sqlite3.".into(),
        )
    });
    let ff = ffmpeg(&["-version"])
        .await
        .is_some_and(|o| o.status.success());
    rows.push(if ff {
        (Success, "FFmpeg siap.".into())
    } else {
        (Warning, "Pasang ffmpeg di PATH untuk audio.".into())
    });
    rows.push(
        if transcription::model()
            .metadata()
            .is_ok_and(|m| m.is_file() && m.len() > 0)
        {
            (Success, "Berkas model Whisper tersedia.".into())
        } else {
            (
                Warning,
                "Model Whisper belum ditemukan. Periksa lokasi berkas di /settings → Transkripsi."
                    .into(),
            )
        },
    );
    if cfg!(windows) {
        let audio = setting("PERON_MEETING_AUDIO", "");
        let mic = setting("PERON_MEETING_MIC", "");
        let devices = if ff {
            ffmpeg(&[
                "-hide_banner",
                "-list_devices",
                "true",
                "-f",
                "dshow",
                "-i",
                "dummy",
            ])
            .await
            .map(|o| String::from_utf8_lossy(&o.stderr).into_owned())
            .unwrap_or_default()
        } else {
            String::new()
        };
        let found = |name: &str| {
            !name.is_empty()
                && devices
                    .lines()
                    .any(|s| s.contains(&format!("\"{name}\"")) && s.contains("(audio)"))
        };
        rows.push(
            if found(&audio) && (mic.is_empty() || (mic != audio && found(&mic))) {
                (Success, "Perangkat audio rapat terdeteksi.".into())
            } else {
                (
                    Warning,
                    "Perangkat belum terdeteksi. Cocokkan nama DirectShow di /settings → Audio rapat.".into(),
                )
            },
        );
        match timeout(Duration::from_secs(8), background::command("status")).await {
            Ok(Ok(r)) => rows.push((
                if r.text.contains("Running") {
                    Success
                } else {
                    Info
                },
                r.text,
            )),
            _ => rows.push((Warning, "Gagal membaca status. Coba /background.".into())),
        }
    } else {
        rows.push((
            Info,
            "DirectShow dan installer latar khusus Windows.".into(),
        ));
    }
    let count = |level| rows.iter().filter(|r| r.0 == level).count();
    let (errors, warnings) = (count(Error), count(Warning));
    let mut reply = Reply::new(
        if errors > 0 {
            Error
        } else if warnings > 0 {
            Warning
        } else {
            Success
        },
        format!(
            "{} berhasil · {warnings} peringatan · {errors} gagal",
            count(Success)
        ),
    );
    reply.checks = rows;
    reply
}
