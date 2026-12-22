use std::process::Command;

#[test]
fn redirected_commands_keep_json_and_plain_errors() {
    let dir = tempfile::tempdir().unwrap();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_peron"))
            .current_dir(dir.path())
            .env("PERON_PROVIDER", "ollama")
            .args(args)
            .output()
            .unwrap()
    };
    for args in [
        &["/remind", "09:30", "Rapat"][..],
        &["/list"],
        &["/delete", "09:30"],
    ] {
        let out = run(args);
        assert!(out.status.success());
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&out.stdout).unwrap(),
            serde_json::json!([{"time":"09:30","message":"Rapat"}])
        );
    }
    let err = run(&["/remind", "25:30", "Rapat"]);
    assert!(!err.status.success());
    assert!(err.stdout.is_empty());
    let message = String::from_utf8(err.stderr).unwrap();
    assert!(message.contains("ERROR") && message.contains("HH:MM"));
    assert!(!message.contains('\x1b'));
}

#[test]
fn local_commands_ignore_invalid_ai_settings() {
    let dir = tempfile::tempdir().unwrap();
    let run = |cmd: &str| {
        Command::new(env!("CARGO_BIN_EXE_peron"))
            .current_dir(dir.path())
            .env("PERON_PROVIDER", "broken")
            .env("PERON_CHAT_TOOLS", "false")
            .env("PERON_BASE_URL", "not a url")
            .arg(cmd)
            .output()
            .unwrap()
    };
    for cmd in [
        "/help",
        "/profile",
        "/remind 08:00 sarapan",
        "/list",
        "/delete 08:00",
    ] {
        let result = run(cmd);
        assert!(result.status.success(), "{cmd} {:?}", result.stderr);
    }
    for (cmd, hint) in [
        ("/news", "Lengkapi"),
        ("/search lebih deep lagi", "spesifik"),
        ("/browse http://localhost", "HTTPS"),
        ("/finance ../test", "simbol"),
    ] {
        let out = run(cmd);
        assert!(!out.status.success());
        assert!(out.stdout.is_empty());
        assert!(
            String::from_utf8_lossy(&out.stderr).contains(hint),
            "{cmd} {:?}",
            out.stderr
        );
    }
    let missing = run("/transcribe missing.flac");
    assert!(!missing.status.success());
    assert!(!String::from_utf8_lossy(&missing.stderr).contains("PERON_PROVIDER"));
    assert!(String::from_utf8_lossy(&run("/doctor").stdout).contains("Konfigurasi"));
    assert!(String::from_utf8_lossy(&run("halo").stderr).contains("PERON_PROVIDER"));
}

#[test]
fn writer_timeout_does_not_replay_the_command() -> anyhow::Result<()> {
    use std::time::{Duration, Instant};
    let dir = tempfile::tempdir()?;
    let run = |cmd: &str| {
        Command::new(env!("CARGO_BIN_EXE_peron"))
            .current_dir(dir.path())
            .arg(cmd)
            .output()
    };
    assert!(run("/list")?.status.success());
    let db = rusqlite::Connection::open(dir.path().join("reminder/peron.sqlite3"))?;
    db.execute_batch("BEGIN IMMEDIATE")?;
    let start = Instant::now();
    let result = run("/remind 08:00 satu")?;
    let elapsed = start.elapsed();
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("Database Peron sedang dipakai"));
    assert!(
        elapsed >= Duration::from_secs(5) && elapsed < Duration::from_secs(9),
        "{elapsed:?}"
    );
    db.execute_batch("ROLLBACK")?;
    assert_eq!(run("/list")?.stdout, b"[]\n");
    assert!(run("/remind 08:00 satu")?.status.success());
    assert_eq!(
        db.query_row("SELECT count(*) FROM reminders", [], |row| row
            .get::<_, i64>(0))?,
        1
    );
    Ok(())
}
