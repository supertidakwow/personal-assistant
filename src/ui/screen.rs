//! Chat stays mounted underneath the command picker and temporary panels.
use super::*;
use ratatui::widgets::{Block, BorderType, Borders, Clear, Paragraph, Wrap};

const BASE: Color = Color::Rgb(15, 20, 32);
const SURFACE: Color = Color::Rgb(24, 32, 49);
const EDGE: Color = Color::Rgb(65, 82, 109);
const TEXT: Color = Color::Rgb(226, 233, 246);
pub(super) const MUTED: Color = Color::Rgb(152, 168, 194);
pub(super) const MINT: Color = Color::Rgb(102, 228, 200);
pub(super) const LILAC: Color = Color::Rgb(190, 167, 255);
const GOLD: Color = Color::Rgb(255, 204, 123);

fn centered(area: Rect, width: u16, height: u16) -> Rect {
    let w = width.min(area.width);
    let h = height.min(area.height);
    Rect::new(
        area.x + (area.width - w) / 2,
        area.y + (area.height - h) / 2,
        w,
        h,
    )
}

fn paint(f: &mut Frame, area: Rect, color: Color) {
    f.render_widget(Block::new().style(Style::new().bg(color).fg(TEXT)), area);
}

fn card(f: &mut Frame, area: Rect, title: Line<'_>, accent: Color) -> Rect {
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(accent))
        .title(title)
        .style(Style::new().bg(SURFACE).fg(TEXT));
    let inner = block.inner(area);
    f.render_widget(Clear, area);
    f.render_widget(block, area);
    inner
}

fn welcome(f: &mut Frame, area: Rect) {
    let mut lines = vec![];
    if area.width >= 44 && area.height >= 14 {
        for row in [
            "████▄  █████  ████▄  ▄███▄  █▄  █",
            "█   █  █      █   █  █   █  ██▄ █",
            "████▀  ████   ████▀  █   █  █ ▀██",
            "█      █      █  █▄  █   █  █  ▀█",
            "█      █████  █   █  ▀███▀  █   █",
        ] {
            lines.push(Line::from(row.fg(MINT).bold()));
        }
        lines.push(Line::default());
    }
    lines.push(Line::from("Apa yang ingin kamu kerjakan?".bold()));
    if area.height >= 4 {
        lines.push(Line::from(
            "Tulis pesan atau ketik / untuk mulai.".fg(MUTED),
        ));
    }
    if area.height >= 9 && area.width >= 44 {
        lines.push(Line::default());
        for (cmd, label) in [
            ("/remind", "Buat pengingat"),
            ("/record", "Rekam rapat"),
            ("/model", "Ganti model AI"),
        ] {
            lines.push(Line::from(vec![
                format!(" {cmd:<10}").fg(LILAC).bold(),
                format!(" {label:<19}").fg(TEXT),
            ]));
        }
    }
    let target = centered(area, area.width, lines.len() as u16);
    f.render_widget(Paragraph::new(lines).centered(), target);
}

pub(super) struct Popup<'a> {
    pub lines: Vec<Line<'static>>,
    pub field: editor::Editor,
    pub editing: bool,
    pub offset: Option<&'a mut u16>,
}

impl Popup<'_> {
    fn draw(mut self, f: &mut Frame, area: Rect) {
        let title = self.lines.remove(0).to_string();
        let panel = self.offset.is_some();
        let w = area
            .width
            .saturating_sub(if area.width >= 50 { 6 } else { 0 })
            .min(78);
        let frame_pad = u16::from(area.height >= 8);
        let h = area.height - 2 * frame_pad;
        let width = w.saturating_sub(2).max(1);
        let marked = self
            .lines
            .iter()
            .position(|l| l.to_string().trim_start().starts_with('❯'));
        let focus = marked.map(|i| {
            Paragraph::new(self.lines[..i].to_vec())
                .wrap(Wrap { trim: false })
                .line_count(width) as u16
        });
        let body = Paragraph::new(self.lines).wrap(Wrap { trim: false });
        let total = body.line_count(width).min(65535) as u16;
        let needed = if self.editing { 3 } else { 2 };
        let rect = centered(area, w, (total.saturating_add(needed + 3)).max(9).min(h));
        let inside = card(
            f,
            rect,
            Line::from(format!("  {}  ", title.trim()).fg(LILAC).bold()),
            LILAC,
        );
        let bar_h = needed.min(inside.height.saturating_sub(1));
        let [body_area, controls] =
            Layout::vertical([Constraint::Min(1), Constraint::Length(bar_h)]).areas(inside);
        let max = total.saturating_sub(body_area.height);
        let top = if let Some(offset) = self.offset {
            *offset = (*offset).min(max);
            *offset
        } else {
            focus.map_or(max, |i| i.saturating_sub(body_area.height / 2).min(max))
        };
        f.render_widget(body.scroll((top, 0)), body_area);
        if controls.height == 0 {
            return;
        }
        let mut inner = controls;
        if controls.height > 1 {
            let block = Block::new()
                .borders(Borders::TOP)
                .border_style(Style::new().fg(EDGE));
            inner = block.inner(controls);
            f.render_widget(block, controls);
        }
        if self.editing {
            editor(f, inner, &self.field, None, true);
        } else {
            let hint = if panel && max > 0 {
                format!(" ↑↓ Geser · Esc Tutup   {}/{}", top + 1, max + 1)
            } else {
                self.field.text
            };
            f.render_widget(Line::from(hint.fg(MINT)).centered(), inner);
        }
    }
}

