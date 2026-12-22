use crate::{Config, background, editor::Editor, settings::OPENAI};
use crossterm::event::{KeyCode as K, KeyEvent};
use ratatui::prelude::*;
use tokio::sync::oneshot;
#[derive(PartialEq, Clone, Copy)]
enum Page {
    Provider,
    Url,
    Model,
    Key,
    Background,
    Review,
}
use Page::*;
pub struct Wizard {
    page: Page,
    pub cfg: Config,
    pub install: bool,
    pub offer: bool,
    pub new_key: bool,
    pub sync_env: bool,
    model_only: bool,
    selected: usize,
    field: Editor,
    models: Vec<String>,
    fetch: Option<oneshot::Receiver<anyhow::Result<Vec<String>>>>,
    note: String,
}
impl Wizard {
    pub fn new(cfg: &Config, command: &str) -> Self {
        let model_only = command == "/model";
        let mut w = Self {
            cfg: cfg.clone(),
            page: Provider,
            install: false,
            offer: command == "/setup" && background::offer(),
            new_key: false,
            sync_env: false,
            model_only,
            selected: if cfg.provider == "ollama" {
                0
            } else if cfg.url == OPENAI {
                1
            } else {
                2
            },
            field: Editor::default(),
            models: vec![],
            fetch: None,
            note: String::new(),
        };
        if model_only {
            w.model();
        }
        w
    }
    pub fn custom_api(cfg: &Config) -> Self {
        let mut w = Self::new(cfg, "/provider");
        w.selected = 2;
        w.choose_provider();
        w
    }
    fn choose_provider(&mut self) {
        let api = self.selected != 0;
        if api != (self.cfg.provider == "api")
            || (api && (self.selected == 1) != (self.cfg.url == OPENAI))
        {
            self.cfg = Config::defaults(api);
            if self.selected == 2 {
                self.cfg.url.clear();
                self.cfg.model.clear();
            }
            self.cfg.lookup();
        }
        if self.selected == 1 {
            self.page = Key;
        } else {
            self.page = Url;
            self.field.replace(self.cfg.url.clone());
        }
    }
    fn model(&mut self) {
        self.page = Model;
        self.field.replace(self.cfg.model.clone());
        self.refresh_models();
    }
    fn refresh_models(&mut self) {
        self.note.clear();
        let cfg = self.cfg.clone();
        let (mut tx, rx) = oneshot::channel();
        self.fetch = Some(rx);
        tokio::spawn(async move {
            tokio::select! {
                _=tx.closed()=>(),
                result=cfg.models()=>{let _=tx.send(result);}
            }
        });
    }

    fn poll_models(&mut self) {
        let Some(rx) = &mut self.fetch else { return };
        let result = match rx.try_recv() {
            Ok(result) => result,
            Err(oneshot::error::TryRecvError::Empty) => return,
            Err(oneshot::error::TryRecvError::Closed) => Err(anyhow::anyhow!("Pemuatan terhenti.")),
        };
        self.fetch = None;
        match result {
            Ok(items) => {
                self.models = items;
                if self.models.is_empty() {
                    self.note =
                        "Penyedia belum menampilkan model. Ketik nama model secara manual.".into();
                }
            }
            Err(err) => {
                self.note = format!("{err} Ketik nama model atau tekan F5 untuk mencoba lagi.")
            }
        }
    }

    fn position(&self) -> Option<usize> {
        self.models.iter().position(|m| {
            m == &self.field.text
                || (self.field.text == self.cfg.model && self.cfg.model_matches(m))
        })
    }

