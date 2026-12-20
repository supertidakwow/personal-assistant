use anyhow::{Result, ensure};
use chrono::NaiveTime;
use serde::{Deserialize, Serialize};
use std::{fs, io::ErrorKind, path::Path, sync::Mutex};

const FILE: &str = "reminder/reminders.json";
static LOCK: Mutex<()> = Mutex::new(());

#[derive(Serialize, Deserialize, Clone)]
pub struct Reminder {
    pub time: String,
    pub message: String,
}

fn normalize(time: &str) -> Result<String> {
    for fmt in ["%H:%M", "%H:%M:%S", "%I:%M %p", "%I:%M%p"] {
        if let Ok(t) = NaiveTime::parse_from_str(time.trim(), fmt) {
            return Ok(t.format("%H:%M").to_string());
        }
    }
    anyhow::bail!("Gunakan waktu HH:MM")
}

pub enum Action<'a> {
    List,
    Set(&'a str, &'a str),
    Remove(&'a str),
}

pub fn run(action: Action) -> Result<Vec<Reminder>> {
    update(Path::new(FILE), action)
}

fn update(path: &Path, action: Action) -> Result<Vec<Reminder>> {
    let _guard = LOCK.lock().unwrap();
    let mut items: Vec<Reminder> = match fs::read(path) {
        Ok(data) => serde_json::from_slice(&data)?,
        Err(e) if e.kind() == ErrorKind::NotFound => vec![],
        Err(e) => return Err(e.into()),
    };
    let changed = match action {
        Action::List => return Ok(items),
        Action::Set(time, msg) => {
            ensure!(!msg.trim().is_empty(), "Pesan kosong");
            let r = Reminder {
                time: normalize(time)?,
                message: msg.into(),
            };
            items.push(r.clone());
            vec![r]
        }
        Action::Remove(time) => {
            let key = normalize(time)?;
            let (removed, remaining) = items.into_iter().partition::<Vec<_>, _>(|r| r.time == key);
            items = remaining;
            removed
        }
    };
    if !changed.is_empty() {
        fs::create_dir_all(path.parent().unwrap())?;
        let tmp = path.with_extension("tmp");
        fs::write(&tmp, serde_json::to_vec_pretty(&items)?)?;
        fs::rename(tmp, path)?;
    }
    Ok(changed)
}

#[test]
fn persistence_and_simultaneous_alerts() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let p = dir.path().join("items.json");
    assert!(update(&p, Action::Set("25:00", "x")).is_err());
    for t in ["1:05 pm", "13:05:00", "14:00"] {
        update(&p, Action::Set(t, "test"))?;
    }
    assert_eq!(update(&p, Action::Remove("13:05"))?.len(), 2);
    assert_eq!(update(&p, Action::List)?[0].time, "14:00");
    fs::write(&p, "invalid")?;
    assert!(update(&p, Action::Remove("14:00")).is_err());
    assert_eq!(fs::read_to_string(p)?, "invalid");
    Ok(())
}
