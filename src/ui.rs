use super::*;
use crate::recording::Recording;
use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use ratatui::prelude::*;
mod results;
mod screen;
use screen::{LILAC, MINT, MUTED, Popup, View};
use std::time::{Duration, Instant};

type Job = tokio::task::JoinHandle<(String, Result<(Reply, u64)>)>;

pub async fn dashboard(cfg: Config, first: bool) -> Result<()> {
    ensure!(
        std::io::stdin().is_terminal() && std::io::stdout().is_terminal(),
        "Dashboard memerlukan terminal interaktif. Gunakan peron /help."
    );
    let mut term = ratatui::init();
    let _ = crossterm::execute!(
        std::io::stdout(),
        event::EnableBracketedPaste,
        event::EnableMouseCapture
    );
    let result = interact(&mut term, cfg, first).await;
    let _ = crossterm::execute!(
        std::io::stdout(),
        event::DisableMouseCapture,
        event::DisableBracketedPaste
    );
    ratatui::restore();
    result
}

fn open_sessions(log: &mut Vec<Line<'static>>) -> Option<sessions::Sessions> {
    if setting("PERON_CHAT_SAVE", "true") == "true" {
        match peron::database::open("reminder/peron.sqlite3").and_then(sessions::Sessions::open) {
            Ok(s) => Some(s),
            Err(e) => {
                log.extend(Level::Warning.lines(&format!("Penyimpanan chat tidak tersedia. {e}")));
                None
            }
        }
    } else {
        None
    }
}