fn editor(f: &mut Frame, area: Rect, input: &editor::Editor, suffix: Option<&str>, modal: bool) {
    if area.width < 4 || area.height == 0 {
        return;
    }
    let (rows, x, y) = input.rows((area.width - 3) as usize);
    let first = (y + 1).saturating_sub(area.height as usize);
    let text: Vec<_> = rows
        .iter()
        .enumerate()
        .skip(first)
        .take(area.height as usize)
        .map(|(i, row)| {
            Line::from(vec![
                if i == 0 {
                    "❯ ".fg(MINT).bold()
                } else {
                    "  ".into()
                },
                if input.text.is_empty() {
                    if modal {
                        "Ketik di sini…"
                    } else {
                        "Tulis pesan atau ketik /…"
                    }
                    .fg(MUTED)
                } else {
                    row.as_str().fg(TEXT)
                },
                if i + 1 == rows.len() {
                    suffix.unwrap_or("").fg(MUTED).italic()
                } else {
                    Span::raw("")
                },
            ])
        })
        .collect();
    f.render_widget(Paragraph::new(text), area);
    f.set_cursor_position((area.x + 2 + x as u16, area.y + (y - first) as u16));
}

fn picker(f: &mut Frame, area: Rect, choices: &[commands::Entry], index: usize) {
    if choices.is_empty() || area.height < 3 {
        return;
    }
    let selected = index % choices.len();
    let compact = area.width < 54;
    let detail = u16::from(compact && area.height >= 4);
    let count = choices
        .len()
        .min(7)
        .min((area.height - 2 - detail) as usize);
    let start = selected
        .saturating_sub(count / 2)
        .min(choices.len() - count);
    let rect = Rect::new(
        area.x,
        area.bottom() - count as u16 - 2 - detail,
        area.width.min(67),
        count as u16 + 2 + detail,
    );
    let title = if rect.width >= 35 {
        format!("  Perintah   {}/{}  ", selected + 1, choices.len())
    } else {
        format!(" {}/{} ", selected + 1, choices.len())
    };
    let inner = card(f, rect, Line::from(title.fg(MINT).bold()), MINT);
    if detail > 0 {
        f.render_widget(
            Line::from(choices[selected].1.fg(MUTED)),
            Rect::new(inner.x, inner.bottom() - 1, inner.width, 1),
        );
    }
    for (row, (cmd, tip)) in choices.iter().skip(start).take(count).enumerate() {
        let active = row + start == selected;
        let line = Line::from(vec![
            format!("{} {cmd:<13}", if active { "❯" } else { " " })
                .bold()
                .fg(if active { BASE } else { MINT }),
            if compact {
                String::new()
            } else {
                format!(" {tip}")
            }
            .fg(if active { BASE } else { MUTED }),
        ]);
        let slot = Rect::new(inner.x, inner.y + row as u16, inner.width, 1);
        if active {
            paint(f, slot, MINT);
        }
        f.render_widget(line, slot);
    }
}

pub(super) struct View<'a> {
    pub log: Vec<Line<'static>>,
    pub input: &'a editor::Editor,
    pub popup: Option<Popup<'a>>,
    pub commands: &'a [commands::Entry],
    pub selected: Option<usize>,
    pub model: &'a str,
    pub provider: &'a str,
    pub recording: &'a str,
    pub rail: &'a str,
    pub busy: bool,
    pub activity: String,
    pub scroll: &'a mut u16,
    pub color: bool,
}

