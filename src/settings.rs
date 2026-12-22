use super::*;
use rusqlite::{Connection, OptionalExtension};

pub const OPENAI: &str = "https://api.openai.com/v1";
const DB: &str = "reminder/peron.sqlite3";

impl Config {
    pub fn defaults(api: bool) -> Self {
        let (provider, url, model) = if api {
            ("api", OPENAI, "gpt-4o-mini")
        } else {
            ("ollama", "http://localhost:11434", "llama3.1:latest")
        };
        Self {
            provider: provider.into(),
            model: model.into(),
            url: url.into(),
            key: String::new(),
        }
    }
    pub fn validate_url(&self) -> Result<()> {
        let url = reqwest::Url::parse(&self.url).context("URL tidak valid")?;
        ensure!(
            matches!(url.scheme(), "https" | "http")
                && url.has_host()
                && url.username().is_empty()
                && url.password().is_none()
                && url.query().is_none()
                && url.fragment().is_none()
                && !self.url.contains(char::is_whitespace),
            "Gunakan URL HTTP(S) tanpa kredensial, parameter atau fragmen"
        );
        Ok(())
    }
    pub fn lookup(&mut self) {
        self.key.clear();
        if self.provider == "api" {
            if self.url == setting("PERON_BASE_URL", OPENAI).trim_end_matches('/') {
                self.key = setting("PERON_API_KEY", "");
            }
            #[cfg(windows)]
            if self.key.is_empty() {
                self.key = vault::read(&self.url).unwrap_or_default();
            }
        }
    }
    pub fn load() -> Result<(Self, bool)> {
        let saved = if fs::exists(DB)? {
            let db = peron::database::read(DB)?;
            if db.table_exists(None, "preferences")? {
                db.query_row(
                    "SELECT provider,model,url FROM preferences WHERE id=1",
                    [],
                    |row| {
                        Ok(Self {
                            provider: row.get(0)?,
                            model: row.get(1)?,
                            url: row.get(2)?,
                            key: String::new(),
                        })
                    },
                )
                .optional()?
            } else {
                None
            }
        } else {
            None
        };
        let first = saved.is_none();
        let provider = setting(
            "PERON_PROVIDER",
            saved.as_ref().map_or("ollama", |c| &c.provider),
        );
        ensure!(
            matches!(provider.as_str(), "api" | "ollama"),
            "PERON_PROVIDER harus ollama atau api"
        );
        let mut cfg = saved
            .filter(|c| c.provider == provider)
            .unwrap_or_else(|| Self::defaults(provider == "api"));
        cfg.model = setting("PERON_MODEL", &cfg.model);
        cfg.url = setting("PERON_BASE_URL", &cfg.url)
            .trim_end_matches('/')
            .into();
        cfg.validate_url()?;
        cfg.lookup();
        Ok((cfg, first))
    }
    pub fn save(&self, new_key: bool) -> Result<()> {
        self.validate_url()?;
        #[cfg(windows)]
        if new_key {
            vault::write(&self.url, &self.key)?;
        }
        #[cfg(not(windows))]
        let _ = new_key;
        self.persist(&peron::database::open(DB)?)
            .map_err(peron::database::explain)
    }
    fn persist(&self, db: &Connection) -> Result<()> {
        db.execute_batch("CREATE TABLE IF NOT EXISTS preferences(id INTEGER PRIMARY KEY CHECK(id=1),provider TEXT NOT NULL,model TEXT NOT NULL,url TEXT NOT NULL)")?;
        db.execute(
            "INSERT OR REPLACE INTO preferences VALUES(1,?1,?2,?3)",
            [&self.provider, &self.model, &self.url],
        )?;
        Ok(())
    }
    pub fn model_matches(&self, id: &str) -> bool {
        id == self.model
            || (self.provider == "ollama" && id.strip_suffix(":latest") == Some(&self.model))
    }
    pub async fn models(&self) -> Result<Vec<String>> {
        self.validate_url()?;
        let api = self.provider == "api";
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(5))
            .redirect(reqwest::redirect::Policy::none())
            .build()?;
        let mut req = client.get(format!(
            "{}/{}",
            self.url,
            if api { "models" } else { "api/tags" }
        ));
        if api {
            ensure!(
                !self.key.is_empty(),
                "Isi API key lewat /settings atau PERON_API_KEY"
            );
            req = req.bearer_auth(&self.key);
        }
        let response = req
            .send()
            .await
            .map_err(|_| anyhow::anyhow!("Tidak terhubung. Periksa URL dan server."))?;
        ensure!(
            response.status().is_success(),
            "HTTP {}. Periksa akses dan URL.",
            response.status()
        );
        let json: serde_json::Value = response
            .json()
            .await
            .context("Format daftar model tidak valid")?;
        let (list, name) = if api {
            ("data", "id")
        } else {
            ("models", "name")
        };
        let mut models: Vec<_> = json[list]
            .as_array()
            .context("Daftar model tidak tersedia")?
            .iter()
            .filter_map(|v| v[name].as_str())
            .filter(|s| !s.trim().is_empty() && !s.contains(char::is_control))
            .map(String::from)
            .collect();
        models.sort_unstable();
        models.dedup();
        Ok(models)
    }
}
#[cfg(windows)]
#[path = "vault.rs"]
mod vault;

#[test]
fn settings_no_secret() -> Result<()> {
    let mut cfg = Config::defaults(true);
    cfg.key = "secret".into();
    let db = Connection::open_in_memory()?;
    cfg.persist(&db)?;
    assert_eq!(
        db.prepare("SELECT * FROM preferences")?.column_names(),
        ["id", "provider", "model", "url"]
    );
    cfg.url = "https://secret@localhost".into();
    assert!(cfg.validate_url().is_err());
    Ok(())
}