    pub fn has_choices(&self) -> bool {
        self.page == Provider || (self.page == Model && !self.models.is_empty())
    }
    pub fn editing(&self) -> bool {
        matches!(self.page, Key | Model | Url)
    }
    pub fn view(&mut self) -> (Vec<Line<'static>>, Editor) {
        if self.page == Model {
            self.poll_models();
        }
        let title = match self.page {
            Provider => "Di mana Peron menjalankan AI?",
            Url if self.selected == 2 => "API kustom · Masukkan URL dasar server.",
            Url => "Alamat server Ollama",
            Key => {
                if cfg!(windows) {
                    "Kunci API · Disimpan di Windows Credential Manager."
                } else {
                    "Kunci API · Berlaku selama sesi ini."
                }
            }
            Model => "Pilih model dengan ↑↓ atau ketik namanya.",
            Background => "Tetap kirim pengingat saat Peron ditutup?  [y/N]",
            Review => "Sudah sesuai?",
        };
        let mut lines = vec![
            Line::from(
                if self.sync_env {
                    "  Pengaturan  /  Variabel .env  /  Model & API"
                } else {
                    "  Pengaturan  /  Model & API"
                }
                .cyan()
                .bold(),
            ),
            Line::raw(format!(
                "  {} · {} · {}",
                self.cfg.provider, self.cfg.model, self.cfg.url
            )),
            Line::raw(""),
            Line::from(format!("  {title}").bold()),
        ];
        if self.page == Url && self.selected == 2 {
            lines.push(Line::from("  Contoh  https://api.example.com/v1".cyan()));
            lines.push(Line::raw(
                "  Peron menambahkan /models dan /chat/completions otomatis.",
            ));
            lines.push(Line::raw(
                "  Gunakan HTTPS dan hanya hubungkan server tepercaya.",
            ));
        }
        if self.page == Provider {
            for (i, label) in ["Ollama", "OpenAI", "API kustom · kompatibel OpenAI"]
                .iter()
                .enumerate()
            {
                lines.push(if i == self.selected {
                    Line::from(format!("  ❯ {label} ").black().on_light_cyan().bold())
                } else {
                    Line::raw(format!("    {label}"))
                });
            }
        }
        if self.page == Model {
            if self.fetch.is_some() {
                lines.push(Line::from("  Memuat daftar model…".cyan()));
            }
            let pos = self.position();
            let n = self.models.len();
            if n > 0 {
                let start = pos.unwrap_or(0).saturating_sub(2).min(n.saturating_sub(5));
                lines.push(Line::from(
                    format!(
                        "  {}–{} dari {n} model   ·   PgUp/PgDn Geser   F5 Muat ulang",
                        start + 1,
                        (start + 5).min(n)
                    )
                    .cyan(),
                ));
                for (i, m) in self.models.iter().enumerate().skip(start).take(5) {
                    let active = if self.cfg.model_matches(m) {
                        "  · aktif"
                    } else {
                        ""
                    };
                    lines.push(if Some(i) == pos {
                        Line::from(format!("  ❯ {m}{active} ").black().on_light_cyan().bold())
                    } else {
                        Line::raw(format!("    {m}{active}"))
                    });
                }
            }
        }
        if self.page == Key {
            lines.push(Line::raw(
                "Enter untuk meminta daftar model dari server ini.",
            ));
        }
        if self.page == Key && !self.cfg.key.is_empty() {
            lines.push(Line::raw("Biarkan kosong untuk memakai kunci yang ada."));
        }
        if self.page == Review {
            if self.install {
                lines.push(Line::raw("Pengingat latar akan dipasang."));
            }
            lines.push(Line::raw(if self.sync_env {
                "Penyedia, URL, dan model akan ditulis ke .env dan SQLite."
            } else {
                "Peron akan menyimpan pilihan di SQLite. Terminal dan .env tetap lebih diutamakan."
            }));
            if self.new_key && !crate::setting("PERON_API_KEY", "").is_empty() {
                lines.push(Line::from(
                    "PERON_API_KEY tetap diutamakan saat Peron dibuka ulang.".yellow(),
                ));
            }
        }
        if !self.note.is_empty() {
            lines.push(Line::from(self.note.clone().yellow()));
        }
        if matches!(self.page, Key | Model | Url) {
            lines.push(Line::from(
                "Enter Lanjut   Ctrl+U Kosongkan   Esc Batal".dark_gray(),
            ));
            return (lines, self.field.preview(self.page == Key));
        }
        let mut editor = Editor::default();
        editor.replace(match self.page {
            Provider => "↑↓ Pilih   Enter Lanjut   Esc Batal".into(),
            Review => "Enter Simpan   Esc Batal".into(),
            Background => format!(
                "{}   ↑↓ Ubah   Enter Lanjut",
                if self.install { "Ya" } else { "Tidak" }
            ),
            _ => unreachable!(),
        });
        (lines, editor)
    }
    pub fn paste(&mut self, s: &str) {
        if matches!(self.page, Key | Url | Model) {
            self.field.insert(s.lines().next().unwrap_or("").trim());
        }
    }
    pub fn key(&mut self, k: KeyEvent) -> anyhow::Result<bool> {
        self.note.clear();
        match k.code {
            K::F(5) if self.page == Model => self.refresh_models(),
            K::Up | K::Down | K::PageUp | K::PageDown
                if self.page == Model && !self.models.is_empty() =>
            {
                let last = self.models.len() - 1;
                let idx = match (self.position(), k.code) {
                    (Some(i), K::PageUp) => i.saturating_sub(5),
                    (Some(i), K::PageDown) => (i + 5).min(last),
                    (Some(i), K::Up) if i > 0 => i - 1,
                    (Some(i), K::Down) if i < last => i + 1,
                    (_, K::Up | K::PageUp) => last,
                    _ => 0,
                };
                self.field.replace(self.models[idx].clone());
            }
            K::Up | K::Down => {
                let down = k.code == K::Down;
                match self.page {
                    Provider => self.selected = (self.selected + if down { 1 } else { 2 }) % 3,
                    Background => self.install = !self.install,
                    _ => (),
                }
            }
            K::Enter => {
                let value = self.field.text.trim().to_owned();
                match self.page {
                    Provider => self.choose_provider(),
                    Url => {
                        let mut draft = self.cfg.clone();
                        draft.url = value.trim_end_matches('/').into();
                        if self.selected == 2
                            && let Some(base) = draft.url.strip_suffix("/chat/completions")
                        {
                            draft.url = base.to_owned();
                        }
                        draft.validate_url()?;
                        if draft.url != self.cfg.url {
                            draft.lookup();
                        }
                        self.cfg = draft;
                        self.field = Editor::default();
                        if self.cfg.provider == "api" {
                            self.page = Key;
                        } else {
                            self.model();
                        }
                    }
                    Key => {
                        anyhow::ensure!(
                            !value.is_empty() || !self.cfg.key.is_empty(),
                            "Masukkan kunci API untuk melanjutkan."
                        );
                        if !value.is_empty() {
                            self.cfg.key = value;
                            self.new_key = true;
                        }
                        self.field = Editor::default();
                        self.model();
                    }
                    Model => {
                        anyhow::ensure!(!value.is_empty(), "Masukkan nama model.");
                        self.fetch = None;
                        self.cfg.model = value;
                        self.page = if self.offer && !self.model_only {
                            Background
                        } else {
                            Review
                        };
                    }
                    Background => self.page = Review,
                    Review => {
                        if self.sync_env {
                            let base = crate::setting("PERON_BASE_URL", OPENAI);
                            anyhow::ensure!(
                                crate::setting("PERON_API_KEY", "").is_empty()
                                    || base.trim_end_matches('/') == self.cfg.url,
                                "URL berbeda dari alamat untuk PERON_API_KEY. Pisahkan kunci lama dari .env atau terminal sebelum mengganti URL."
                            );
                            let [provider, url, model] = crate::environment::AI;
                            crate::environment::save(&[
                                (provider, &self.cfg.provider),
                                (url, &self.cfg.url),
                                (model, &self.cfg.model),
                            ])?;
                        }
                        if let Err(err) = self.cfg.save(self.new_key) {
                            if self.sync_env {
                                return Err(err.context(".env sudah diperbarui. Gagal menyimpan ke SQLite atau pengelola kunci."));
                            }
                            return Err(err);
                        }
                        return Ok(true);
                    }
                }
            }
            K::Char('y' | 'Y' | 'n' | 'N') if self.page == Background => {
                self.install = matches!(k.code, K::Char('y' | 'Y'))
            }
            K::Char('u')
                if k.modifiers
                    .contains(crossterm::event::KeyModifiers::CONTROL) =>
            {
                self.field = Editor::default()
            }
            _ if matches!(self.page, Key | Url | Model)
                && !k
                    .modifiers
                    .contains(crossterm::event::KeyModifiers::CONTROL) =>
            {
                self.field.edit(k)
            }
            _ => (),
        }
        Ok(false)
    }
    pub fn error(&mut self, err: anyhow::Error) {
        self.note = err.to_string();
    }
}
#[test]
fn mask_key() {
    let mut w = Wizard::new(&Config::defaults(true), "/settings");
    w.key(K::Enter.into()).unwrap();
    w.paste("private-key");
    let (lines, input) = w.view();
    assert!(!format!("{lines:?}{}", input.text).contains("private-key"));
    assert!(input.history.is_empty());
    assert!(!w.install);
}