async fn interact(term: &mut ratatui::DefaultTerminal, mut cfg: Config, first: bool) -> Result<()> {
    // Initialize TLS off the UI thread. No provider request until needed.
    tokio::spawn(async {
        let _ = settings::http_client().await;
    });
    let mut store = reminders::Store::open()?;
    let color = status::colors_enabled();
    let mut log = Vec::new();
    let mut sessions = open_sessions(&mut log);
    let mut preferences: Option<preferences::Preferences> = None;
    let mut wizard = first.then(|| wizard::Wizard::new(&cfg, "/setup"));
    let mut rail_error = None;
    let mut input = editor::Editor::default();
    let mut history = Vec::new();
    let mut tokens = 0;
    let mut completion = Some(0usize);
    let mut results: Option<results::Results> = None;
    let mut panel: Option<Vec<Line<'static>>> = None;
    let mut form_scroll = u16::MAX;
    let mut panel_offset = 0u16;
    let mut busy = false;
    let mut scroll = 0u16;
    let mut rail = String::new();
    let mut tick = None;
    let mut recording: Option<Recording> = None;
    let mut task: Option<Job> = None;
    let mut cancelable = false;
    let mut rx = tokio::sync::mpsc::unbounded_channel().1;
    let mut partial = String::new();
    let mut start = Instant::now();
    let mut first_text = None;
    let mut tool_activity = None;
    let mut action = String::new();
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
                Progress::Text(text) => {
                    if !text.is_empty() {
                        first_text.get_or_insert_with(|| start.elapsed());
                    }
                    partial.push_str(&text);
                }
                Progress::Activity(label) => tool_activity = Some(label),
                Progress::Tool(level, status) => {
                    tool_activity = None;
                    log.extend(level.lines(&status));
                }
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
                        if let Some(s) = &mut sessions
                            && let Err(e) = s.append(&question, &text, &cfg.model)
                        {
                            log.extend(Level::Warning.lines(&format!("Chat gagal disimpan. {e}")));
                        }
                        history.extend([Message::user(question), Message::assistant(&text)]);
                        history.drain(..history.len().saturating_sub(preferences::context_limit()));
                    }
                    if let Some(level) = reply.level {
                        log.extend(level.lines(&text));
                    } else {
                        let mut meta =
                            format!("  {} · {:.1} dtk", cfg.model, start.elapsed().as_secs_f32());
                        if let Some(delay) = first_text {
                            meta.push_str(&format!(
                                " · teks pertama {:.1} dtk",
                                delay.as_secs_f32()
                            ));
                        }
                        if usage > 0 {
                            meta.push_str(&format!(" · {usage} token"));
                        }
                        log.push(Line::raw(""));
                        if setting("PERON_CHAT_DETAILS", "true") != "true" {
                            meta.clear();
                        }
                        log.push(Line::from(vec![
                            " ◆ Peron ".fg(MINT).bold(),
                            meta.fg(MUTED),
                        ]));
                        log.extend(markdown::render(&text).into_iter().map(|mut l| {
                            l.spans.insert(0, Span::raw("  "));
                            l
                        }));
                    }
                }
                Err(e) => log.extend(Level::Error.lines(&format!("{e:#}"))),
            }
            scroll = 0;
        }
        let choices = commands::matches(&input.text);
        let menu = completion.is_some() && !choices.is_empty();
        let (exact, requires_args) = selection(&input, &choices, completion);
        let activity = if wizard.is_some() || preferences.is_some() || panel.is_some() {
            String::new()
        } else if exact && !requires_args {
            " Enter Jalankan · Esc Tutup ".into()
        } else if menu {
            " ↑↓ Pilih · Tab Isi · Esc Tutup ".into()
        } else if busy {
            let elapsed = start.elapsed();
            let stage = if !cancelable {
                action.as_str()
            } else if let Some(label) = &tool_activity {
                label.as_str()
            } else if partial.is_empty() {
                "Menunggu model"
            } else {
                "Menulis jawaban"
            };
            let spinner = ["⠋", "⠙", "⠹", "⠸"][(elapsed.as_millis() / 120 % 4) as usize];
            format!(
                " {spinner} {stage} · {:.1} dtk{} ",
                elapsed.as_secs_f32(),
                if cancelable { " · Esc Batal" } else { "" }
            )
        } else if input.text.starts_with("/search ") {
            " /search topik · Enter Cari ".into()
        } else if input.text.starts_with("/news ") {
            " /news topik · Enter Cari berita ".into()
        } else if input.text.starts_with("/finance ") {
            " /finance IHSG atau BBCA.JK ".into()
        } else if input.text.starts_with("/browse ") {
            " /browse https://… · Enter Baca ".into()
        } else if input.text.starts_with("/remind ") {
            " /remind HH:MM pesan · Enter Simpan ".into()
        } else if input.text.starts_with("/delete ") {
            " /delete HH:MM · Enter Hapus ".into()
        } else if input.text.starts_with("/transcribe ") {
            " /transcribe lokasi berkas audio ".into()
        } else {
            " Enter Kirim · Ctrl+J Baris baru ".into()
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
        let mut display = log.clone();
        if !partial.is_empty() {
            display.push(Line::raw(""));
            display.push(Line::from(vec![
                " ◆ Peron ".fg(MINT).bold(),
                format!("  {}", cfg.model).fg(MUTED),
            ]));
            display.extend(partial.lines().map(|l| Line::raw(format!("  {l}"))));
        }
        let loading = results.as_ref().is_some_and(results::Results::pending);
        let popup = if let Some(r) = results.as_mut() {
            r.poll().await;
            Some(r.popup(&mut form_scroll))
        } else if let Some(w) = wizard.as_mut() {
            let (lines, field) = w.view();
            Some(Popup {
                lines,
                field,
                choices: w.has_choices(),
                form_scroll: &mut form_scroll,
                editing: w.editing(),
                offset: None,
            })
        } else if let Some(p) = preferences.as_mut() {
            p.poll_devices();
            let (lines, field) = p.view();
            Some(Popup {
                lines,
                field,
                choices: p.has_choices(),
                form_scroll: &mut form_scroll,
                editing: p.editing(),
                offset: None,
            })
        } else {
            panel.as_ref().map(|lines| {
                let mut field = editor::Editor::default();
                field.replace("Esc  Kembali ke chat".into());
                Popup {
                    choices: false,
                    form_scroll: &mut form_scroll,
                    lines: lines.clone(),
                    field,
                    editing: false,
                    offset: Some(&mut panel_offset),
                }
            })
        };
        let form = popup
            .as_ref()
            .is_some_and(|p| !p.choices && p.offset.is_none());
        let mut buttons = screen::Buttons::default();
        let provider = cfg.provider_label();
        term.draw(|frame| {
            View {
                cards: sessions.as_ref().map_or(&[], |s| s.cards.as_slice()),
                log: display,
                input: &input,
                popup,
                commands: &choices,
                selected: completion,
                provider: &provider,
                model: &cfg.model,
                recording: &rec,
                rail: &rail,
                busy: busy || loading,
                activity,
                scroll: &mut scroll,
                color,
            }
            .draw(frame, &mut buttons)
        })?;
        // Wake quickly for the first token without redrawing an unchanged
        // transcript 50 times a second while the provider is still loading.
        let mut ready = false;
        for _ in 0..if cancelable { 5 } else { 1 } {
            ready = event::poll(Duration::from_millis(if cancelable { 20 } else { 100 }))?;
            if ready || !rx.is_empty() || task.as_ref().is_some_and(|job| job.is_finished()) {
                break;
            }
        }
        if !ready {
            continue;
        }
        let key = match event::read()? {
            Event::Paste(_) if results.is_some() => continue,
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
            Event::Mouse(mouse) if let Some(n) = buttons.session(mouse) => KeyCode::F(n).into(),
            Event::Mouse(mouse) => {
                let Some(code) = buttons.key(mouse) else {
                    continue;
                };
                if form {
                    form_scroll = if code == KeyCode::Up {
                        form_scroll.saturating_sub(1)
                    } else {
                        form_scroll.saturating_add(1)
                    };
                    continue;
                }
                if results.is_none()
                    && panel.is_none()
                    && wizard.is_none()
                    && preferences.is_none()
                    && !menu
                {
                    let step = if matches!(mouse.kind, event::MouseEventKind::Down(_)) {
                        buttons.page_step
                    } else {
                        buttons.page_step.min(3)
                    };
                    scroll = match code {
                        KeyCode::PageUp => scroll.saturating_add(step),
                        KeyCode::PageDown => scroll.saturating_sub(step),
                        _ => 0,
                    };
                    continue;
                }
                code.into()
            }
            Event::Key(k) => k,
            _ => continue,
        };
        if key.kind == KeyEventKind::Release {
            continue;
        }
        if form && matches!(key.code, KeyCode::PageUp | KeyCode::PageDown) {
            form_scroll = if key.code == KeyCode::PageUp {
                form_scroll.saturating_sub(5)
            } else {
                form_scroll.saturating_add(5)
            };
            continue;
        }
        form_scroll = u16::MAX;
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        if let Some(r) = results.as_mut()
            && !(ctrl && matches!(key.code, KeyCode::Char('q' | 'c')))
        {
            if r.key(key.code) {
                results = None;
            }
            continue;
        }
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
                        if let Some(s) = &mut sessions {
                            s.active = None;
                        }
                    }
                    cfg = w.cfg;
                    let where_saved = if w.sync_env {
                        ".env dan SQLite"
                    } else {
                        "SQLite"
                    };
                    log.extend(Level::Success.lines(&format!(
                        "Model aktif · {}. Tersimpan di {where_saved}.",
                        cfg.model
                    )));
                    preferences = None;
                    if w.offer
                        && !w.install
                        && let Err(e) = background::skip()
                    {
                        log.extend(Level::Warning.lines(&e.to_string()));
                    }
                    if w.install {
                        action = "Memasang pengingat latar".into();
                        start = Instant::now();
                        busy = true;
                        task = Some(tokio::spawn(async {
                            (
                                "/background".into(),
                                background::command("install").await.map(|r| (r, 0)),
                            )
                        }));
                    }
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
            let next = p.key(key);
            match next {
                Action::Stay => (),
                Action::StorageChanged => {
                    if sessions.is_some() != (setting("PERON_CHAT_SAVE", "true") == "true") {
                        sessions = open_sessions(&mut log);
                    }
                }
                Action::Close => {
                    history.drain(..history.len().saturating_sub(preferences::context_limit()));
                    preferences = None;
                }
                Action::CustomApi => wizard = Some(wizard::Wizard::custom_api(&cfg)),
                Action::Ai(sync) => {
                    let mut w = wizard::Wizard::new(&cfg, "/provider");
                    w.sync_env = sync;
                    wizard = Some(w);
                }
                Action::Service(name) => {
                    action = "Pengingat latar".into();
                    start = Instant::now();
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
        if panel.is_some() && !(ctrl && matches!(key.code, KeyCode::Char('q' | 'c'))) {
            match key.code {
                KeyCode::Up => panel_offset = panel_offset.saturating_sub(1),
                KeyCode::Down => panel_offset = panel_offset.saturating_add(1),
                KeyCode::PageUp => panel_offset = panel_offset.saturating_sub(6),
                KeyCode::PageDown => panel_offset = panel_offset.saturating_add(6),
                KeyCode::Home => panel_offset = 0,
                KeyCode::End => panel_offset = u16::MAX,
                KeyCode::Esc | KeyCode::Enter => panel = None,
                KeyCode::F(1..=4) => {
                    panel = None;
                    panel_offset = 0;
                }
                _ => {}
            }
            if !matches!(key.code, KeyCode::F(1..=4)) {
                continue;
            }
        }
        if let KeyCode::F(n @ 1..=4) = key.code {
            panel_offset = 0;
            match n {
                1 => panel = Some(help_panel()),
                2 if !busy => preferences = Some(preferences::Preferences::default()),
                3 if !busy => wizard = Some(wizard::Wizard::new(&cfg, "/model")),
                4 => panel = Some(session_panel(&cfg, tokens, history.len() / 2, &rail, &rec)),
                _ => log.extend(
                    Level::Info.lines("Tunggu proses selesai sebelum mengubah pengaturan."),
                ),
            }
            continue;
        }
        if let KeyCode::F(n @ 6..=8) = key.code
            && !busy
            && log.is_empty()
            && !menu
            && let Some(s) = &mut sessions
            && usize::from(n - 6) < s.cards.len()
        {
            match s.resume(usize::from(n - 6)) {
                Ok(turns) => {
                    history.clear();
                    let limit = preferences::context_limit();
                    for turn in turns {
                        log.push(Line::from(" ● Kamu ".fg(LILAC).bold()));
                        log.extend(turn.question.lines().map(|l| Line::raw(format!("  {l}"))));
                        log.push(Line::from(vec![
                            " ◆ Peron ".fg(MINT).bold(),
                            turn.model.fg(MUTED),
                        ]));
                        log.extend(markdown::render(&turn.answer));
                        log.push(Line::raw(""));
                        history.extend([
                            Message::user(turn.question),
                            Message::assistant(turn.answer),
                        ]);
                        history.drain(..history.len().saturating_sub(limit));
                    }
                }
                Err(e) => log.extend(Level::Warning.lines(&e.to_string())),
            }
            continue;
        }
        if complete_command(&mut input, &choices, &mut completion, key) {
            scroll = 0;
            continue;
        }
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
                if let Some(s) = &mut sessions {
                    s.active = None;
                }
                tokens = 0;
                scroll = 0;
            }
            KeyCode::End if scroll > 0 => scroll = 0,
            KeyCode::PageUp => scroll = scroll.saturating_add(buttons.page_step),
            KeyCode::PageDown => scroll = scroll.saturating_sub(buttons.page_step),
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
                panel_offset = 0;
                if question
                    .split_whitespace()
                    .next()
                    .is_some_and(tools::network)
                {
                    results = Some(results::Results::start(&question));
                    continue;
                }
                match question.as_str() {
                    "/help" => {
                        panel = Some(help_panel());
                        continue;
                    }
                    "/session" => {
                        panel = Some(session_panel(&cfg, tokens, history.len() / 2, &rail, &rec));
                        continue;
                    }
                    "/settings" => {
                        preferences = Some(preferences::Preferences::default());
                        continue;
                    }
                    "/setup" | "/model" | "/provider" => {
                        wizard = Some(wizard::Wizard::new(&cfg, &question));
                        continue;
                    }
                    "/forget" if sessions.as_ref().is_none_or(|s| s.active.is_none()) => {
                        log.extend(Level::Info.lines("Tidak ada sesi tersimpan yang sedang dibuka. Gunakan /new untuk kembali ke beranda."));
                        continue;
                    }
                    "/new" | "/clear" | "/forget" => {
                        if let Some(s) = &mut sessions {
                            if question == "/forget"
                                && let Err(e) = s.forget()
                            {
                                log.extend(Level::Error.lines(&e.to_string()));
                                continue;
                            }
                            s.active = None;
                        }
                        tokens = 0;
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
                            for entry in input.history.iter().rev().skip(1) {
                                lines.extend(entry.lines().map(|s| Line::raw(s.to_owned())));
                            }
                        }
                        if lines.len() == 1 {
                            lines.push(Line::raw(if question == "/list" {
                                "  Belum ada pengingat. Coba /remind 14:30 Rapat tim"
                            } else {
                                "  Pesan dan perintah sesi ini akan muncul di sini."
                            }));
                        }

                        panel = Some(lines);
                        continue;
                    }
                    _ => (),
                }
                if !log.is_empty() {
                    log.push(Line::raw(""));
                }
                log.push(Line::from(vec![
                    " ● Kamu ".fg(LILAC).bold(),
                    format!("  {}", Local::now().format("%H:%M")).fg(MUTED),
                ]));
                log.extend(question.lines().map(|s| Line::raw(format!("  {s}"))));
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
                start = Instant::now();
                tool_activity = None;
                first_text = None;
                if !cancelable {
                    action = question
                        .split_whitespace()
                        .next()
                        .unwrap_or_default()
                        .into();
                }
                task = Some(tokio::spawn(async move {
                    let result = ask(Some(tx), cfg, question.clone(), history).await;
                    (question, result)
                }));
            }
            KeyCode::Enter if busy => {
                log.extend(
                    Level::Info.lines("Pesan masih di kolom ketik. Kirim setelah proses selesai."),
                );
            }
            _ => input.edit(key),
        }
    }
}

