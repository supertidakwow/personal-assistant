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
        Some(format!(
            "Setup latar gagal. {err:#}\nCoba lagi dengan /background install."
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
    notice: Option<String>,
) -> Result<()> {
    let mut store = reminders::Store::open()?;
    let mut log = vec![Line::from("Peron   Ketik /help untuk bantuan.".cyan())];
    if let Some(text) = notice {
        log.extend(text.lines().map(|s| Line::from(s.to_owned().yellow())));
    }
    let mut input = String::new();
    let mut history = Vec::new();
    let mut tokens = 0;
    let mut busy = false;
    let mut scroll = 0u16;
    let mut rail = String::new();
    let mut tick = None;
    let mut recording: Option<Recording> = None;
    let (tx, mut rx) = tokio::sync::mpsc::channel::<(String, Result<(String, u64)>)>(1);
    let start = Instant::now();
    loop {
        if let Some(rec) = recording.as_mut() {
            if let Some(live) = &rec.live {
                for text in live.lines.try_iter() {
                    #[cfg(windows)]
                    if let Some(overlay) = &rec.overlay {
                        overlay.caption(&text);
                    }
                    log.push(Line::from(text.light_blue()));
                }
            }
            if let Err(e) = rec.poll() {
                recording = None;
                log.push(Line::from(e.to_string().red()));
                scroll = 0;
            }
        }
        let now = Local::now();
        if tick != Some(now.timestamp()) {
            tick = Some(now.timestamp());
            let alerts = store.deliver(now.naive_local(), false, |due| {
                for r in due {
                    log.push(Line::from(format!("⏰ {}", r.message).yellow()));
                    scroll = 0;
                }
                Ok(())
            });
            match alerts.and_then(|_| store.pending()) {
                Err(err) => rail = format!("Pengingat: {err}"),
                Ok(items) => {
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
                Ok((text, usage)) => {
                    tokens += usage;
                    if !question.starts_with('/') {
                        history.extend([Message::user(question), Message::assistant(&text)]);
                        history.drain(..history.len().saturating_sub(4));
                    }
                    log.push(Line::from("Peron".cyan().bold()));
                    log.extend(text.lines().map(|s| Line::from(s.to_owned())));
                }
                Err(e) => log.push(Line::from(format!("{e:#}").red())),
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
                let t = rec.seconds();
                format!(" REC {:02}:{:02} · /stop · {title}", t / 60, t % 60)
                    .red()
                    .bold()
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
            KeyCode::Enter if matches!(input.trim(), "/record" | "/stop") => {
                let result = match input.trim() {
                    "/record" if recording.is_some() => Ok("Rekaman sedang aktif.".to_string()),
                    "/record" => Recording::start().map(|mut rec| {
                        let overlay = rec.open_overlay();
                        recording = Some(rec);
                        match overlay {
                            Ok(()) => "Perekam dimulai. Ketik /stop untuk menyimpan.".into(),
                            Err(e) => format!(
                                "Rekaman aktif tanpa overlay ({e}). Ketik /stop untuk menyimpan."
                            ),
                        }
                    }),
                    _ => match recording.take() {
                        Some(rec) => rec.stop(),
                        None => Ok("Tidak ada rekaman aktif.".into()),
                    },
                };
                input.clear();
                scroll = 0;
                log.push(Line::from(match result {
                    Ok(text) => text.yellow(),
                    Err(e) => format!("{e:#}").red(),
                }));
            }
            KeyCode::Enter if !busy && !input.trim().is_empty() => {
                let question = input.trim().to_owned();
                input.clear();
                log.push(Line::from(format!("Anda   {question}").green()));
                if question == "/background install" {
                    log.push(Line::from(
                        "Memasang layanan Peron. Kompilasi pertama bisa memakan beberapa menit."
                            .yellow(),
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
