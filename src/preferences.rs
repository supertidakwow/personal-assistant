use crate::{editor::Editor, environment, setting};
use anyhow::{Result, ensure};
use crossterm::event::{KeyCode as K, KeyEvent, KeyModifiers};
use ratatui::prelude::*;

const SECTIONS: [(&str, &str); 6] = [
    ("Model & API", "Pilih penyedia, model, dan kunci API."),
    ("Audio rapat", "Atur suara peserta dan mikrofonmu."),
    (
        "Transkripsi",
        "Pilih model Whisper, bahasa, dan teks langsung.",
    ),
    ("Overlay", "Tampilkan status rekaman di atas jendela rapat."),
    (
        "Pengingat latar",
        "Kelola pengingat Windows saat Peron ditutup.",
    ),
    (
        "Variabel .env",
        "Ubah pengaturan proyek tanpa membuka berkas.",
    ),
];
const SERVICES: [(&str, &str, &str); 5] = [
    (
        "Status",
        "status",
        "Cek apakah pengingat latar sedang berjalan.",
    ),
    (
        "Pasang atau perbarui",
        "install",
        "Peron akan menjalankan pengingat saat kamu masuk ke Windows.",
    ),
    ("Jalankan", "start", "Jalankan layanan pengingat sekarang."),
    (
        "Hentikan sementara",
        "stop",
        "Pengingat aktif lagi saat kamu masuk ke Windows.",
    ),
    (
        "Hapus layanan",
        "uninstall",
        "Pengingat tetap tersimpan dan tersedia di dashboard.",
    ),
];

