#![cfg_attr(windows, windows_subsystem = "windows")]
use anyhow::Result;
use chrono::Local;
use peron::reminders::{Reminder, Store};
use std::{thread, time::Duration};

fn notify(items: &[Reminder]) -> Result<()> {
    let text = items
        .iter()
        .map(|r| format!("{}  {}", r.time, r.message))
        .collect::<Vec<_>>()
        .join("\r\n");
    #[cfg(windows)]
    windows_alert::show(&text)?;
    #[cfg(not(windows))]
    {
        use std::io::Write;
        writeln!(std::io::stdout(), "Peron • {text}")?;
    }
    Ok(())
}

#[cfg(windows)]
#[path = "../windows_alert.rs"]
mod windows_alert;

fn main() -> Result<()> {
    let mut db = Store::open()?;
    if std::env::args().nth(1).as_deref() == Some("--check") {
        return Ok(());
    }
    if std::env::args().nth(1).as_deref() == Some("--once") {
        return db.deliver(Local::now().naive_local(), true, notify);
    }
    loop {
        db.heartbeat()?;
        for _ in 0..5 {
            db.deliver(Local::now().naive_local(), true, notify)?;
            thread::sleep(Duration::from_secs(1));
        }
    }
}
