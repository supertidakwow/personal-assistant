use super::*;
use crate::recording::Recording;
use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use ratatui::{
    prelude::*,
    widgets::{Block, Paragraph, Wrap},
};
use std::time::{Duration, Instant};

type Job = tokio::task::JoinHandle<(String, Result<(Reply, u64)>)>;

pub async fn dashboard(cfg: Config, first: bool) -> Result<()> {
    ensure!(
        std::io::stdin().is_terminal() && std::io::stdout().is_terminal(),
        "Dashboard memerlukan terminal interaktif. Gunakan peron /help."
    );
    let mut term = ratatui::init();
    let _ = crossterm::execute!(std::io::stdout(), event::EnableBracketedPaste);
    let result = interact(&mut term, cfg, first).await;
    let _ = crossterm::execute!(std::io::stdout(), event::DisableBracketedPaste);
    ratatui::restore();
    result
}

async fn interact(term: &mut ratatui::DefaultTerminal, mut cfg: Config, first: bool) -> Result<()> {
    let mut store = reminders::Store::open()?;
    let color = status::colors_enabled();
    let mut log = vec![
        Line::from("  Ada yang bisa kubantu?".bold()),
        Line::from("  Ketik / untuk melihat perintah atau /settings untuk mengatur Peron.".cyan()),
    ];
    let mut preferences: Option<preferences::Preferences> = None;
    let mut wizard = first.then(|| wizard::Wizard::new(&cfg, "/setup"));
    let mut rail_error = None;
    let mut input = editor::Editor::default();
    let mut history = Vec::new();
    let mut tokens = 0;
    let mut completion = Some(0usize);
    let mut panel: Option<Vec<Line<'static>>> = None;
    let mut busy = false;
    let mut scroll = 0u16;
    let mut rail = String::new();
    let mut tick = None;
    let mut recording: Option<Recording> = None;
    let mut task: Option<Job> = None;
    let mut cancelable = false;
    let mut rx = tokio::sync::mpsc::unbounded_channel().1;
    let mut partial = String::new();
    let start = Instant::now();
    loop {
        #[cfg(windows)]
        if recording
            .as_ref()
            .is_some_and(|rec| rec.monitor.stop_requested())
        {
            if let Some(rec) = recording.take() {
                match rec.stop() {
                    Ok(reply) => log.extend(reply.level.unwrap_or(Level::Info).lines(&reply.text)),
                    Err(e) => log.extend(Level::Error.lines(&format!("{e:#}"))),
                }
                scroll = 0;
            }
        }
        if let Some(rec) = recording.as_mut() {
            if let Some(live) = &rec.live {
                for reply in live.lines.try_iter() {
                    #[cfg(windows)]
                    if let Some(overlay) = &rec.overlay {
                        overlay.caption(&reply.text);
                    }
                    if let Some(level) = reply.level {
                        log.extend(level.lines(&reply.text));
                    } else {
                        log.push(Line::from(reply.text.light_blue()));
                    }
                }
            }
            if let Err(e) = rec.poll() {
                recording = None;
                log.extend(Level::Error.lines(&format!("{e:#}")));
                scroll = 0;
            }
        }
        let now = Local::now();
        if tick != Some(now.timestamp()) {
            tick = Some(now.timestamp());
            let alerts = store.deliver(now.naive_local(), false, |due| {
                for r in due {
                    log.extend(Level::Info.lines(&format!("Pengingat {}  {}", r.time, r.message)));
                    scroll = 0;
                }
                Ok(())
            });
            match alerts.and_then(|_| store.pending()) {
                Err(err) => {
                    let text = format!("Pengingat: {err}");
                    if rail_error.as_ref() != Some(&text) {
                        log.extend(Level::Error.lines(&text));
                        rail_error = Some(text);
                    }
                    rail = "Pengingat tidak tersedia".into();
                }
                Ok(items) => {
                    rail_error = None;
                    rail = format!("{} pengingat", items.len());
                }
            }
        }
        let finished = task.as_ref().is_some_and(|job| job.is_finished());
        while let Ok(progress) = rx.try_recv() {
            match progress {
                Progress::Text(text) => partial.push_str(&text),
                Progress::Tool(state) => log.extend(Level::Info.lines(&state)),
            }
        }
        if finished {
            let (question, result) = task.take().unwrap().await.unwrap_or_else(|_| {
                (
                    String::new(),
                    Err(anyhow::anyhow!("Proses terhenti. Coba lagi.")),
                )
            });
            partial.clear();
            cancelable = false;
            busy = false;
            match result {
                Ok((reply, usage)) => {
                    for (level, line) in &reply.checks {
                        log.extend(level.lines(line));
                    }
                    let text = reply.text;
                    tokens += usage;
                    if reply.level.is_none() && !question.starts_with('/') {
                        history.extend([Message::user(question), Message::assistant(&text)]);
                        history.drain(..history.len().saturating_sub(4));
                    }
                    if let Some(level) = reply.level {
                        log.extend(level.lines(&text));
                    } else {
                        log.push(Line::from("Peron".cyan().bold()));
                        log.extend(markdown::render(&text));
                    }
                }
                Err(e) => log.extend(Level::Error.lines(&format!("{e:#}"))),
            }
            scroll = 0;
        }
        let activity = if busy {
            format!(
                " {} Memproses {} ",
                ["⠋", "⠙", "⠹", "⠸"][(start.elapsed().as_millis() / 120 % 4) as usize],
                if cancelable { "· Esc batal" } else { "" }
            )
        } else {
            String::new()
        };
        let rec = recording
            .as_ref()
            .map(|r| {
                let snap = r.monitor.snapshot();
                format!(
                    "{} {}  ",
                    if snap.paused { "JEDA" } else { "REC" },
                    snap.clock()
                )
            })
            .unwrap_or_default();
        let status = format!(
            " {rec}{} · {}  │  {tokens} token  │  {rail}",
            cfg.provider, cfg.model
        );
        let choices = commands::matches(&input.text);
        let mut display = log.clone();
        if !partial.is_empty() {
            display.push(Line::from("Peron".cyan().bold()));
            display.extend(partial.lines().map(|l| Line::raw(l.to_owned())));
        }
        if let Some(panel) = &panel {
            display = panel.clone();
        } else if let Some(index) = completion.filter(|_| !choices.is_empty()) {
            let selected = index % choices.len();
            let count = usize::from(term.size()?.height.saturating_sub(6)).clamp(1, 5);
            let first = (selected + 1).saturating_sub(count);
            for (i, (cmd, tip)) in choices.iter().enumerate().skip(first).take(count) {
                let row = format!(" {} {cmd:14} {tip}", if selected == i { "❯" } else { " " });
                display.push(if i == selected {
                    Line::from(row.black().on_light_cyan().bold())
                } else {
                    Line::from(row.cyan())
                });
            }
        }
        let modal = wizard
            .as_mut()
            .map(|w| w.view())
            .or_else(|| preferences.as_ref().map(|p| p.view()));
        let active_input = if let Some((lines, field)) = modal {
            display = lines;
            Some(field)
        } else {
            None
        };
        term.draw(|frame| {
            View {
                log: display,
                input: active_input.as_ref().unwrap_or(&input),
                modal: active_input.is_some(),
                editing: wizard
                    .as_ref()
                    .map(|w| w.editing())
                    .or_else(|| preferences.as_ref().map(|p| p.editing()))
                    .unwrap_or(true),
                status,
                activity,
                scroll,
                color,
            }
            .draw(frame)
        })?;
        if !event::poll(Duration::from_millis(100))? {
            continue;
        }
        let key = match event::read()? {
            Event::Paste(s) => {
                if let Some(w) = wizard.as_mut() {
                    w.paste(&s);
                    continue;
                }
                if let Some(p) = preferences.as_mut() {
                    p.paste(&s);
                    continue;
                }
                panel = None;
                completion = Some(0);
                input.insert(&s);
                continue;
            }
            Event::Key(k) => k,
            _ => continue,
        };
        if key.kind == KeyEventKind::Release {
            continue;
        }
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        if let Some(w) = wizard.as_mut()
            && !(ctrl && matches!(key.code, KeyCode::Char('q' | 'c')))
        {
            if key.code == KeyCode::Esc {
                wizard = None;
                continue;
            }
            match w.key(key) {
                Ok(true) => {
                    let w = wizard.take().unwrap();
                    if cfg.provider != w.cfg.provider || cfg.url != w.cfg.url {
                        history.clear();
                    }
                    cfg = w.cfg;
                    log.extend(Level::Success.lines(if w.sync_env {
                        "Pengaturan AI tersimpan di .env dan SQLite. Memeriksa koneksi…"
                    } else {
                        "Pengaturan AI tersimpan. Memeriksa koneksi…"
                    }));
                    preferences = None;
                    if w.offer
                        && !w.install
                        && let Err(e) = background::skip()
                    {
                        log.extend(Level::Warning.lines(&e.to_string()));
                    }
                    if w.install {
                        log.extend(Level::Info.lines("Memasang pengingat latar…"));
                    }
                    let current = cfg.clone();
                    busy = true;
                    task = Some(tokio::spawn(async move {
                        let result = async {
                            if w.install {
                                background::command("install").await?;
                            }
                            Ok((doctor::check(Ok(&current)).await, 0))
                        }
                        .await;
                        ("/setup".into(), result)
                    }));
                }
                Ok(false) => (),
                Err(e) => w.error(e),
            }
            continue;
        }
        if let Some(p) = preferences.as_mut()
            && !(ctrl && matches!(key.code, KeyCode::Char('q' | 'c')))
        {
            use preferences::Action;
            match p.key(key) {
                Action::Stay => (),
                Action::Close => preferences = None,
                Action::Ai(sync) => {
                    let mut w = wizard::Wizard::new(&cfg, "/provider");
                    w.sync_env = sync;
                    wizard = Some(w);
                }
                Action::Service(name) => {
                    preferences = None;
                    busy = true;
                    task = Some(tokio::spawn(async move {
                        (
                            "/background".into(),
                            background::command(name).await.map(|r| (r, 0)),
                        )
                    }));
                }
            }
            continue;
        }
        if panel.is_some() && !matches!(key.code, KeyCode::PageUp | KeyCode::PageDown) {
            panel = None;
            scroll = 0;
            if matches!(key.code, KeyCode::Esc | KeyCode::Enter) {
                continue;
            }
        }
        if let Some(index) = completion.filter(|_| !choices.is_empty()) {
            let n = choices.len();
            match key.code {
                KeyCode::Up => {
                    completion = Some((index + n - 1) % n);
                    continue;
                }
                KeyCode::Down => {
                    completion = Some((index + 1) % n);
                    continue;
                }
                KeyCode::Esc => {
                    completion = None;
                    continue;
                }
                KeyCode::Tab => {
                    input.replace(format!("{} ", choices[index % n].0));
                    completion = None;
                    continue;
                }
                _ => (),
            }
        }
        completion = if matches!(key.code, KeyCode::Up | KeyCode::Down) {
            None
        } else {
            Some(0)
        };
        match key.code {
            KeyCode::Esc if cancelable => {
                task.take().unwrap().abort();
                rx = tokio::sync::mpsc::unbounded_channel().1;
                partial.clear();
                cancelable = false;
                busy = false;
                log.extend(Level::Warning.lines(
                    "Jawaban dibatalkan. Aksi alat yang sudah berjalan mungkin tetap berlaku.",
                ));
            }
            KeyCode::Char('c' | 'q') if ctrl => {
                if let Some(rec) = recording.take() {
                    rec.stop()?;
                }
                return Ok(());
            }
            KeyCode::Char('l') if ctrl && !busy => {
                log.clear();
                history.clear();
                scroll = 0;
            }
            KeyCode::PageUp => scroll = scroll.saturating_add(8),
            KeyCode::PageDown => scroll = scroll.saturating_sub(8),
            KeyCode::Enter if key.modifiers.contains(KeyModifiers::SHIFT) => input.edit(key),
            KeyCode::Enter
                if matches!(
                    input.text.trim(),
                    "/record" | "/pause" | "/resume" | "/stop"
                ) =>
            {
                let result = control_recording(&mut recording, &input.submit());
                scroll = 0;
                log.extend(match result {
                    Ok(reply) => reply.level.unwrap_or(Level::Info).lines(&reply.text),
                    Err(e) => Level::Error.lines(&format!("{e:#}")),
                });
            }
            KeyCode::Enter if !busy && !input.text.trim().is_empty() => {
                let question = input.submit();
                scroll = 0;
                match question.as_str() {
                    "/settings" => {
                        preferences = Some(preferences::Preferences::default());
                        continue;
                    }
                    "/setup" | "/model" | "/provider" => {
                        wizard = Some(wizard::Wizard::new(&cfg, &question));
                        continue;
                    }
                    "/clear" => {
                        log.clear();
                        history.clear();
                        continue;
                    }
                    "/list" | "/history" => {
                        let mut lines = vec![Line::from(
                            if question == "/list" {
                                "Pengingat"
                            } else {
                                "Riwayat sesi"
                            }
                            .cyan()
                            .bold(),
                        )];
                        if question == "/list" {
                            match store.pending() {
                                Ok(items) => {
                                    for item in items {
                                        lines.push(Line::raw(format!(
                                            "{}   {}",
                                            item.time, item.message
                                        )));
                                    }
                                }
                                Err(e) => lines.extend(Level::Error.lines(&e.to_string())),
                            }
                        } else {
                            for entry in input.history.iter().rev().skip(1).rev() {
                                lines.extend(entry.lines().map(|s| Line::raw(s.to_owned())));
                            }
                        }
                        if lines.len() == 1 {
                            lines.push(Line::raw("Belum ada entri."));
                        }
                        lines.push(Line::from("Esc kembali · PgUp/PgDn gulir".dark_gray()));
                        panel = Some(lines);
                        continue;
                    }
                    _ => (),
                }
                log.push(Line::from("Anda".green().bold()));
                log.extend(question.lines().map(|s| Line::raw(s.to_string())));
                if question == "/background install" {
                    log.extend(Level::Info.lines(
                        "Memasang layanan Peron. Kompilasi pertama bisa memakan beberapa menit.",
                    ));
                }
                busy = true;
                scroll = 0;
                let (cfg, history) = (cfg.clone(), history.clone());
                let (tx, receiver) = tokio::sync::mpsc::unbounded_channel();
                rx = receiver;
                cancelable = !question.starts_with('/');
                task = Some(tokio::spawn(async move {
                    let result = ask(Some(tx), cfg, question.clone(), history).await;
                    (question, result)
                }));
            }
            _ => input.edit(key),
        }
    }
}