struct Field {
    name: &'static str,
    label: &'static str,
    default: &'static str,
    help: &'static str,
}
const FIELDS: [Field; 6] = [
    Field {
        name: "PERON_MEETING_AUDIO",
        label: "Suara peserta",
        default: "",
        help: "Masukkan nama perangkat DirectShow yang menerima audio rapat.",
    },
    Field {
        name: "PERON_MEETING_MIC",
        label: "Mikrofon",
        default: "",
        help: "Kosongkan jika hanya ingin merekam suara peserta.",
    },
    Field {
        name: "PERON_WHISPER_MODEL",
        label: "Model Whisper",
        default: "models/ggml-small.bin",
        help: "Masukkan lokasi berkas model .bin. Kosongkan untuk memakai bawaan.",
    },
    Field {
        name: "PERON_WHISPER_LANGUAGE",
        label: "Bahasa",
        default: "id",
        help: "Gunakan id untuk Indonesia, en untuk Inggris, atau auto untuk deteksi.",
    },
    Field {
        name: "PERON_LIVE_TRANSCRIPT",
        label: "Transkripsi langsung",
        default: "true",
        help: "Saat nonaktif, Peron hanya menyimpan audio rapat.",
    },
    Field {
        name: "PERON_OVERLAY",
        label: "Overlay rekaman",
        default: "true",
        help: "Tampilkan durasi, level audio, dan teks rapat di Windows.",
    },
];
fn describe(value: &str) -> &str {
    match value {
        "" => "Belum diatur",
        "true" => "Aktif",
        "false" => "Nonaktif",
        s => s,
    }
}
impl Field {
    fn current(&self) -> String {
        setting(self.name, self.default)
    }
    fn toggle(&self) -> bool {
        self.default == "true"
    }
    fn validate(&self, s: &str) -> Result<()> {
        if self.name == "PERON_WHISPER_LANGUAGE" {
            ensure!(
                s == "auto"
                    || (0..=whisper_rs::get_lang_max_id())
                        .any(|id| whisper_rs::get_lang_str(id) == Some(s)),
                "Gunakan kode bahasa seperti id, en, atau auto."
            );
        }
        if self.name.starts_with("PERON_MEETING_") && !s.is_empty() {
            let other = if self.name == "PERON_MEETING_MIC" {
                0
            } else {
                1
            };
            ensure!(
                s != FIELDS[other].current(),
                "Pilih perangkat yang berbeda untuk peserta dan mikrofon."
            );
        }
        if self.toggle() {
            ensure!(matches!(s, "true" | "false"), "Pilih Aktif atau Nonaktif.");
        }
        Ok(())
    }
}
#[derive(Default, PartialEq, Clone, Copy)]
enum Page {
    #[default]
    Home,
    List,
    Edit,
    Confirm,
}
use Page::*;
#[derive(Default)]
pub struct Preferences {
    page: Page,
    section: usize,
    index: usize,
    field: Editor,
    note: String,
}
pub enum Action {
    Stay,
    Close,
    Ai(bool),
    Service(&'static str),
}
impl Preferences {
    fn count(&self) -> usize {
        match self.section {
            1 => 2,
            2 => 3,
            3 => 1,
            4 => SERVICES.len(),
            5 => FIELDS.len() + 1,
            _ => 0,
        }
    }
    fn field_at(&self, i: usize) -> &'static Field {
        &FIELDS[match self.section {
            1 => i,
            2 => i + 2,
            3 => 5,
            5 => i - 1,
            _ => unreachable!(),
        }]
    }
    fn current(&self) -> &'static Field {
        self.field_at(self.index)
    }
    pub fn paste(&mut self, s: &str) {
        if self.page == Edit && !self.current().toggle() {
            self.field.insert(s.lines().next().unwrap_or(""));
        }
    }
    pub fn key(&mut self, k: KeyEvent) -> Action {
        self.note.clear();
        self.handle(k).unwrap_or_else(|e| {
            self.note = e.to_string();
            Action::Stay
        })
    }
    fn handle(&mut self, k: KeyEvent) -> Result<Action> {
        let service = self.section == 4;
        match k.code {
            K::Esc => {
                self.page = match self.page {
                    Home => return Ok(Action::Close),
                    List => Home,
                    Confirm if !service => Edit,
                    _ => List,
                }
            }
            K::Down | K::Up if matches!(self.page, Home | List) => {
                let (n, i) = if self.page == Home {
                    (SECTIONS.len(), &mut self.section)
                } else {
                    (self.count(), &mut self.index)
                };
                *i = (*i + if k.code == K::Down { 1 } else { n - 1 }) % n;
            }
            K::Enter => match self.page {
                Home if self.section == 0 => return Ok(Action::Ai(false)),
                Home => {
                    self.index = 0;
                    self.page = List;
                }
                List if self.section == 5 && self.index == 0 => return Ok(Action::Ai(true)),
                List if service && self.index == 0 => return Ok(Action::Service("status")),
                List if service => self.page = Confirm,
                List => {
                    let f = self.current();
                    ensure!(
                        !environment::locked(f.name),
                        "{} diatur oleh terminal. Hapus variabel itu sebelum membuka Peron.",
                        f.name
                    );
                    self.field.replace(f.current());
                    self.page = Edit;
                }
                Edit => {
                    let f = self.current();
                    let mut s = self.field.text.trim().to_owned();
                    if s.is_empty() {
                        s = f.default.to_owned();
                    }
                    f.validate(&s)?;
                    self.field.replace(s);
                    self.page = Confirm;
                }
                Confirm if service => return Ok(Action::Service(SERVICES[self.index].1)),
                Confirm => {
                    let f = self.current();
                    environment::save(&[(f.name, &self.field.text)])?;
                    self.page = List;
                    self.note = format!(
                        "✓ {} tersimpan di .env. Berlaku mulai {} berikutnya.",
                        f.label,
                        if matches!(f.name, "PERON_WHISPER_MODEL" | "PERON_WHISPER_LANGUAGE") {
                            "transkripsi"
                        } else {
                            "rekaman"
                        }
                    );
                }
            },
            _ if self.page == Edit => {
                if self.current().toggle() {
                    if matches!(k.code, K::Left | K::Right | K::Up | K::Down | K::Char(' ')) {
                        self.field.replace((self.field.text != "true").to_string());
                    }
                } else if k.modifiers.contains(KeyModifiers::CONTROL) {
                    if k.code == K::Char('u') {
                        self.field = Editor::default();
                    }
                } else {
                    self.field.edit(k);
                }
            }
            _ => (),
        }
        Ok(Action::Stay)
    }
    pub fn editing(&self) -> bool {
        self.page == Edit && !self.current().toggle()
    }
    pub fn view(&self) -> (Vec<Line<'static>>, Editor) {
        let mut lines = vec![
            Line::from(vec![
                "  Pengaturan".cyan().bold(),
                if self.page == Home {
                    Span::raw("")
                } else {
                    format!("  /  {}", SECTIONS[self.section].0).bold()
                },
            ]),
            Line::raw(""),
        ];
        let mut editor = Editor::default();
        let mut row = |selected: bool, label: String| {
            lines.push(if selected {
                Line::from(format!("  ❯ {label} ").black().on_light_cyan().bold())
            } else {
                Line::raw(format!("    {label}"))
            });
        };
        let hint = match self.page {
            Home => {
                for (i, (title, _)) in SECTIONS.iter().enumerate() {
                    row(i == self.section, title.to_string());
                }
                lines.push(Line::from(format!("  {}", SECTIONS[self.section].1).cyan()));
                "↑↓ Pilih   Enter Buka   Esc Tutup"
            }
            List => {
                if self.section == 4 {
                    for (i, (label, _, _)) in SERVICES.iter().enumerate() {
                        row(i == self.index, label.to_string());
                    }
                } else {
                    for i in 0..self.count() {
                        let label = match self.section {
                            5 if i == 0 => "Penyedia, URL, dan model AI".to_owned(),
                            _ => {
                                let f = self.field_at(i);
                                format!(
                                    "{:24}  {}",
                                    if self.section == 5 { f.name } else { f.label },
                                    describe(&f.current())
                                )
                            }
                        };
                        row(i == self.index, label);
                    }
                }
                let hint = match self.section {
                    4 => SERVICES[self.index].2,
                    5 if self.index == 0 => {
                        "Simpan pengaturan AI ke .env. Kunci API tetap terpisah."
                    }
                    _ => self.current().help,
                };
                lines.push(Line::from(format!("  {hint}").cyan()));
                "↑↓ Pilih   Enter Buka   Esc Kembali"
            }
            Confirm if self.section == 4 => {
                let (label, _, hint) = SERVICES[self.index];
                lines.push(Line::from(format!("  {label}?").bold()));
                lines.push(Line::raw(format!("  {hint}")));
                "Enter Konfirmasi   Esc Batal"
            }
            Edit | Confirm => {
                let f = self.current();
                lines.push(Line::from(format!("  {}  ·  {}", f.label, f.name).bold()));
                lines.push(Line::raw(format!("  {}", f.help)));
                if self.page == Confirm {
                    lines.push(Line::from(
                        format!(
                            "  {}  →  {}",
                            describe(&f.current()),
                            describe(&self.field.text)
                        )
                        .cyan(),
                    ));
                    "Enter Simpan ke .env   Esc Ubah lagi"
                } else if f.toggle() {
                    lines.push(Line::from(
                        format!("  ◀  {}  ▶", describe(&self.field.text))
                            .cyan()
                            .bold(),
                    ));
                    "←→ Ubah   Enter Tinjau   Esc Batal"
                } else {
                    editor = self.field.preview(false);
                    "Enter Tinjau   Ctrl+U Kosongkan   Esc Batal"
                }
            }
        };
        if !self.note.is_empty() {
            lines.push(Line::from(if self.note.starts_with('✓') {
                self.note.clone().green()
            } else {
                self.note.clone().yellow()
            }));
        }
        if !self.editing() {
            editor.replace(hint.into());
        } else {
            lines.push(Line::from(hint.dark_gray()));
        }
        (lines, editor)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn browse_sections_and_cancel() {
        let mut p = Preferences::default();
        assert!(matches!(p.key(K::Enter.into()), Action::Ai(false)));
        for section in 1..SECTIONS.len() {
            p.key(K::Down.into());
            p.key(K::Enter.into());
            for _ in 0..p.count() {
                let _ = p.view();
                p.key(K::Down.into());
            }
            if section == 5 {
                assert!(matches!(p.key(K::Enter.into()), Action::Ai(true)));
            } else if section == 4 {
                p.key(K::Up.into());
                assert!(matches!(p.key(K::Enter.into()), Action::Stay));
                p.key(K::Esc.into());
                assert!(p.page == List);
            } else {
                p.key(K::Enter.into());
                let _ = p.view();
                p.key(K::Enter.into());
                assert!(p.page == Confirm);
                p.key(K::Esc.into());
                p.key(K::Esc.into());
                assert!(p.page == List);
            }
            p.key(K::Esc.into());
        }
        assert!(matches!(p.key(K::Esc.into()), Action::Close));
    }
    #[test]
    fn validate_language() {
        assert!(FIELDS[3].validate("auto").is_ok());
        assert!(FIELDS[3].validate("id").is_ok());
        assert!(FIELDS[3].validate("Indonesia").is_err());
        assert!(FIELDS[3].validate("zz").is_err());
    }
}
