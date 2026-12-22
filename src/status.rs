//! Semantic messages shared by the dashboard and one-shot commands.
use ratatui::prelude::*;
use std::{
    env,
    io::{self, IsTerminal},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Error,
    Warning,
    Info,
    Success,
}

pub fn colors_enabled() -> bool {
    env::var_os("NO_COLOR").is_none_or(|s| s.is_empty())
        && env::var("TERM").as_deref() != Ok("dumb")
}

impl Level {
    fn badge(self) -> (&'static str, Color, u8) {
        match self {
            Self::Error => ("✗ ERROR", Color::LightRed, 101),
            Self::Warning => ("! WARNING", Color::LightYellow, 103),
            Self::Info => ("i INFO", Color::LightCyan, 106),
            Self::Success => ("✓ SUCCESS", Color::LightGreen, 102),
        }
    }

    fn label(self) -> String {
        format!(" {} ", self.badge().0)
    }

    pub fn lines(self, text: &str) -> Vec<Line<'static>> {
        let label = self.label();
        let indent = " ".repeat(label.chars().count() + 2);
        let badge = Span::styled(label, Style::new().black().bg(self.badge().1).bold());
        let mut parts = text.lines();
        let mut lines = vec![Line::from(vec![
            badge,
            Span::raw("  "),
            Span::raw(parts.next().unwrap_or("").to_owned()),
        ])];
        lines.extend(parts.map(|s| Line::raw(format!("{indent}{s}"))));
        lines
    }

    pub fn format(self, text: &str, color: bool) -> String {
        let label = self.label();
        let indent = " ".repeat(label.chars().count() + 2);
        let body = text.replace('\n', &format!("\n{indent}"));
        if color {
            format!("\x1b[1;30;{}m{label}\x1b[0m  {body}", self.badge().2)
        } else {
            format!("{label}  {body}")
        }
    }
}

pub struct Reply {
    pub level: Option<Level>,
    pub text: String,
    // Preserve machine-readable output when piped to another program.
    pub checks: Vec<(Level, String)>,
    pub raw: Option<String>,
    pub hits: Vec<crate::tools::Hit>,
}

impl Reply {
    pub fn new(level: Level, text: impl Into<String>) -> Self {
        Self {
            level: Some(level),
            text: text.into(),
            checks: vec![],
            raw: None,
            hits: vec![],
        }
    }
    pub fn plain(text: impl Into<String>) -> Self {
        Self {
            level: None,
            text: text.into(),
            checks: vec![],
            raw: None,
            hits: vec![],
        }
    }
    pub fn print(self) {
        for (level, text) in self.checks {
            println!(
                "{}",
                level.format(&text, io::stdout().is_terminal() && colors_enabled())
            );
        }
        if !io::stdout().is_terminal() {
            println!("{}", self.raw.unwrap_or(self.text));
        } else if let Some(level) = self.level {
            println!("{}", level.format(&self.text, colors_enabled()));
        } else {
            println!("{}", self.text);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn labels_and_palette_match_on_both_surfaces() {
        for (level, label, color) in [
            (Level::Info, "INFO", Color::LightCyan),
            (Level::Success, "SUCCESS", Color::LightGreen),
            (Level::Warning, "WARNING", Color::LightYellow),
            (Level::Error, "ERROR", Color::LightRed),
        ] {
            let lines = level.lines("Satu\nDua");
            assert_eq!(lines[0].spans[0].style.bg, Some(color));
            let plain = level.format("Satu\nDua", false);
            assert_eq!(plain, format!("{}\n{}", lines[0], lines[1]));
            assert!(plain.contains(label) && !plain.contains('\x1b'));
            assert!(level.format("Satu", true).contains("\x1b[0m  Satu"));
        }
    }
}
