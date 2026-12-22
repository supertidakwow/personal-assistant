use crossterm::event::{KeyCode as K, KeyEvent, KeyModifiers as M};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

#[derive(Default)]
pub struct Editor {
    pub text: String,
    cursor: usize,
    pub history: Vec<String>,
    browsing: Option<usize>,
    draft: String,
}

impl Editor {
    pub fn at_end(&self) -> bool {
        self.cursor == self.text.len()
    }
    pub fn preview(&self, masked: bool) -> Self {
        let mut editor = Self::default();
        if masked {
            editor.text = "•".repeat(self.text.chars().count());
            editor.cursor = self.text[..self.cursor].chars().count() * '•'.len_utf8();
        } else {
            editor.text = self.text.clone();
            editor.cursor = self.cursor;
        }
        editor
    }
    pub fn replace(&mut self, value: String) {
        self.cursor = value.len();
        self.text = value;
    }
    pub fn insert(&mut self, s: &str) {
        let clean: String = s
            .replace("\r\n", "\n")
            .replace('\r', "\n")
            .replace('\t', "    ")
            .chars()
            .filter(|c| !c.is_control() || *c == '\n')
            .collect();
        self.text.insert_str(self.cursor, &clean);
        self.cursor += clean.len();
    }
    pub fn submit(&mut self) -> String {
        let s = self.text.trim().to_owned();
        if !s.is_empty() && self.history.last() != Some(&s) {
            if self.history.len() == 100 {
                self.history.remove(0);
            }
            self.history.push(s.clone());
        }
        self.browsing = None;
        self.draft.clear();
        self.replace(String::new());
        s
    }
    fn previous(&self) -> usize {
        self.text[..self.cursor]
            .grapheme_indices(true)
            .next_back()
            .map_or(0, |(i, _)| i)
    }
    fn next(&self) -> usize {
        self.cursor
            + self.text[self.cursor..]
                .graphemes(true)
                .next()
                .map_or(0, str::len)
    }
    pub fn edit(&mut self, key: KeyEvent) {
        let ctrl = key.modifiers.contains(M::CONTROL);
        match key.code {
            K::Char('j') if ctrl => self.insert("\n"),
            K::Enter if key.modifiers.contains(M::SHIFT) => self.insert("\n"),
            K::Char(c) if !ctrl => self.insert(&c.to_string()),
            K::Left => self.cursor = self.previous(),
            K::Right => self.cursor = self.next(),
            K::Home => self.cursor = self.text[..self.cursor].rfind('\n').map_or(0, |i| i + 1),
            K::End => {
                self.cursor += self.text[self.cursor..]
                    .find('\n')
                    .unwrap_or(self.text.len() - self.cursor)
            }
            K::Delete => {
                self.text.drain(self.cursor..self.next());
            }
            K::Backspace => {
                let prev = self.previous();
                self.text.drain(prev..self.cursor);
                self.cursor = prev;
            }
            K::Up if !self.history.is_empty() => {
                if self.browsing.is_none() {
                    self.draft = self.text.clone();
                }
                let i = self
                    .browsing
                    .unwrap_or(self.history.len())
                    .saturating_sub(1);
                self.browsing = Some(i);
                self.replace(self.history[i].clone());
            }
            K::Down => {
                if let Some(i) = self.browsing {
                    self.browsing = (i + 1 < self.history.len()).then_some(i + 1);
                    self.replace(
                        self.browsing
                            .map_or_else(|| self.draft.clone(), |i| self.history[i].clone()),
                    );
                }
            }
            _ => (),
        }
    }
    pub fn rows(&self, width: usize) -> (Vec<String>, usize, usize) {
        let mut rows = vec![String::new()];
        let mut x = 0;
        let mut pos = (0, 0);
        for (i, g) in self
            .text
            .grapheme_indices(true)
            .chain(std::iter::once((self.text.len(), "")))
        {
            let w = g.width();
            if g != "\n" && (x >= width || x + w > width) && x > 0 {
                rows.push(String::new());
                x = 0;
            }
            if i <= self.cursor {
                pos = (x, rows.len() - 1);
            }
            if g == "\n" {
                rows.push(String::new());
                x = 0;
            } else {
                rows.last_mut().unwrap().push_str(g);
                x += w;
            }
        }
        (rows, pos.0, pos.1)
    }
}

#[test]
fn unicode_edit_paste_and_history() {
    let mut e = Editor::default();
    e.insert("a界👩‍💻\r\nb");
    e.edit(K::Home.into());
    e.edit(K::Left.into());
    e.edit(K::Backspace.into());
    assert_eq!(e.text, "a界\nb");
    assert_eq!(e.rows(3).0, ["a界", "b"]);
    e.edit(K::Home.into());
    e.edit(K::Right.into());
    e.insert("ç");
    assert_eq!(e.submit(), "aç界\nb");
    for i in 0..105 {
        e.replace(i.to_string());
        e.submit();
    }
    assert_eq!(e.history.len(), 100);
    e.insert("draft");
    e.edit(K::Up.into());
    assert_eq!(e.text, "104");
    e.edit(K::Down.into());
    assert_eq!(e.text, "draft");
}
