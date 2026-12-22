use anyhow::{Result, bail};

pub type Entry = (&'static str, &'static str);
const ALL: &[Entry] = &[
    ("/help", "Lihat semua perintah"),
    ("/doctor", "Cek koneksi AI dan kesiapan rekaman"),
    ("/setup", "Atur Peron dari awal"),
    ("/settings", "Atur API kustom, chat, dan audio"),
    ("/provider", "Pilih penyedia AI"),
    ("/model", "Lihat model dari penyedia aktif"),
    ("/record", "Mulai rekaman"),
    ("/remind", "HH:MM pesan · buat pengingat"),
    ("/resume", "Lanjutkan rekaman"),
    ("/pause", "Jeda rekaman"),
    ("/stop", "Simpan rekaman"),
    ("/list", "Lihat pengingat"),
    ("/delete", "HH:MM · hapus pengingat"),
    ("/transcribe", "FILE · ubah audio menjadi teks"),
    ("/background", "Kelola pengingat latar"),
    ("/profile", "[teks] · lihat atau ubah profil"),
    ("/clear", "Bersihkan percakapan"),
    ("/session", "Lihat ringkasan sesi"),
    ("/new", "Kembali ke beranda · chat baru"),
    ("/forget", "Hapus sesi aktif dari perangkat"),
    ("/search", "topik · cari di web"),
    ("/news", "topik · berita terbaru"),
    ("/finance", "simbol · harga terakhir"),
    ("/browse", "URL · baca artikel HTTPS"),
    ("/history", "Riwayat input sesi ini"),
];

pub fn matches(input: &str) -> Vec<Entry> {
    if !input.starts_with('/') || input.contains(char::is_whitespace) {
        return vec![];
    }
    ALL.iter()
        .copied()
        .filter(|(cmd, _)| cmd.starts_with(input))
        .collect()
}

pub fn validate(input: &str) -> Result<()> {
    if let Some(cmd) = input
        .split_whitespace()
        .next()
        .filter(|s| s.starts_with('/'))
        && !ALL.iter().any(|(name, _)| *name == cmd)
    {
        let hint = ALL
            .iter()
            .min_by_key(|(name, _)| {
                strsim::levenshtein(name, &cmd.chars().take(32).collect::<String>())
            })
            .unwrap()
            .0;
        bail!("Perintah tidak dikenal. Maksudmu {hint}? Lihat /help.")
    }
    Ok(())
}

pub fn help() -> String {
    let mut text = String::from("Perintah Peron\n");
    for (cmd, tip) in ALL {
        text.push_str(&format!("{cmd:14} {tip}\n"));
    }
    text + "↑↓ pilih · Tab/Enter lengkapi · Ctrl+J baris baru · Ctrl+L bersihkan · Ctrl+Q keluar"
}

#[test]
fn command_source() {
    assert_eq!(matches("/re").len(), 3);
    assert!(
        validate("/remid")
            .unwrap_err()
            .to_string()
            .contains("/remind")
    );
    assert!(matches("/remind ").is_empty());
    for &(cmd, _) in ALL {
        assert!(validate(cmd).is_ok() && help().contains(cmd));
    }
}
