//! Edit only explicit Peron settings. Keep process environment immutable after startup.
use anyhow::{Context, Result, ensure};
use std::{
    collections::{HashMap, HashSet},
    fs,
    io::Write,
    path::Path,
    sync::{OnceLock, RwLock},
};

pub const AI: [&str; 3] = ["PERON_PROVIDER", "PERON_BASE_URL", "PERON_MODEL"];
static SHELL: OnceLock<HashSet<String>> = OnceLock::new();
static SESSION: RwLock<Option<HashMap<String, String>>> = RwLock::new(None);

pub fn init() {
    SHELL.get_or_init(|| {
        std::env::vars_os()
            .filter_map(|(k, _)| k.into_string().ok())
            .filter(|k| k.starts_with("PERON_"))
            .collect()
    });
}
pub fn locked(name: &str) -> bool {
    SHELL.get().is_some_and(|s| s.contains(name))
}
pub fn value(name: &str) -> Option<String> {
    SESSION
        .read()
        .unwrap()
        .as_ref()
        .and_then(|map| map.get(name).cloned())
        .or_else(|| std::env::var(name).ok())
}

pub fn save(changes: &[(&str, &str)]) -> Result<()> {
    for (k, _) in changes {
        ensure!(
            !locked(k),
            "{k} diatur oleh terminal. Hapus variabel itu lalu buka ulang Peron."
        );
    }
    update(Path::new(".env"), changes)?;
    let mut guard = SESSION.write().unwrap();
    let map = guard.get_or_insert_with(HashMap::new);
    for (key, value) in changes {
        map.insert(key.to_string(), value.to_string());
    }
    Ok(())
}

fn comment(s: &str) -> &str {
    let mut quote = None;
    let mut escape = false;
    let mut space = true;
    for (i, c) in s.char_indices() {
        if escape {
            escape = false;
        } else if c == '\\' && quote != Some('\'') {
            escape = true;
        } else if quote == Some(c) {
            quote = None;
        } else if quote.is_none() {
            if matches!(c, '\'' | '"') {
                quote = Some(c);
            }
            if c == '#' && space {
                return &s[i..];
            }
        }
        space = c.is_whitespace();
    }
    ""
}

fn parse(s: &str) -> Result<Vec<(String, String)>> {
    dotenvy::from_read_iter(s.as_bytes())
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| {
            anyhow::anyhow!(
                "Format .env tidak valid. Periksa tanda kutip dan baris yang terpotong."
            )
        })
}

fn update(path: &Path, changes: &[(&str, &str)]) -> Result<()> {
    ensure!(!path.is_symlink(), "Peron tidak mengubah tautan .env.");
    let original = match fs::read_to_string(path) {
        Ok(v) => v,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e.into()),
    };
    let before = parse(&original)?;
    if changes.iter().any(|(key, _)| *key == "PERON_BASE_URL") {
        let file_value = |name: &str| {
            before
                .iter()
                .find(|(k, _)| k == name)
                .map(|(_, v)| v.as_str())
                .unwrap_or("")
        };
        ensure!(
            file_value("PERON_API_KEY").is_empty()
                || (file_value("PERON_API_KEY") == crate::setting("PERON_API_KEY", "")
                    && file_value("PERON_BASE_URL") == crate::setting("PERON_BASE_URL", "")),
            "Kunci atau alamat server di .env berbeda dari sesi ini. Buka ulang Peron dan periksa pengaturan terminal."
        );
    }
    let newline = if original.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let mut output = original.clone();
    for &(name, value) in changes {
        ensure!(
            name.starts_with("PERON_")
                && name != "PERON_API_KEY"
                && !value.contains(char::is_control),
            "Nilai ini tidak bisa disimpan di .env."
        );
        let encoded = value
            .replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace('$', "\\$");
        let assignment = format!("{name}=\"{encoded}\"");
        let mut next = String::new();
        let mut found = false;
        for line in output.split_inclusive('\n') {
            let body = line.trim_end_matches(['\r', '\n']);
            if let Some((left, right)) = body.split_once('=')
                && (left.split_whitespace().eq([name])
                    || left.split_whitespace().eq(["export", name]))
            {
                ensure!(
                    !found,
                    "{name} muncul dua kali di .env. Sisakan satu baris."
                );
                found = true;
                next.push_str(&assignment);
                let note = comment(right);
                if !note.is_empty() {
                    next.push(' ');
                    next.push_str(note);
                }
                next.push_str(&line[body.len()..]);
            } else {
                next.push_str(line);
            }
        }
        if !found {
            if !next.is_empty() && !next.ends_with('\n') {
                next.push_str(newline);
            }
            next.push_str(&assignment);
            next.push_str(newline);
        }
        output = next;
    }
    let after = parse(&output)?;
    for &(name, value) in changes {
        ensure!(
            after
                .iter()
                .filter(|(k, _)| k == name)
                .map(|(_, v)| v.as_str())
                .eq([value]),
            "Periksa baris {name} di .env. Perubahan belum disimpan."
        );
    }
    let unchanged = |(k, _): &&(String, String)| !changes.iter().any(|(name, _)| name == k);
    ensure!(
        before
            .iter()
            .filter(unchanged)
            .eq(after.iter().filter(unchanged)),
        "Perubahan memengaruhi variabel lain di .env. Periksa referensi antarvariabel."
    );
    let mut tmp = tempfile::NamedTempFile::new_in(path.parent().unwrap_or(Path::new(".")))?;
    tmp.write_all(output.as_bytes())?;
    tmp.as_file().sync_all()?;
    tmp.persist(path)
        .context("Gagal mengganti .env. Periksa izin folder proyek.")?;
    Ok(())
}

#[test]
fn preserve_env() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join(".env");
    let head = "# Catatan\r\nPERON_API_KEY=private\r\nOTHER=keep\r\n";
    fs::write(
        &path,
        format!("{head}export PERON_MEETING_AUDIO = \"# one\" # keep"),
    )?;
    let device = r#"C:\Audio $test "Zoom" #2"#;
    update(
        &path,
        &[("PERON_MEETING_AUDIO", device), ("PERON_OVERLAY", "true")],
    )?;
    let s = fs::read_to_string(&path)?;
    assert!(s.starts_with(head) && s.ends_with("# keep\r\nPERON_OVERLAY=\"true\"\r\n"));
    assert_eq!(parse(&s)?[2].1, device);
    let duplicate = format!("{s}PERON_OVERLAY=false");
    fs::write(&path, &duplicate)?;
    assert!(update(&path, &[("PERON_OVERLAY", "true")]).is_err());
    assert_eq!(fs::read_to_string(path)?, duplicate);
    Ok(())
}