#[cfg(test)]
mod model_tests {
    use super::*;
    use axum::{
        Json, Router,
        http::{HeaderMap, StatusCode},
        routing::get,
    };
    use serde_json::json;
    use std::time::Duration;

    async fn wait_for_list(w: &mut Wizard) {
        tokio::time::timeout(Duration::from_secs(3), async {
            while w.fetch.is_some() {
                w.poll_models();
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn active_provider_and_navigation() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let app=Router::new()
            .route("/api/tags",get(|headers:HeaderMap|async move{
                assert!(headers.get("authorization").is_none());
                Json(json!({"models":[{"name":"local:latest"},{"name":"other:latest"}]}))
            }))
            .route("/custom/v1/models",get(|headers:HeaderMap|async move{
                assert_eq!(headers["authorization"],"Bearer fixture");
                Json(json!({"data":[{"id":"z"},{"id":"a"},{"id":"d"},{"id":"b"},{"id":"c"},{"id":"e"},{"id":"f"},{"id":"a"},{"id":" "},{"id":"bad\nname"}]}))
            }))
            .route("/denied/models",get(||async{(StatusCode::UNAUTHORIZED,"private error body")}));
        let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let mut cfg = Config::defaults(false);
        cfg.url = base.clone();
        cfg.model = "local".into();
        let mut w = Wizard::new(&cfg, "/model");
        wait_for_list(&mut w).await;
        assert_eq!(w.models, ["local:latest", "other:latest"]);
        assert_eq!(w.position(), Some(0));
        w.key(K::Down.into()).unwrap();
        assert_eq!(w.field.text, "other:latest");

        let mut cfg = Config::defaults(true);
        cfg.url = format!("{base}/custom/v1");
        cfg.key = "fixture".into();
        cfg.model = "a".into();
        let mut w = Wizard::new(&cfg, "/model");
        wait_for_list(&mut w).await;
        assert_eq!(w.models, ["a", "b", "c", "d", "e", "f", "z"]);
        assert!(
            w.view()
                .0
                .iter()
                .any(|l| l.to_string().contains("a  · aktif"))
        );
        w.key(K::PageDown.into()).unwrap();
        assert_eq!(w.field.text, "f");
        w.key(K::F(5).into()).unwrap();
        wait_for_list(&mut w).await;
        assert_eq!(w.field.text, "f");
        w.key(K::Enter.into()).unwrap();
        assert!(w.page == Review);
        assert_eq!(w.cfg.model, "f");
        assert_eq!(cfg.model, "a");

        cfg.url = format!("{base}/denied");
        let mut w = Wizard::new(&cfg, "/model");
        wait_for_list(&mut w).await;
        assert!(
            w.note.contains("401") && !w.note.contains("private") && !w.note.contains("fixture")
        );
        w.field.replace("manual".into());
        w.key(K::Enter.into()).unwrap();
        assert_eq!(w.cfg.model, "manual");
        task.abort();
    }
}

#[test]
fn custom_endpoint_keeps_keys_scoped_to_the_server() {
    let mut original = Config::defaults(true);
    original.key = "private-token".into();
    let mut w = Wizard::custom_api(&original);
    assert!(w.page == Url);
    assert!(w.cfg.key.is_empty());
    w.paste("https://example.org/custom/v1/chat/completions/");
    w.key(K::Enter.into()).unwrap();
    assert_eq!(w.cfg.url, "https://example.org/custom/v1");
    assert!(w.page == Key);
    assert!(w.cfg.key.is_empty());
    assert!(w.key(K::Enter.into()).is_err());
    assert_eq!(original.key, "private-token");
}