impl View<'_> {
    pub fn draw(self, f: &mut Frame) {
        let area = f.area();
        if area.width < 5 || area.height < 4 {
            return;
        }
        paint(f, area, BASE);
        let small = area.height < 9 || area.width < 26;
        let pad = if small {
            0
        } else if area.width >= 84 {
            3
        } else {
            1
        };
        let main = area.inner(Margin::new(pad, 0));
        let frame_size = if small { 0 } else { 2 };
        let rows = self
            .input
            .rows((main.width - frame_size - 3) as usize)
            .0
            .len()
            .min(6) as u16;
        let height = (rows + frame_size).min(main.height.saturating_sub(2));
        let [top, chat, bar, footer] = Layout::vertical([
            Constraint::Length(if small { 0 } else { 2 }),
            Constraint::Min(1),
            Constraint::Length(height),
            Constraint::Length(1),
        ])
        .areas(main);
        if !small {
            let label = if !self.recording.is_empty() {
                self.recording.fg(GOLD).bold()
            } else if self.busy {
                "● Proses".fg(GOLD)
            } else {
                "● Siap".fg(MINT)
            };
            let right = Line::from(vec!["  ".into(), label]);
            let [name, state] =
                Layout::horizontal([Constraint::Min(1), Constraint::Length(right.width() as u16)])
                    .areas(top);
            f.render_widget(
                Line::from(vec![
                    " PERON ".bg(MINT).fg(BASE).bold(),
                    "  ".into(),
                    if main.width >= 48 {
                        format!("{}  /  ", self.provider).fg(MUTED)
                    } else {
                        Span::raw("")
                    },
                    self.model.bold(),
                ]),
                name,
            );
            f.render_widget(right.right_aligned(), state);
            f.render_widget(
                Block::new()
                    .borders(Borders::BOTTOM)
                    .border_style(Style::new().fg(EDGE)),
                top,
            );
        }
        let mut offset = 0;
        let selected = self.selected.filter(|_| !self.commands.is_empty());
        if self.log.is_empty() {
            if self.popup.is_none() && selected.is_none() {
                welcome(f, chat);
            }
        } else {
            let para = Paragraph::new(self.log).wrap(Wrap { trim: false });
            offset = para
                .line_count(chat.width)
                .saturating_sub(chat.height as usize)
                .min(65535) as u16;
            f.render_widget(para.scroll((offset.saturating_sub(*self.scroll), 0)), chat);
        }
        *self.scroll = (*self.scroll).min(offset);
        let suffix = selected.filter(|_| self.input.at_end()).and_then(|i| {
            self.commands[i % self.commands.len()]
                .0
                .strip_prefix(&self.input.text)
        });
        let edit = if small {
            bar
        } else {
            let accent = if self.busy { GOLD } else { MINT };
            let label = if *self.scroll > 0 && selected.is_none() && !self.busy {
                " End · Pesan terbaru ".into()
            } else {
                self.activity
            };
            card(f, bar, Line::from(label.fg(accent)), accent)
        };
        if self.popup.is_none() {
            editor(f, edit, self.input, suffix, false);
        }
        let hints = if small {
            if self.recording.is_empty() {
                self.model.to_owned()
            } else {
                self.recording.to_owned()
            }
        } else if main.width < 50 {
            "F1 ?  F2 Atur  F3 Model  F4 Sesi".to_owned()
        } else if main.width < 76 {
            "F1 Bantuan   F2 Pengaturan   F3 Model   F4 Sesi".to_owned()
        } else {
            "F1 Bantuan   F2 Pengaturan   F3 Model   F4 Sesi   Ctrl+Q Keluar".to_owned()
        };
        let extra = if main.width as usize >= hints.len() + self.rail.len() + 3 {
            self.rail
        } else {
            ""
        };
        f.render_widget(Line::from(hints.fg(MUTED)), footer);
        f.render_widget(Line::from(extra.fg(LILAC)).right_aligned(), footer);
        if let Some(i) = selected {
            picker(f, chat, self.commands, i);
        }
        if let Some(popup) = self.popup {
            for cell in &mut f.buffer_mut().content {
                cell.set_fg(EDGE).set_bg(BASE);
            }
            popup.draw(f, area);
        }
        if !self.color {
            for cell in &mut f.buffer_mut().content {
                cell.fg = Color::Reset;
                cell.bg = Color::Reset;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::backend::TestBackend;

    fn contents(term: &Terminal<TestBackend>) -> String {
        term.backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect()
    }

    #[test]
    fn last_choice_and_description_stay_visible() {
        let commands = commands::matches("/");
        let (command, tip) = commands.last().unwrap();
        for (width, height) in [(36, 5), (88, 19)] {
            let mut term = Terminal::new(TestBackend::new(width, height)).unwrap();
            term.draw(|f| picker(f, f.area(), &commands, commands.len() - 1))
                .unwrap();
            let view = contents(&term);
            assert!(view.contains(&format!("❯ {command}")));
            assert!(view.contains(tip));
        }
    }

    #[test]
    fn help_scroll_ends_at_last_command() {
        let mut term = Terminal::new(TestBackend::new(38, 11)).unwrap();
        let mut offset = u16::MAX;
        term.draw(|f| {
            Popup {
                lines: help_panel(),
                field: editor::Editor::default(),
                editing: false,
                offset: Some(&mut offset),
            }
            .draw(f, f.area())
        })
        .unwrap();
        assert!((1..u16::MAX).contains(&offset));
        let view = contents(&term);
        assert!(view.contains("Panduan singkat"));
        assert!(view.contains("/history"));
        assert!(view.contains("Esc Tutup"));
    }
}
