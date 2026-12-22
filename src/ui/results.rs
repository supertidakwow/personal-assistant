//! Explicit network commands run outside the AI conversation.
use super::*;
use tokio::task::JoinHandle;

#[derive(Default)]
pub(super) struct Results {
    hits: Vec<tools::Hit>,
    selected: usize,
    title: String,
    detail: Option<Vec<Line<'static>>>,
    offset: u16,
    loading: Option<(Instant, JoinHandle<Result<Reply>>)>,
}

impl Drop for Results {
    fn drop(&mut self) {
        if let Some((_, job)) = self.loading.take() {
            job.abort();
        }
    }
}
impl Results {
    pub fn start(input: &str) -> Self {
        let (cmd, args) = input.split_once(char::is_whitespace).unwrap_or((input, ""));
        let title = match cmd {
            "/search" => "Pencarian web",
            "/news" => "Berita",
            "/finance" => "Harga pasar",
            _ => "Artikel",
        };
        let mut state = Self {
            title: title.to_owned(),
            hits: vec![],
            selected: 0,
            detail: None,
            offset: 0,
            loading: None,
        };
        state.load(cmd, args);
        state
    }
    fn load(&mut self, cmd: &str, args: &str) {
        let (cmd, args) = (cmd.to_owned(), args.to_owned());
        self.offset = 0;
        self.loading = Some((
            Instant::now(),
            tokio::spawn(async move { tools::local(&cmd, &args).await }),
        ));
    }
    pub async fn poll(&mut self) {
        if self
            .loading
            .as_ref()
            .is_some_and(|(_, job)| job.is_finished())
        {
            let (_, job) = self.loading.take().unwrap();
            match job
                .await
                .unwrap_or_else(|_| Err(anyhow::anyhow!("Proses terhenti.")))
            {
                Ok(reply) if !reply.hits.is_empty() => self.hits = reply.hits,
                Ok(reply) => {
                    self.detail = Some(
                        reply
                            .text
                            .lines()
                            .map(|s| Line::raw(format!("  {s}")))
                            .collect(),
                    )
                }
                Err(e) => self.detail = Some(Level::Error.lines(&e.to_string())),
            }
        }
    }
    pub fn pending(&self) -> bool {
        self.loading.is_some()
    }

    pub fn popup<'a>(&'a mut self, form_scroll: &'a mut u16) -> Popup<'a> {
        let mut field = editor::Editor::default();
        let mut lines = vec![Line::raw(if self.hits.is_empty() {
            self.title.clone()
        } else if self.loading.is_some() || self.detail.is_some() {
            "Artikel".into()
        } else {
            format!(
                "{}  ·  {}/{}",
                self.title,
                self.selected + 1,
                self.hits.len()
            )
        })];
        let choices = self.detail.is_none() && self.loading.is_none();
        if let Some((start, _)) = &self.loading {
            let t = start.elapsed();
            let frame = ["⠋", "⠙", "⠹", "⠸"][(t.as_millis() / 120 % 4) as usize];
            lines.push(Line::from(
                format!("  {frame} Mengambil data · {:.1} dtk", t.as_secs_f32()).fg(MINT),
            ));
            field.replace("Esc Batal".into());
        } else if let Some(body) = &self.detail {
            lines.extend_from_slice(body);
            field.replace("Esc Kembali".into());
        } else {
            for (i, h) in self.hits.iter().enumerate() {
                if i == self.selected {
                    lines.push(Line::from(
                        format!("  ❯ {}. {}", i + 1, h.title).fg(MINT).bold(),
                    ));
                    lines.push(Line::from(format!("    {}", h.description()).fg(MUTED)));
                    lines.push(Line::from(format!("    {}", h.url).fg(LILAC)));
                } else {
                    lines.push(Line::raw(format!("    {}. {}", i + 1, h.title)));
                }
            }
            field.replace("↑↓ Pilih  Enter Baca  Esc Tutup".into());
        }
        Popup {
            lines,
            field,
            editing: false,
            choices,
            form_scroll,
            offset: Some(&mut self.offset),
        }
    }
    // Return true when the panel should close.
    pub fn key(&mut self, key: KeyCode) -> bool {
        if key == KeyCode::Esc {
            if let Some((_, job)) = self.loading.take() {
                job.abort();
            } else if self.detail.take().is_none() {
                return true;
            }
            self.offset = 0;
            return self.hits.is_empty();
        }
        if self.pending() {
            return false;
        }
        if self.detail.is_none() {
            match key {
                KeyCode::Enter => {
                    let url = self.hits[self.selected].url.clone();
                    self.load("/browse", &url);
                }
                KeyCode::Up => self.selected = self.selected.saturating_sub(1),
                KeyCode::Down => self.selected = (self.selected + 1).min(self.hits.len() - 1),
                KeyCode::Home => self.selected = 0,
                KeyCode::End => self.selected = self.hits.len() - 1,
                KeyCode::PageUp => {
                    self.offset = self.offset.saturating_sub(5);
                    return false;
                }
                KeyCode::PageDown => {
                    self.offset = self.offset.saturating_add(5);
                    return false;
                }
                _ => return false,
            }
            self.offset = 0;
        } else {
            match key {
                KeyCode::Up => self.offset = self.offset.saturating_sub(1),
                KeyCode::Down => self.offset = self.offset.saturating_add(1),
                KeyCode::PageUp => self.offset = self.offset.saturating_sub(5),
                KeyCode::PageDown => self.offset = self.offset.saturating_add(5),
                KeyCode::Home => self.offset = 0,
                KeyCode::End => self.offset = u16::MAX,
                _ => (),
            }
        }
        false
    }
}

#[tokio::test]
async fn navigate_and_cancel() {
    let mut results = Results::default();
    for i in 0..5 {
        results.hits.push(tools::Hit {
            title: format!("Berita {i}"),
            url: "http://localhost".into(),
            snippet: "Contoh".into(),
            publisher: None,
            published: None,
        });
    }
    results.key(KeyCode::End);
    assert_eq!(results.selected, 4);
    let mut term = Terminal::new(ratatui::backend::TestBackend::new(38, 11)).unwrap();
    term.draw(|f| {
        results
            .popup(&mut 0)
            .draw(f, f.area(), &mut screen::Buttons::default())
    })
    .unwrap();
    let view: String = term
        .backend()
        .buffer()
        .content
        .iter()
        .map(|c| c.symbol())
        .collect();
    assert!(view.contains("Berita 4"), "{view}");
    results.key(KeyCode::Enter);
    assert!(results.pending());
    assert!(!results.key(KeyCode::Esc));
    assert!(!results.pending());
    assert!(results.key(KeyCode::Esc));
    let mut standalone = Results::start("/search demo");
    assert!(standalone.key(KeyCode::Esc));
}