fn help_panel() -> Vec<Line<'static>> {
    let mut lines = vec![
        Line::from("  Panduan singkat".fg(MINT).bold()),
        Line::raw("  /  Cari perintah    ↑↓  Pilih    Tab  Isi"),
        Line::raw("  Ctrl+J  Baris baru    Ctrl+L  Bersihkan chat"),
        Line::raw("  Roda mouse atau PgUp/PgDn  Gulir    End  Terbaru"),
        Line::raw("  /new  Beranda    Esc  Batal    Ctrl+Q  Keluar"),
        Line::raw(""),
    ];
    lines.extend(
        commands::matches("/").into_iter().map(|(cmd, tip)| {
            Line::from(vec![format!("  {cmd:<14}").fg(LILAC).bold(), tip.into()])
        }),
    );
    lines
}

fn session_panel(
    cfg: &Config,
    tokens: u64,
    pairs: usize,
    rail: &str,
    rec: &str,
) -> Vec<Line<'static>> {
    let flag = |key| {
        if setting(key, "true") == "true" {
            "Aktif"
        } else {
            "Nonaktif"
        }
    };
    let mut lines = vec![
        Line::from("  Sesi saat ini".fg(MINT).bold()),
        Line::default(),
    ];
    for (title, value) in [
        ("Penyedia", cfg.provider_label()),
        ("Model", cfg.model.clone()),
        (
            "Konteks",
            format!(
                "{pairs} dari {} pasang pesan",
                preferences::context_limit() / 2
            ),
        ),
        ("Token", format!("{tokens} dilaporkan penyedia")),
        ("Streaming", flag("PERON_CHAT_STREAM").into()),
        ("Alat AI", flag("PERON_CHAT_TOOLS").into()),
        ("Pengingat", rail.to_owned()),
        (
            "Rekaman",
            if rec.is_empty() {
                "Tidak aktif".to_owned()
            } else {
                rec.to_owned()
            },
        ),
    ] {
        lines.push(Line::from(vec![
            format!("  {title:<14}").fg(LILAC),
            value.into(),
        ]));
    }
    lines
}

