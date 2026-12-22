//! Shared SQLite policy for the CLI, dashboard and reminder worker.
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, ErrorCode, OpenFlags};
use std::{
    cell::Cell,
    path::Path,
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const LIMIT: Duration = Duration::from_secs(5);
pub const BUSY: &str = "Database Peron sedang dipakai. Tunggu sebentar lalu coba lagi.";

fn wait(start: Instant, attempt: i32) -> bool {
    let Some(left) = LIMIT.checked_sub(start.elapsed()) else {
        return false;
    };
    // Stagger contenders even when several CLI processes start together.
    let jitter = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .subsec_nanos()
        ^ std::process::id();
    // Let older waiters compete more often than new arrivals. A continually
    // increasing backoff otherwise gives new writers the first chance at WAL.
    let ms = match attempt {
        0..=2 => 8 + jitter % 3,
        3..=5 => 4 + jitter % 3,
        _ => 1 + jitter % 2,
    };
    thread::sleep(left.min(Duration::from_millis(ms.into())));
    start.elapsed() < LIMIT
}

fn busy(attempt: i32) -> bool {
    // SQLite calls synchronously on the thread executing the statement and
    // resets the counter for each lock acquisition.
    thread_local! {static START:Cell<Instant>=Cell::new(Instant::now());}
    START.with(|start| {
        if attempt == 0 {
            start.set(Instant::now());
        }
        wait(start.get(), attempt)
    })
}

fn locked(err: &rusqlite::Error) -> bool {
    matches!(
        err.sqlite_error_code(),
        Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked)
    )
}

pub fn explain(err: anyhow::Error) -> anyhow::Error {
    if err.downcast_ref::<rusqlite::Error>().is_some_and(locked) {
        err.context(BUSY)
    } else {
        err
    }
}

pub fn read(path: impl AsRef<Path>) -> Result<Connection> {
    let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    db.busy_handler(Some(busy))?;
    Ok(db)
}

pub fn open(path: impl AsRef<Path>) -> Result<Connection> {
    let db = Connection::open(path)?;
    // A concurrent journal-mode upgrade may return BUSY without invoking
    // SQLite's handler. Only retry this idempotent setup, never user writes.
    db.busy_timeout(Duration::ZERO)?;
    let start = Instant::now();
    for attempt in 0.. {
        let mode = db.query_row("PRAGMA journal_mode=WAL", [], |r| r.get::<_, String>(0));
        match mode {
            Ok(mode) => {
                ensure!(
                    mode.eq_ignore_ascii_case("wal"),
                    "SQLite tidak dapat mengaktifkan WAL. Gunakan folder lokal yang bisa ditulis."
                );
                break;
            }
            Err(err) if locked(&err) => {
                if !wait(start, attempt) {
                    return Err(err).context(BUSY);
                }
            }
            Err(err) => return Err(err.into()),
        }
    }
    db.busy_handler(Some(busy))?;
    db.pragma_update(None, "synchronous", "FULL")?;
    Ok(db)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn concurrent_upgrade_preserves_rows() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("old.sqlite3");
        Connection::open(&path)?.execute_batch(
            "PRAGMA journal_mode=DELETE; CREATE TABLE old(x); INSERT INTO old VALUES(42);",
        )?;
        let barrier = std::sync::Barrier::new(8);
        thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| {
                    barrier.wait();
                    let db = open(&path).unwrap();
                    assert_eq!(
                        db.query_row("PRAGMA synchronous", [], |r| r.get::<_, i32>(0))
                            .unwrap(),
                        2
                    );
                    assert_eq!(
                        db.query_row("SELECT x FROM old", [], |r| r.get::<_, i32>(0))
                            .unwrap(),
                        42
                    );
                });
            }
        });
        assert_eq!(
            read(&path)?.query_row("PRAGMA journal_mode", [], |r| r.get::<_, String>(0))?,
            "wal"
        );
        Ok(())
    }

    #[test]
    fn reader_sees_committed_snapshot_while_writer_waits() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("db");
        let db = open(&path)?;
        db.execute_batch("CREATE TABLE t(x); BEGIN IMMEDIATE; INSERT INTO t VALUES(1);")?;
        let other = open(&path)?;
        assert_eq!(
            other.query_row("SELECT count(*) FROM t", [], |r| r.get::<_, i32>(0))?,
            0
        );
        let writer = thread::spawn(move || other.execute("INSERT INTO t VALUES(2)", []));
        thread::sleep(Duration::from_millis(40));
        db.execute_batch("COMMIT")?;
        assert_eq!(writer.join().unwrap()?, 1);
        assert_eq!(
            db.query_row("SELECT count(*) FROM t", [], |r| r.get::<_, i32>(0))?,
            2
        );
        Ok(())
    }
}
