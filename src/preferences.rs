use crate::{editor::Editor, environment, setting};
use anyhow::{Result, ensure};
use crossterm::event::{KeyCode as K, KeyEvent, KeyModifiers};
use ratatui::prelude::*;

const AUDIO: usize = 2;
const TRANSCRIPTION: usize = 3;
const OVERLAY: usize = 4;
const SERVICE: usize = 5;
const ENV: usize = 6;
const CHAT: usize = 7;
const SECTIONS: [(&str, &str); 8] = [
    ("Model & API", "Pilih penyedia, model, dan kunci API."),
    (
        "API kustom",
        "Hubungkan server yang mendukung OpenAI Chat Completions.",
    ),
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
    (
        "Chat & tampilan",
        "Atur streaming, konteks, alat AI, dan tampilan jawaban.",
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
const FIELDS: [Field; 11] = [
    Field {
        name: "PERON_MEETING_AUDIO",
        label: "Suara peserta",
        default: "",
        help: "Pilih Stereo Mix atau CABLE Output yang menerima suara dari Zoom.",
    },
    Field {
        name: "PERON_MEETING_MIC",
        label: "Suara saya",
        default: "",
        help: "Pilih mikrofonmu. Mute di Zoom tidak menghentikan rekaman mikrofon.",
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
    Field {
        name: "PERON_CHAT_STREAM",
        label: "Streaming jawaban",
        default: "true",
        help: "Lihat teks saat model menjawab. Matikan jika API hanya mendukung respons lengkap.",
    },
    Field {
        name: "PERON_CHAT_CONTEXT",
        label: "Konteks percakapan",
        default: "2",
        help: "Berapa pasang pesan terakhir yang dikirim ke AI? Pilih 0–20. Nilai 0 memulai tiap pesan tanpa riwayat.",
    },
    Field {
        name: "PERON_CHAT_TOOLS",
        label: "Alat AI",
        default: "true",
        help: "Izinkan AI memakai pencarian web dan pengingat. Matikan untuk chat biasa dengan prompt lebih pendek.",
    },
    Field {
        name: "PERON_CHAT_DETAILS",
        label: "Statistik jawaban",
        default: "true",
        help: "Tampilkan model, waktu respons, dan token pada jawaban baru.",
    },
    Field {
        name: "PERON_CHAT_SAVE",
        label: "Simpan sesi lokal",
        default: "true",
        help: "Simpan tiga sesi terbaru di SQLite. Jika dimatikan, sesi lama tetap tersimpan dan kartu disembunyikan.",
    },
];
pub fn context_limit() -> usize {
    setting("PERON_CHAT_CONTEXT", "2")
        .parse::<usize>()
        .ok()
        .filter(|&n| n <= 20)
        .unwrap_or(2)
        * 2
}
fn describe(value: &str) -> &str {
    match value {
        "" => "Belum diatur",
        "true" => "Aktif",
        "false" => "Nonaktif",
        s => s,
    }
}
impl Field {
    fn display<'a>(&self, value: &'a str) -> &'a str {
        match (self.name, value) {
            ("PERON_MEETING_MIC", "") => "Tidak direkam",
            ("PERON_MEETING_AUDIO", "") => "Belum dipilih",
            _ => describe(value),
        }
    }
    fn current(&self) -> String {
        setting(self.name, self.default)
    }
    fn toggle(&self) -> bool {
        self.default == "true"
    }
    fn validate(&self, s: &str) -> Result<()> {
        if self.name == "PERON_CHAT_CONTEXT" {
            ensure!(
                s.parse::<u8>().is_ok_and(|n| n <= 20),
                "Masukkan bilangan bulat dari 0 sampai 20."
            );
        }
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
    Devices,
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
    devices: Vec<String>,
    selected: usize,
    scan: Option<tokio::sync::oneshot::Receiver<Option<Vec<String>>>>,
    scan_status: &'static str,
    manual: bool,
}
pub enum Action {
    Stay,
    Close,
    Ai(bool),
    CustomApi,
    StorageChanged,
    Service(&'static str),
}
impl Preferences {
    fn scan_devices(&mut self) {
        self.devices.clear();
        self.selected = usize::from(self.index == 0);
        self.manual = false;
        if !cfg!(windows) {
            self.scan_status = "Deteksi dan rekaman tersedia di Windows.";
            return;
        }
        self.scan_status = "Mencari perangkat audio…";
        let (tx, rx) = tokio::sync::oneshot::channel();
        self.scan = Some(rx);
        tokio::spawn(async move {
            let _ = tx.send(crate::doctor::audio_devices().await);
        });
    }

    pub fn poll_devices(&mut self) {
        use tokio::sync::oneshot::error::TryRecvError;
        let Some(rx) = &mut self.scan else { return };
        let result = match rx.try_recv() {
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Closed) => None,
            Ok(result) => result,
        };
        self.scan = None;
        self.scan_status = match &result {
            None => "FFmpeg tidak merespons. Periksa instalasi dan PATH.",
            Some(names) if names.is_empty() => {
                "Input tidak ditemukan. Periksa perangkat dan dukungan DirectShow."
            }
            _ => "",
        };
        self.devices = result.unwrap_or_default();
        let current = self.current().current();
        self.selected =
            self.devices
                .iter()
                .position(|n| *n == current)
                .unwrap_or(if self.index == 1 {
                    self.devices.len()
                } else {
                    usize::from(self.devices.is_empty())
                });
    }

    fn fields(&self) -> &'static [Field] {
        match self.section {
            AUDIO => &FIELDS[..2],
            TRANSCRIPTION => &FIELDS[2..5],
            OVERLAY => &FIELDS[5..6],
            CHAT => &FIELDS[6..],
            ENV => &FIELDS,
            _ => &[],
        }
    }
    fn count(&self) -> usize {
        if self.section == SERVICE {
            SERVICES.len()
        } else {
            self.fields().len() + usize::from(self.section == ENV)
        }
    }
    fn field_at(&self, i: usize) -> &'static Field {
        &self.fields()[i - usize::from(self.section == ENV)]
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
        let service = self.section == SERVICE;
        match k.code {
            K::Esc => {
                self.page = match self.page {
                    Home => return Ok(Action::Close),
                    List => Home,
                    Confirm if self.section == AUDIO && !self.manual => Devices,
                    Confirm if !service => Edit,
                    Edit if self.section == AUDIO => Devices,
                    Devices => {
                        self.scan = None;
                        List
                    }
                    _ => List,
                }
            }
            K::F(5) if self.page == Devices && self.scan.is_none() => self.scan_devices(),
            K::Down | K::Up if self.page == Devices && self.scan.is_none() => {
                let n = self.devices.len() + 2;
                self.selected = (self.selected + if k.code == K::Down { 1 } else { n - 1 }) % n;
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
                Home if self.section == 1 => return Ok(Action::CustomApi),
                Home if self.section == 0 => return Ok(Action::Ai(false)),
                Home => {
                    self.index = 0;
                    self.page = List;
                }
                List if self.section == ENV && self.index == 0 => return Ok(Action::Ai(true)),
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
                    if self.section == AUDIO {
                        self.page = Devices;
                        self.scan_devices();
                    } else {
                        self.page = Edit;
                    }
                }
                Devices => {
                    if self.scan.is_some() {
                        return Ok(Action::Stay);
                    }
                    self.manual = self.selected == self.devices.len() + 1;
                    if self.manual {
                        self.field.replace(self.current().current());
                        self.page = Edit;
                    } else {
                        let value = self.devices.get(self.selected).cloned().unwrap_or_default();
                        self.current().validate(&value)?;
                        self.field.replace(value);
                        self.page = Confirm;
                    }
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
                        if f.name.starts_with("PERON_CHAT_") {
                            "pesan"
                        } else if matches!(f.name, "PERON_WHISPER_MODEL" | "PERON_WHISPER_LANGUAGE")
                        {
                            "transkripsi"
                        } else {
                            "rekaman"
                        }
                    );
                    if f.name == "PERON_CHAT_SAVE" {
                        return Ok(Action::StorageChanged);
                    }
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
    pub fn has_choices(&self) -> bool {
        matches!(self.page, Home | List) || (self.page == Devices && self.scan.is_none())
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
                if self.section == SERVICE {
                    for (i, (label, _, _)) in SERVICES.iter().enumerate() {
                        row(i == self.index, label.to_string());
                    }
                } else {
                    for i in 0..self.count() {
                        let label = match self.section {
                            ENV if i == 0 => "Penyedia, URL, dan model AI".to_owned(),
                            _ => {
                                let f = self.field_at(i);
                                format!(
                                    "{:24}  {}",
                                    if self.section == ENV { f.name } else { f.label },
                                    f.display(&f.current())
                                )
                            }
                        };
                        row(i == self.index, label);
                    }
                }
                let hint = match self.section {
                    SERVICE => SERVICES[self.index].2,
                    ENV if self.index == 0 => {
                        "Simpan pengaturan AI ke .env. Kunci API tetap terpisah."
                    }
                    _ => self.current().help,
                };
                lines.push(Line::from(format!("  {hint}").cyan()));
                "↑↓ Pilih   Enter Buka   Esc Kembali"
            }
            Devices => {
                let f = self.current();
                lines.push(Line::from(format!("  {}", f.label).bold()));
                lines.push(Line::raw(format!("  {}", f.help)));
                if self.index == 0 {
                    lines.push(Line::raw(
                        "  Mikrofon laptop hanya menangkap suara di sekitarmu.",
                    ));
                    lines.push(Line::raw("  Stereo Mix juga merekam suara aplikasi lain."));
                    lines.push(Line::raw(
                        "  Untuk CABLE Output, atur speaker Zoom ke CABLE Input.",
                    ));
                }
                if !self.scan_status.is_empty() {
                    lines.push(Line::from(format!("  {}", self.scan_status).yellow()));
                }
                if self.scan.is_some() {
                    "Esc Kembali"
                } else {
                    let current = f.current();
                    let clear = if self.index == 0 {
                        "Hapus pilihan sumber"
                    } else {
                        "Jangan rekam suara saya"
                    };
                    for (i, name) in self
                        .devices
                        .iter()
                        .map(String::as_str)
                        .chain([clear, "Masukkan nama manual"])
                        .enumerate()
                    {
                        let active = i < self.devices.len() && name == current
                            || i == self.devices.len() && current.is_empty() && self.index == 1;
                        let suffix = if active { "  · aktif" } else { "" };
                        lines.push(if i == self.selected {
                            Line::from(
                                format!("  ❯ {name}{suffix} ")
                                    .black()
                                    .on_light_cyan()
                                    .bold(),
                            )
                        } else {
                            Line::raw(format!("    {name}{suffix}"))
                        });
                    }
                    "↑↓ Pilih  Enter  F5 Cari  Esc"
                }
            }
            Confirm if self.section == SERVICE => {
                let (label, _, hint) = SERVICES[self.index];
                lines.push(Line::from(format!("  {label}?").bold()));
                lines.push(Line::raw(format!("  {hint}")));
                "Enter Konfirmasi   Esc Batal"
            }
            Edit | Confirm => {
                let f = self.current();
                if self.section == AUDIO {
                    lines.push(Line::from(format!("  {}", f.label).bold()));
                } else {
                    lines.push(Line::from(format!("  {}  ·  {}", f.label, f.name).bold()));
                }
                lines.push(Line::raw(format!("  {}", f.help)));
                if self.page == Confirm {
                    lines.push(Line::from(
                        format!(
                            "  {}  →  {}",
                            f.display(&f.current()),
                            f.display(&self.field.text)
                        )
                        .cyan(),
                    ));
                    if self.section == AUDIO {
                        if self.index == 0 && self.field.text.is_empty() {
                            lines.push(Line::from(
                                "  Pilih sumber lagi sebelum mulai merekam.".yellow(),
                            ));
                        }
                        "Enter Simpan   Esc Ubah lagi"
                    } else {
                        "Enter Simpan ke .env   Esc Ubah lagi"
                    }
                } else if f.toggle() {
                    lines.push(Line::from(
                        format!("  ◀  {}  ▶", f.display(&self.field.text))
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
    fn scan_waits_then_offers_manual_entry_when_missing() {
        for result in [None, Some(vec![])] {
            let (tx, rx) = tokio::sync::oneshot::channel();
            let mut p = Preferences {
                section: AUDIO,
                page: Devices,
                scan: Some(rx),
                ..Default::default()
            };
            p.key(K::Enter.into());
            assert!(p.page == Devices);
            tx.send(result).unwrap();
            p.poll_devices();
            assert!(!p.scan_status.is_empty());
            p.key(K::Enter.into());
            assert!(p.editing());
        }
    }

    #[test]
    fn audio_picker_reviews_without_saving() {
        let mut p = Preferences {
            section: AUDIO,
            page: Devices,
            index: 1,
            devices: vec!["Test mic".into()],
            ..Default::default()
        };
        p.key(K::Enter.into());
        assert!(p.page == Confirm);
        assert_eq!(p.field.text, "Test mic");
        p.key(K::Esc.into());
        p.key(K::Down.into());
        p.key(K::Enter.into());
        assert!(p.page == Confirm && p.field.text.is_empty());
        p.key(K::Esc.into());
        p.key(K::Down.into());
        p.key(K::Enter.into());
        assert!(p.editing());
        p.key(K::Esc.into());
        assert!(p.page == Devices);
        p.key(K::Esc.into());
        assert!(p.page == List);
    }
    #[tokio::test]
    async fn browse_sections_and_cancel() {
        let mut p = Preferences::default();
        assert!(matches!(p.key(K::Enter.into()), Action::Ai(false)));
        for section in 1..SECTIONS.len() {
            p.key(K::Down.into());
            if section == 1 {
                assert!(matches!(p.key(K::Enter.into()), Action::CustomApi));
                continue;
            }
            p.key(K::Enter.into());
            for _ in 0..p.count() {
                let _ = p.view();
                p.key(K::Down.into());
            }
            if section == ENV {
                assert!(matches!(p.key(K::Enter.into()), Action::Ai(true)));
            } else if section == SERVICE {
                p.key(K::Up.into());
                assert!(matches!(p.key(K::Enter.into()), Action::Stay));
                p.key(K::Esc.into());
                assert!(p.page == List);
            } else {
                p.key(K::Enter.into());
                let _ = p.view();
                if section == AUDIO {
                    assert!(p.page == Devices);
                    p.key(K::Esc.into());
                    p.key(K::Esc.into());
                    continue;
                }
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