fn control_recording(recording: &mut Option<Recording>, command: &str) -> Result<Reply> {
    if command == "/record" {
        if recording.is_some() {
            return Ok(Reply::new(Level::Warning, "Rekaman sedang aktif."));
        }
        let mut rec = Recording::start()?;
        let overlay = rec.open_overlay();
        *recording = Some(rec);
        return Ok(match overlay {
            Ok(()) => Reply::new(
                Level::Success,
                "Rekaman aktif. Ketik /pause untuk jeda atau /stop untuk menyimpan.",
            ),
            Err(e) => Reply::new(
                Level::Warning,
                format!("Rekaman aktif tanpa overlay ({e}). Ketik /stop untuk menyimpan."),
            ),
        });
    }
    let Some(rec) = recording.as_ref() else {
        return Ok(Reply::new(Level::Warning, "Tidak ada rekaman aktif."));
    };
    match command {
        "/stop" => recording.take().unwrap().stop(),
        "/pause" | "/resume" => {
            let pause = command == "/pause";
            rec.monitor.pause(pause);
            let text = if pause {
                "Rekaman dijeda. Ketik /resume untuk melanjutkan."
            } else {
                "Rekaman dilanjutkan."
            };
            Ok(Reply::new(Level::Info, text))
        }
        _ => anyhow::bail!("Perintah rekaman tidak dikenal"),
    }
}
struct View<'a> {
    log: Vec<Line<'static>>,
    input: &'a editor::Editor,
    modal: bool,
    editing: bool,
    status: String,
    activity: String,
    scroll: u16,
    color: bool,
}

