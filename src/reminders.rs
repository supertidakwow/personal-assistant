use anyhow::{Context, Result, ensure};
use chrono::{Local, NaiveDateTime, NaiveTime};
use rusqlite::{Connection, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use std::{fs, path::Path};

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Reminder {
    pub time: String,
    pub message: String,
}
pub enum Action<'a> {
    List,
    Set(&'a str, &'a str),
    Remove(&'a str),
}

fn normalize(time: &str) -> Result<String> {
    for fmt in ["%H:%M", "%H:%M:%S", "%I:%M %p", "%I:%M%p"] {
        if let Ok(t) = NaiveTime::parse_from_str(time.trim(), fmt) {
            return Ok(t.format("%H:%M").to_string());
        }
    }
    anyhow::bail!("Gunakan waktu HH:MM")
}

// Compare wall-clock minutes, including the current minute, in local time.
fn minute(now: NaiveDateTime) -> String {
    now.format("%Y-%m-%d %H:%M").to_string()
}

fn insert(db: &Connection, time: &str, msg: &str, now: NaiveDateTime) -> Result<Reminder> {
    let time = normalize(time)?;
    ensure!(!msg.trim().is_empty(), "Pesan kosong");
    let mut date = now.date();
    if time < now.format("%H:%M").to_string() {
        date = date.succ_opt().context("Tanggal tidak valid")?;
    }
    db.execute(
        "INSERT INTO reminders(due,message) VALUES(?1,?2)",
        params![format!("{date} {time}"), msg],
    )?;
    Ok(Reminder {
        time,
        message: msg.into(),
    })
}

pub struct Store(Connection);
impl Store {
    pub fn open() -> Result<Self> {
        Self::at(Path::new("reminder"), Local::now().naive_local())
    }
    fn at(dir: &Path, now: NaiveDateTime) -> Result<Self> {
        fs::create_dir_all(dir)?;
        let mut db = crate::database::open(dir.join("peron.sqlite3"))?;
        if db.query_row("PRAGMA user_version", [], |r| r.get::<_, i32>(0))? == 0 {
            let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
            // Recheck inside the lock in case the worker and dashboard started together.
            if tx.query_row("PRAGMA user_version", [], |r| r.get::<_, i32>(0))? == 0 {
                tx.execute_batch(
                    "CREATE TABLE reminders(
 id INTEGER PRIMARY KEY, due TEXT NOT NULL, message TEXT NOT NULL, delivered INTEGER);
 CREATE INDEX pending ON reminders(due) WHERE delivered IS NULL;
 CREATE TABLE worker(id INTEGER PRIMARY KEY CHECK(id=1), seen INTEGER NOT NULL);",
                )?;
                let legacy = dir.join("reminders.json");
                if legacy.try_exists()? {
                    let old: Vec<Reminder> = serde_json::from_slice(&fs::read(legacy)?)
                        .context("Gagal membaca reminder/reminders.json")?;
                    for r in old {
                        insert(&tx, &r.time, &r.message, now)?;
                    }
                }
                tx.execute_batch("PRAGMA user_version=1;")?;
            }
            tx.commit()?;
        }
        Ok(Self(db))
    }

    pub fn pending(&self) -> Result<Vec<Reminder>> {
        let mut stmt = self.0.prepare(
            "SELECT substr(due,12),message FROM reminders
             WHERE delivered IS NULL ORDER BY due,id",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(Reminder {
                time: r.get(0)?,
                message: r.get(1)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    fn action(&mut self, action: Action, now: NaiveDateTime) -> Result<Vec<Reminder>> {
        match action {
            Action::List => self.pending(),
            Action::Set(time, msg) => Ok(vec![insert(&self.0, time, msg, now)?]),
            Action::Remove(time) => {
                let mut stmt = self.0.prepare(
                    "DELETE FROM reminders WHERE delivered IS NULL
                     AND substr(due,12)=?1 RETURNING substr(due,12),message",
                )?;
                let rows = stmt.query_map([normalize(time)?], |r| {
                    Ok(Reminder {
                        time: r.get(0)?,
                        message: r.get(1)?,
                    })
                })?;
                Ok(rows.collect::<rusqlite::Result<_>>()?)
            }
        }
    }

    pub fn heartbeat(&self) -> Result<()> {
        self.0
            .execute("INSERT OR REPLACE INTO worker VALUES(1,unixepoch())", [])?;
        Ok(())
    }

    // Submit a batch while holding the writer lock. Failed submissions remain pending.
    pub fn deliver(
        &mut self,
        now: NaiveDateTime,
        background: bool,
        notify: impl FnOnce(&[Reminder]) -> Result<()>,
    ) -> Result<()> {
        let key = minute(now);
        let due: bool = self.0.query_row(
            "SELECT EXISTS(SELECT 1 FROM reminders WHERE delivered IS NULL AND due<=?1)",
            [&key],
            |row| row.get(0),
        )?;
        if !due {
            return Ok(());
        }
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        if !background && tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM worker WHERE seen BETWEEN unixepoch()-15 AND unixepoch())",
            [], |row|row.get::<_,bool>(0),
        )? { return Ok(()); }
        let items = {
            let mut stmt = tx.prepare(
                "UPDATE reminders SET delivered=unixepoch()
                 WHERE delivered IS NULL AND due<=?1 RETURNING substr(due,12),message",
            )?;
            let rows = stmt.query_map([key], |r| {
                Ok(Reminder {
                    time: r.get(0)?,
                    message: r.get(1)?,
                })
            })?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        if !items.is_empty() {
            notify(&items)?;
        }
        tx.commit()?;
        Ok(())
    }
}

pub fn run(action: Action) -> Result<Vec<Reminder>> {
    Store::open()
        .and_then(|mut db| db.action(action, Local::now().naive_local()))
        .map_err(crate::database::explain)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn noon() -> NaiveDateTime {
        "2026-10-20T12:00:44".parse().unwrap()
    }

    #[test]
    fn migration_rolls_back_then_imports_once() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let legacy = dir.path().join("reminders.json");
        let old = r#"[{"time":"1:05 pm","message":"A"},{"time":"25:00","message":"B"}]"#;
        fs::write(&legacy, old)?;
        assert!(Store::at(dir.path(), noon()).is_err());
        assert_eq!(fs::read_to_string(&legacy)?, old);
        fs::write(&legacy, old.replace("25:00", "13:05:00"))?;
        let mut db = Store::at(dir.path(), noon())?;
        assert_eq!(db.pending()?.len(), 2);
        assert_eq!(db.action(Action::Remove("13:05"), noon())?.len(), 2);
        assert!(Store::at(dir.path(), noon())?.pending()?.is_empty());
        Ok(())
    }

    #[test]
    fn overdue_and_tomorrow() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut db = Store::at(dir.path(), noon())?;
        for t in ["11:59", "12:00", "12:00"] {
            db.action(Action::Set(t, "test"), noon())?;
        }
        let later = noon() + chrono::Duration::minutes(20);
        db.deliver(later, false, |items| {
            assert_eq!(items.len(), 2);
            Ok(())
        })?;
        assert_eq!(db.pending()?[0].time, "11:59");
        db.deliver(noon() + chrono::Duration::days(1), false, |_| Ok(()))?;
        assert!(db.pending()?.is_empty());
        Ok(())
    }

    #[test]
    fn worker_priority_retry_and_fallback() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut worker = Store::at(dir.path(), noon())?;
        let mut ui = Store::at(dir.path(), noon())?;
        ui.action(Action::Set("12:00", "x"), noon())?;
        worker.heartbeat()?;
        ui.deliver(noon(), false, |_| panic!("duplicate"))?;
        assert!(
            worker
                .deliver(noon(), true, |_| anyhow::bail!("offline"))
                .is_err()
        );
        assert_eq!(worker.pending()?.len(), 1);
        worker.deliver(noon(), true, |_| Ok(()))?;
        assert!(ui.pending()?.is_empty());
        ui.action(Action::Set("12:00", "y"), noon())?;
        worker.0.execute("UPDATE worker SET seen=seen-16", [])?;
        ui.deliver(noon(), false, |_| Ok(()))?;
        assert!(worker.pending()?.is_empty());
        Ok(())
    }
}
