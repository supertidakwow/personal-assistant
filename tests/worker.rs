// On Linux the worker sends alerts to stdout, so the test never opens UI.
#![cfg(not(windows))]
use anyhow::Result;
use std::process::Command;

#[test]
fn two_workers_deliver_once_after_cli_exits() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let output = Command::new(env!("CARGO_BIN_EXE_peron"))
        .current_dir(dir.path())
        .args(["/remind", "14:00", "rapat tim"])
        .output()?;
    assert!(output.status.success());
    let db = rusqlite::Connection::open(dir.path().join("reminder/peron.sqlite3"))?;
    db.execute("UPDATE reminders SET due='2000-01-01 14:00'", [])?;
    let spawn = || {
        Command::new(env!("CARGO_BIN_EXE_peron-worker"))
            .current_dir(dir.path())
            .arg("--once")
            .stdout(std::process::Stdio::piped())
            .spawn()
    };
    let a = spawn()?;
    let b = spawn()?;
    let mut alerts = String::new();
    for child in [a, b] {
        let result = child.wait_with_output()?;
        assert!(result.status.success());
        alerts.push_str(&String::from_utf8(result.stdout)?);
    }
    assert_eq!(alerts.matches("rapat tim").count(), 1);
    assert_eq!(
        db.query_row(
            "SELECT count(*) FROM reminders WHERE delivered IS NOT NULL",
            [],
            |r| r.get::<_, i64>(0)
        )?,
        1
    );
    Ok(())
}
