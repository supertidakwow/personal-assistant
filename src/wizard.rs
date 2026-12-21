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
    fn model(&mut self) {
        self.page = Model;
        self.field.replace(self.cfg.model.clone());
        if self.cfg.provider == "ollama" {
            let cfg = self.cfg.clone();
            let (tx, rx) = oneshot::channel();
            self.fetch = Some(rx);
            tokio::spawn(async move {
                let _ = tx.send(cfg.models().await);
            });
        }
    }
    pub fn view(&mut self) -> (Vec<Line<'static>>, Editor) {
        if let Some(rx) = &mut self.fetch
            && let Ok(result) = rx.try_recv()
        {
            self.fetch = None;
            if let Ok(items) = result {
                self.models = items;
            }
            if self.models.is_empty() {
                self.note = "Daftar model tidak tersedia. Isi manual.".into();
            }
        }
        let title = match self.page {
            Provider => "1/4  Provider · ↑↓ pilih",
            Url => "2/4  URL server · gunakan HTTPS untuk server eksternal",
            Key => {
                if cfg!(windows) {
                    "2/4  API key · Windows Credential Manager"
                } else {
                    "2/4  API key · hanya sesi ini di luar Windows"
                }
            }
            Model => "2/4  Model · ↑↓ pilih atau ketik manual",
            Background => "3/4  Pasang pengingat otomatis saat login Windows? [y/N]",
            Review => "4/4  Enter simpan dan periksa · Esc batalkan",
        };
        let mut lines = vec![
            Line::from("  PERON   Pengaturan".cyan().bold()),
            Line::raw(format!(
                "{} · {} · {}",
                self.cfg.provider, self.cfg.model, self.cfg.url
            )),
            Line::raw("Enter lanjut · Ctrl+U kosongkan · Esc batal"),
            Line::from(title.bold()),
        ];
        if self.page == Provider {
            for (i, label) in ["Ollama", "OpenAI", "API kompatibel OpenAI"]
                .iter()
                .enumerate()
            {
                lines.push(Line::raw(format!(
                    "{} {label}",
                    if i == self.selected { "❯" } else { " " }
                )));
            }
        }
        if self.page == Model {
            if self.fetch.is_some() {
                lines.push(Line::raw("Memuat model…"));
            }
            let start = self
                .models
                .iter()
                .position(|m| m == &self.field.text)
                .unwrap_or(0)
                .saturating_sub(2);
            for m in self.models.iter().skip(start).take(5) {
                lines.push(Line::raw(format!(
                    "{} {m}",
                    if m == &self.field.text { "❯" } else { " " }
                )));
            }
        }
        if self.page == Key && !self.cfg.key.is_empty() {
            lines.push(Line::raw("Enter untuk memakai kunci yang ada."));
        }
        if self.page == Review {
            if self.install {
                lines.push(Line::raw("Pengingat latar akan dipasang."));
            }
            lines.push(Line::raw(
                "Saat mulai ulang, variabel lingkungan dan .env diprioritaskan.",
            ));
        }
        if !self.note.is_empty() {
            lines.push(Line::from(self.note.clone().yellow()));
        }
        if matches!(self.page, Key | Model | Url) {
            return (lines, self.field.preview(self.page == Key));
        }
        let mut editor = Editor::default();
        editor.replace(match self.page {
            Provider | Review => "↵".into(),
            Background => if self.install { "Ya" } else { "Tidak" }.into(),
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
            K::Up | K::Down => {
                let down = k.code == K::Down;
                match self.page {
                    Provider => self.selected = (self.selected + if down { 1 } else { 2 }) % 3,
                    Model if !self.models.is_empty() => {
                        let n = self.models.len();
                        let idx = self
                            .models
                            .iter()
                            .position(|m| m == &self.field.text)
                            .map_or(if down { 0 } else { n - 1 }, |i| {
                                (i + if down { 1 } else { n - 1 }) % n
                            });
                        self.field.replace(self.models[idx].clone());
                    }
                    Background => self.install = !self.install,
                    _ => (),
                }
            }
            K::Enter => {
                let value = self.field.text.trim().to_owned();
                match self.page {
                    Provider => {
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
                    Url => {
                        let mut draft = self.cfg.clone();
                        draft.url = value.trim_end_matches('/').into();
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
                            "Masukkan API key."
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
                        self.cfg.model = value;
                        self.page = if self.offer && !self.model_only {
                            Background
                        } else {
                            Review
                        };
                    }
                    Background => self.page = Review,
                    Review => {
                        self.cfg.save(self.new_key)?;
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
