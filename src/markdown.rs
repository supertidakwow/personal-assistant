use ratatui::prelude::*;

fn inline(mut s: &str) -> Line<'static> {
    let mut parts = Vec::new();
    while !s.is_empty() {
        let i = s.find(['*', '`', '[']).unwrap_or(s.len());
        if i > 0 {
            parts.push(Span::raw(s[..i].to_owned()));
            s = &s[i..];
            continue;
        }
        if let Some((name, rest)) = s.strip_prefix('[').and_then(|v| v.split_once("]("))
            && let Some((url, tail)) = rest.split_once(')')
        {
            parts.push(format!("{name} ({url})").light_blue().underlined());
            s = tail;
            continue;
        }
        let marker = if s.starts_with("**") { "**" } else { "`" };
        if let Some((value, tail)) = s.strip_prefix(marker).and_then(|v| v.split_once(marker)) {
            parts.push(if marker == "**" {
                value.to_owned().bold()
            } else {
                value.to_owned().yellow()
            });
            s = tail;
            continue;
        }
        parts.push(Span::raw(s[..1].to_owned()));
        s = &s[1..];
    }
    Line::from(parts)
}

pub fn render(text: &str) -> Vec<Line<'static>> {
    let mut code = false;
    text.lines()
        .map(|s| {
            if let Some(lang) = s.trim_start().strip_prefix("```") {
                code = !code;
                return Line::from(
                    format!("{} {lang}", if code { "╭─" } else { "╰─" }).dark_gray(),
                );
            }
            if code {
                return Line::from(format!("│ {s}").yellow());
            }
            if s.starts_with('#')
                && let Some(title) = s.trim_start_matches('#').strip_prefix(' ')
            {
                return inline(title).cyan().bold();
            }
            if let Some(item) = s.strip_prefix("- ").or_else(|| s.strip_prefix("* ")) {
                return inline(&format!(" • {item}"));
            }
            if s.starts_with('|') && s.ends_with('|') {
                return inline(&s.replace('|', " │ "));
            }
            inline(s)
        })
        .collect()
}

#[test]
fn mixed() {
    let lines = render(
        "# Judul\n- **tebal** `kode`\n```rs\n**apa**\n```\n|a|b|\n[web](https://example.com)",
    );
    assert_eq!(lines[1].to_string(), " • tebal kode");
    assert_eq!(lines[3].to_string(), "│ **apa**");
    assert!(lines[5].to_string().contains('│'));
    assert!(lines[6].to_string().contains("https://"));
}
