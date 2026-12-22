use crate::reminders::{Action, Reminder, run};
use anyhow::{Context, Result, ensure};
use std::collections::HashMap;

pub(super) fn execute(name: &str, time: &str, message: &str) -> Result<Vec<Reminder>> {
    run(match name {
        "set_reminder" => Action::Set(time.trim(), message.trim()),
        "get_reminders" => Action::List,
        "delete_reminder" => Action::Remove(time.trim()),
        _ => anyhow::bail!("Perintah pengingat tidak dikenal."),
    })
}

pub(crate) fn command(cmd: &str, args: &str) -> Result<Vec<Reminder>> {
    match cmd {
        "/list" => {
            ensure!(args.trim().is_empty(), "Gunakan /list tanpa argumen.");
            execute("get_reminders", "", "")
        }
        "/delete" => execute("delete_reminder", args, ""),
        "/remind" => {
            let (t, m) = args
                .trim()
                .split_once(char::is_whitespace)
                .context("/remind HH:MM pesan")?;
            execute("set_reminder", t, m)
        }
        _ => anyhow::bail!("Perintah pengingat tidak dikenal."),
    }
}

// One cache per tool instance (one prompt). Reads always see the latest state.
#[derive(Default)]
pub(super) struct Mutations(tokio::sync::Mutex<HashMap<(String, String), String>>);
impl Mutations {
    pub async fn call(&self, name: &'static str, time: &str, message: &str) -> Result<String> {
        let key = (time.trim().to_owned(), message.trim().to_owned());
        let mut cache = self.0.lock().await;
        if name != "get_reminders"
            && let Some(saved) = cache.get(&key)
        {
            return Ok(saved.clone());
        }
        let (t, m) = key.clone();
        let rows = tokio::task::spawn_blocking(move || execute(name, &t, &m)).await??;
        let result = serde_json::json!({"count":rows.len(),"reminders":rows}).to_string();
        if name != "get_reminders" {
            cache.insert(key, result.clone());
        }
        Ok(result)
    }
}

#[test]
fn input_errors() {
    assert!(command("/remind", "12:00").is_err());
    assert!(command("/list", "extra").is_err());
}
