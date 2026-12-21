use crate::status::{Level, Reply};
use anyhow::{Context, Result, ensure};
use std::{
    fs::File,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::mpsc,
    thread,
};
use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperState};

const RATE: usize = 16000;
pub const PCM: [&str; 8] = [
    "-ac",
    "1",
    "-ar",
    "16000",
    "-f",
    "s16le",
    "-c:a",
    "pcm_s16le",
];

pub fn model() -> PathBuf {
    super::setting("PERON_WHISPER_MODEL", "models/ggml-small.bin").into()
}

struct Decoder {
    state: WhisperState,
    language: String,
}
impl Decoder {
    fn load() -> Result<Self> {
        let path = model();
        ensure!(
            path.is_file(),
            "Model Whisper belum tersedia di {}",
            path.display()
        );
        let language = super::setting("PERON_WHISPER_LANGUAGE", "id");
        ensure!(
            language == "auto" || whisper_rs::get_lang_id(&language).is_some(),
            "Bahasa Whisper tidak dikenal"
        );
        whisper_rs::install_logging_hooks();
        let ctx = WhisperContext::new_with_params(&path, Default::default())
            .context("Gagal memuat model Whisper")?;
        Ok(Self {
            state: ctx.create_state()?,
            language,
        })
    }
    fn decode(&mut self, samples: &[f32]) -> Result<String> {
        if samples.iter().all(|x| x.abs() < 0.001) {
            return Ok(String::new());
        }
        let mut p = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
        p.set_language(Some(&self.language));
        p.set_print_progress(false);
        p.set_print_realtime(false);
        p.set_print_timestamps(false);
        p.set_print_special(false);
        p.set_no_context(true);
        self.state.full(p, samples)?;
        Ok(self
            .state
            .as_iter()
            .map(|s| s.to_string())
            .collect::<String>()
            .trim()
            .to_owned())
    }
}

// FFmpeg may split a sample across pipe reads. Keep the last partial window.
fn windows(
    mut input: impl Read,
    seconds: usize,
    mut send: impl FnMut(usize, Vec<f32>) -> Result<()>,
) -> Result<()> {
    let mut offset = 0;
    loop {
        let mut bytes = Vec::new();
        input
            .by_ref()
            .take((RATE * seconds * 2) as u64)
            .read_to_end(&mut bytes)?;
        if bytes.is_empty() {
            return Ok(());
        }
        ensure!(bytes.len() % 2 == 0, "PCM terpotong");
        let samples = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| i16::from_le_bytes(*b) as f32 / 32768.)
            .collect();
        send(offset, samples)?;
        offset += seconds;
    }
}

fn line(t: usize, text: &str) -> String {
    format!("[{:02}:{:02}] {text}", t / 60, t % 60)
}

pub fn file(path: &Path) -> Result<String> {
    ensure!(path.is_file(), "Gunakan /transcribe <file audio>");
    let mut decoder = Decoder::load()?;
    let mut ff = Command::new("ffmpeg")
        .args([
            "-nostdin",
            "-v",
            "error",
            "-protocol_whitelist",
            "file",
            "-i",
        ])
        .arg(path.canonicalize()?)
        .args(PCM)
        .arg("pipe:1")
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .context("Periksa FFmpeg di PATH")?;
    let mut text = String::new();
    let result = windows(ff.stdout.take().unwrap(), 25, |t, s| {
        let words = decoder.decode(&s)?;
        if !words.is_empty() {
            text.push_str(&line(t, &words));
            text.push('\n');
        }
        Ok(())
    });
    if result.is_err() {
        let _ = ff.kill();
    }
    let status = ff.wait()?;
    result?;
    ensure!(status.success(), "FFmpeg tidak dapat membaca audio");
    ensure!(!text.is_empty(), "Tidak ada ucapan terdeteksi");
    let output = path.with_extension("txt");
    File::create_new(&output)
        .context("Pilih nama lain jika transkrip sudah ada")?
        .write_all(text.as_bytes())?;
    Ok(format!("{}\n{text}", output.display()))
}

pub struct Live {
    pub lines: mpsc::Receiver<Reply>,
    worker: thread::JoinHandle<Result<()>>,
}
impl Live {
    pub fn start(input: impl Read + Send + 'static, path: PathBuf) -> Self {
        Self::with_decoder(input, path, || {
            let mut model = Decoder::load()?;
            Ok(move |samples: &[f32]| model.decode(samples))
        })
    }
    fn with_decoder<D: FnMut(&[f32]) -> Result<String>>(
        mut input: impl Read + Send + 'static,
        path: PathBuf,
        load: impl FnOnce() -> Result<D> + Send + 'static,
    ) -> Self {
        let (tx, lines) = mpsc::channel();
        // Never let a slow model block the recording pipe.
        let (audio, chunks) = mpsc::sync_channel(3);
        let notices = tx.clone();
        thread::spawn(move || {
            let result = windows(&mut input, 5, |t, s| {
                if let Err(mpsc::TrySendError::Full(_)) = audio.try_send((t, s)) {
                    let _ = notices.send(Reply::new(
                        Level::Warning,
                        line(
                            t,
                            "Whisper tertinggal. Bagian ini hanya tersimpan di audio.",
                        ),
                    ));
                }
                Ok(())
            });
            if let Err(err) = result {
                let _ = notices.send(Reply::new(Level::Error, err.to_string()));
            }
        });
        let worker = thread::spawn(move || {
            let run = || -> Result<()> {
                let mut decode = load()?;
                let mut out = File::create_new(&path)?;
                for (t, s) in chunks {
                    let words = decode(&s)?;
                    if words.is_empty() {
                        continue;
                    }
                    let text = line(t, &words);
                    writeln!(out, "{text}")?;
                    let _ = tx.send(Reply::plain(text));
                }
                Ok(())
            };
            let result = run();
            if let Err(err) = &result {
                let _ = tx.send(Reply::new(
                    Level::Warning,
                    format!("Whisper berhenti, audio tetap direkam. {err:#}"),
                ));
            }
            result
        });
        Self { lines, worker }
    }
    pub fn finish(self) -> Result<()> {
        self.worker
            .join()
            .map_err(|_| anyhow::anyhow!("Whisper terhenti"))?
    }
}

#[test]
fn pcm_windows_and_tail() -> Result<()> {
    let data = [0, 128].repeat(RATE + 4000);
    let mut sizes = Vec::new();
    windows(&data[..], 1, |t, s| {
        assert_eq!(s[0], -1.);
        sizes.push((t, s.len()));
        Ok(())
    })?;
    assert_eq!(sizes, [(0, RATE), (1, 4000)]);
    assert_eq!(line(65, "halo"), "[01:05] halo");
    assert!(windows(&[1u8][..], 1, |_, _| Ok(())).is_err());
    Ok(())
}

#[test]
fn captions_match_saved_transcript() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("meeting.txt");
    let pcm = std::io::Cursor::new(vec![0u8; RATE * 2 * 6]);
    let live = Live::with_decoder(pcm, path.clone(), || {
        Ok(|s: &[f32]| Ok(format!("{} detik", s.len() / RATE)))
    });
    let lines = live
        .lines
        .iter()
        .map(|reply| reply.text)
        .collect::<Vec<_>>();
    live.finish()?;
    assert_eq!(lines, ["[00:00] 5 detik", "[00:05] 1 detik"]);
    assert_eq!(std::fs::read_to_string(path)?, lines.join("\n") + "\n");
    Ok(())
}