fn complete_command(
    input: &mut editor::Editor,
    choices: &[commands::Entry],
    completion: &mut Option<usize>,
    key: event::KeyEvent,
) -> bool {
    let (exact, requires_args) = selection(input, choices, *completion);
    if let Some(index) = (*completion).filter(|_| !choices.is_empty()) {
        let n = choices.len();
        match key.code {
            KeyCode::Up => {
                *completion = Some((index + n - 1) % n);
                return true;
            }
            KeyCode::Down => {
                *completion = Some((index + 1) % n);
                return true;
            }
            KeyCode::Esc => {
                *completion = None;
                return true;
            }
            KeyCode::Tab | KeyCode::Right | KeyCode::Enter
                if !key.modifiers.contains(KeyModifiers::SHIFT)
                    && (key.code != KeyCode::Right || input.at_end())
                    && (key.code != KeyCode::Enter || !exact || requires_args) =>
            {
                input.replace(format!("{} ", choices[index % n].0));
                *completion = None;
                return true;
            }
            _ => (),
        }
    }
    *completion = if matches!(key.code, KeyCode::Up | KeyCode::Down) {
        None
    } else {
        Some(0)
    };
    false
}

fn selection(
    input: &editor::Editor,
    choices: &[commands::Entry],
    index: Option<usize>,
) -> (bool, bool) {
    let exact =
        index.is_some_and(|i| !choices.is_empty() && choices[i % choices.len()].0 == input.text);
    (
        exact,
        tools::network(&input.text)
            || matches!(input.text.as_str(), "/remind" | "/delete" | "/transcribe"),
    )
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
#[test]
fn compact_layout() {
    for (w, h) in [(18, 5), (52, 14), (110, 32)] {
        let mut term = Terminal::new(ratatui::backend::TestBackend::new(w, h)).unwrap();
        let mut input = editor::Editor::default();
        input.insert("halo\n世界");
        term.draw(|f| {
            View {
                cards: &[],
                log: vec![],
                input: &input,
                popup: None,
                commands: &[],
                selected: None,
                provider: "Ollama",
                model: "demo",
                recording: "",
                rail: "",
                busy: false,
                activity: String::new(),
                scroll: &mut 0,
                color: false,
            }
            .draw(f, &mut screen::Buttons::default())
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

#[test]
fn slash_selection_fills_editor_before_submission() {
    let mut input = editor::Editor::default();
    input.insert("/");
    let choices = commands::matches(&input.text);
    let mut selected = Some(0);
    for _ in 0..3 {
        assert!(complete_command(
            &mut input,
            &choices,
            &mut selected,
            KeyCode::Down.into()
        ));
    }
    assert!(complete_command(
        &mut input,
        &choices,
        &mut selected,
        KeyCode::Enter.into()
    ));
    assert_eq!(input.text, "/settings ");
    assert!(input.history.is_empty());
    assert!(!complete_command(
        &mut input,
        &[],
        &mut selected,
        KeyCode::Enter.into()
    ));
    for (prefix, expected) in [
        ("/remind", "/remind "),
        ("/del", "/delete "),
        ("/news", "/news "),
        ("/search", "/search "),
        ("/finance", "/finance "),
        ("/browse", "/browse "),
        ("/trans", "/transcribe "),
    ] {
        input.replace(prefix.into());
        let choices = commands::matches(prefix);
        selected = Some(0);
        assert!(complete_command(
            &mut input,
            &choices,
            &mut selected,
            KeyCode::Enter.into()
        ));
        assert_eq!(input.text, expected);
    }
    input.replace("/model".into());
    assert!(!complete_command(
        &mut input,
        &commands::matches("/model"),
        &mut Some(0),
        KeyCode::Enter.into()
    ));
}
