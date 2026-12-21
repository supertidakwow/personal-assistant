use super::*;
use crate::recording::Recording;
use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use ratatui::{
    prelude::*,
    widgets::{Block, Paragraph, Wrap},
};
use std::time::{Duration, Instant};

pub async fn dashboard(cfg: Config) -> Result<()> {
    let notice = background::setup().await.unwrap_or_else(|err| {
        Some(Reply::new(
            Level::Error,
            format!("Setup latar gagal. {err:#}\nCoba lagi dengan /background install."),
        ))
    });
    let mut term = ratatui::init();
    let result = interact(&mut term, cfg, notice).await;
    ratatui::restore();
    result
}

async fn interact(
    term: &mut ratatui::DefaultTerminal,
    cfg: Config,
    notice: Option<Reply>,
) -> Result<()> {
    let mut store = reminders::Store::open()?;
    let color = status::colors_enabled();
    let mut log = Level::Info.lines("Peron   Ketik /help untuk bantuan.");
    if let Some(reply) = notice {
        log.extend(reply.level.unwrap_or(Level::Info).lines(&reply.text));
    }
    let mut rail_error = None;
    let mut input = String::new();
    let mut history = Vec::new();
    let mut tokens = 0;
    let mut busy = false;
    let mut scroll = 0u16;
    let mut rail = String::new();
    let mut tick = None;
    let mut recording: Option<Recording> = None;
    let (tx, mut rx) = tokio::sync::mpsc::channel::<(String, Result<(Reply, u64)>)>(1);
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
                    rail = format!(
                        "{}\n\n{}\n{}\n{tokens} token\n\nPengingat\n",
                        now.format("%H:%M:%S"),
                        cfg.provider,
                        cfg.model
                    );
                    for r in items {
                        rail.push_str(&format!("{} {}\n", r.time, r.message));
                    }
                }
            }
        }
        if let Ok((question, result)) = rx.try_recv() {
            busy = false;
            match result {
                Ok((reply, usage)) => {
                    let text = reply.text;
                    tokens += usage;
                    if !question.starts_with('/') {
                        history.extend([Message::user(question), Message::assistant(&text)]);
                        history.drain(..history.len().saturating_sub(4));
                    }
                    if let Some(level) = reply.level {
                        log.extend(level.lines(&text));
                    } else {
                        log.push(Line::from("Peron".cyan().bold()));
                        log.extend(text.lines().map(|s| Line::from(s.to_owned())));
                    }
                }
                Err(e) => log.extend(Level::Error.lines(&format!("{e:#}"))),
            }
            scroll = 0;
        }
        term.draw(|frame| {
            let [top, bottom] =
                Layout::vertical([Constraint::Min(1), Constraint::Length(3)]).areas(frame.area());
            let [chat, side] = Layout::horizontal([
                Constraint::Min(1),
                Constraint::Length(if top.width >= 70 { 25 } else { 0 }),
            ])
            .areas(top);
            let para = Paragraph::new(log.clone()).wrap(Wrap { trim: false });
            let offset = para
                .line_count(chat.width)
                .saturating_sub(chat.height as usize) as u16;
            frame.render_widget(para.scroll((offset.saturating_sub(scroll), 0)), chat);
            if side.width > 0 {
                frame.render_widget(
                    Paragraph::new(rail.as_str())
                        .wrap(Wrap { trim: true })
                        .block(Block::bordered().title(" Peron "))
                        .dark_gray(),
                    side,
                );
            }
            let title = if busy {
                ["· Berpikir", "·· Berpikir", "··· Berpikir"]
                    [(start.elapsed().as_millis() / 300 % 3) as usize]
            } else {
                " Pesan "
            };
            let title = if let Some(rec) = &recording {
                let state = rec.monitor.snapshot();
                if state.paused {
                    format!(" JEDA {} · /resume · /stop ", state.clock())
                        .yellow()
                        .bold()
                } else {
                    format!(" REC {} · /pause · /stop · {title}", state.clock())
                        .red()
                        .bold()
                }
            } else {
                title.cyan()
            };
            let bar = Paragraph::new(input.as_str())
                .block(Block::bordered().title(title))
                .cyan();
            let width = Line::from(input.as_str()).width() as u16;
            let x = width.min(bottom.width.saturating_sub(3));
            frame.render_widget(bar.scroll((0, width - x)), bottom);
            if bottom.width > 2 && bottom.height > 2 {
                frame.set_cursor_position((bottom.x + x + 1, bottom.y + 1));
            }
            if !color {
                for cell in &mut frame.buffer_mut().content {
                    cell.fg = Color::Reset;
                    cell.bg = Color::Reset;
                }
            }
        })?;
        if !event::poll(Duration::from_millis(100))? {
            continue;
        }
        let Event::Key(key) = event::read()? else {
            continue;
        };
        if key.kind == KeyEventKind::Release {
            continue;
        }
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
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
            KeyCode::Char(c) if !ctrl => input.push(c),
            KeyCode::Backspace => {
                input.pop();
            }
            KeyCode::Enter
                if matches!(input.trim(), "/record" | "/pause" | "/resume" | "/stop") =>
            {
                let result = control_recording(&mut recording, input.trim());
                input.clear();
                scroll = 0;
                log.extend(match result {
                    Ok(reply) => reply.level.unwrap_or(Level::Info).lines(&reply.text),
                    Err(e) => Level::Error.lines(&format!("{e:#}")),
                });
            }
            KeyCode::Enter if !busy && !input.trim().is_empty() => {
                let question = input.trim().to_owned();
                input.clear();
                log.push(Line::from(format!("Anda   {question}").green()));
                if question == "/background install" {
                    log.extend(Level::Info.lines(
                        "Memasang layanan Peron. Kompilasi pertama bisa memakan beberapa menit.",
                    ));
                }
                busy = true;
                scroll = 0;
                let (cfg, history, tx) = (cfg.clone(), history.clone(), tx.clone());
                tokio::spawn(async move {
                    let result = ask(cfg, question.clone(), history).await;
                    let _ = tx.send((question, result)).await;
                });
            }
            _ => (),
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