impl View<'_> {
    fn draw(self, frame: &mut Frame) {
        let area = frame.area();
        if area.width < 5 || area.height < 4 {
            return;
        }
        let (rows, x, y) = self.input.rows((area.width - 3) as usize);
        let lines = rows.len().min(6).min((area.height - 3) as usize);
        let first = (y + 1).saturating_sub(lines);
        let [top, chat, bar, footer] = Layout::vertical([
            Constraint::Length(u16::from(area.height > 7)),
            Constraint::Min(1),
            Constraint::Length(lines as u16 + 1),
            Constraint::Length(1),
        ])
        .areas(area);
        frame.render_widget(
            Line::from(vec![
                "  PERON  ".cyan().bold(),
                concat!("v", env!("CARGO_PKG_VERSION")).dark_gray(),
                if self.modal {
                    "    Esc kembali   Ctrl+Q keluar"
                } else {
                    "    / perintah   ↑↓ riwayat   Ctrl+Q keluar"
                }
                .dark_gray(),
            ]),
            top,
        );
        let selected = if self.modal {
            self.log
                .iter()
                .position(|line| line.to_string().trim_start().starts_with('❯'))
                .map(|i| {
                    Paragraph::new(self.log[..i].to_vec())
                        .wrap(Wrap { trim: false })
                        .line_count(chat.width) as u16
                })
        } else {
            None
        };
        let para = Paragraph::new(self.log).wrap(Wrap { trim: false });
        let offset = para
            .line_count(chat.width)
            .saturating_sub(chat.height as usize)
            .min(u16::MAX as usize) as u16;
        let offset = selected.map_or(offset, |pos| offset.min(pos));
        frame.render_widget(para.scroll((offset.saturating_sub(self.scroll), 0)), chat);
        let content: Vec<_> = rows
            .iter()
            .skip(first)
            .take(lines)
            .enumerate()
            .map(|(i, s)| {
                let prefix = if self.editing && first + i == 0 {
                    "❯ "
                } else {
                    "  "
                };
                Line::from(vec![
                    prefix.cyan().bold(),
                    if self.input.text.is_empty() {
                        if self.modal {
                            "Ketik di sini…"
                        } else {
                            "Tulis pesan atau ketik /…"
                        }
                        .dark_gray()
                    } else {
                        Span::raw(s.as_str())
                    },
                ])
            })
            .collect();
        let block = Block::new()
            .borders(ratatui::widgets::Borders::TOP)
            .border_style(Style::new().cyan())
            .title(self.activity.cyan().bold());
        frame.render_widget(Paragraph::new(content).block(block), bar);
        frame.render_widget(Line::from(self.status).cyan(), footer);
        if self.editing {
            frame.set_cursor_position((bar.x + 2 + x as u16, bar.y + 1 + (y - first) as u16));
        }
        if !self.color {
            for cell in &mut frame.buffer_mut().content {
                cell.fg = Color::Reset;
                cell.bg = Color::Reset;
            }
        }
    }
}

#[test]
fn compact_layout() {
    for (w, h) in [(18, 5), (52, 14), (110, 32)] {
        let mut term = Terminal::new(ratatui::backend::TestBackend::new(w, h)).unwrap();
        let mut input = editor::Editor::default();
        input.insert("halo\n世界");
        term.draw(|f| {
            View {
                log: vec![],
                input: &input,
                modal: false,
                editing: true,
                status: "ollama".into(),
                activity: String::new(),
                scroll: 0,
                color: false,
            }
            .draw(f)
        })
        .unwrap();
        assert!(
            term.backend()
                .buffer()
                .content
                .iter()
                .any(|c| c.symbol() == "界")
        );
    }
}
