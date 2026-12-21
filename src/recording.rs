use crate::monitor::Monitor;
use crate::status::{Level, Reply};
use anyhow::{Context, Result, ensure};
use chrono::Local;
use std::{
    fs,
    io::{Read, Seek, Write},
    path::PathBuf,
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

pub struct Recording {
    capture: Child,
    encoder: Child,
    pump: Option<std::thread::JoinHandle<std::io::Result<()>>>,
    pub monitor: Monitor,
    #[cfg(windows)]
    pub overlay: Option<crate::overlay::Overlay>,
    pub live: Option<crate::transcription::Live>,
    path: PathBuf,
    errors: fs::File,
}

impl Recording {
    pub fn start() -> Result<Self> {
        let device = super::setting("PERON_MEETING_AUDIO", "");
        ensure!(
            !device.is_empty(),
            "Pilih sumber audio Zoom di PERON_MEETING_AUDIO. Lihat README untuk daftar perangkat Windows."
        );
        ensure!(cfg!(windows), "Perekaman DirectShow memerlukan Windows.");
        let mut cmd = Command::new("ffmpeg");
        let mic = super::setting("PERON_MEETING_MIC", "");
        ensure!(mic != device, "Pilih mikrofon berbeda dari audio rapat.");
        for name in [&device, &mic].into_iter().filter(|n| !n.is_empty()) {
            cmd.args(["-thread_queue_size", "512", "-f", "dshow", "-i"])
                .arg(format!("audio={name}"));
        }
        Self::launch(
            cmd,
            !mic.is_empty(),
            std::path::Path::new("recordings"),
            super::setting("PERON_LIVE_TRANSCRIPT", "true") == "true",
        )
    }

    fn launch(mut cmd: Command, mix: bool, dir: &std::path::Path, live: bool) -> Result<Self> {
        fs::create_dir_all(dir)?;
        let path = dir.join(
            Local::now()
                .format("meeting-%Y%m%d-%H%M%S-%3f.flac")
                .to_string(),
        );
        let errors = tempfile::tempfile()?;
        if mix {
            cmd.args([
                "-filter_complex",
                "[0:a][1:a]amix=inputs=2:duration=shortest",
            ]);
        }
        let mut encoder_cmd = Command::new("ffmpeg");
        encoder_cmd
            .args([
                "-nostdin", "-v", "error", "-n", "-f", "s16le", "-ar", "24000", "-ac", "1", "-i",
                "pipe:0", "-c:a", "flac",
            ])
            .arg(&path);
        if live {
            encoder_cmd.args(crate::transcription::PCM).arg("pipe:1");
        }
        let capture_errors = errors.try_clone()?;
        let mut encoder = encoder_cmd
            .stdin(Stdio::piped())
            .stdout(if live { Stdio::piped() } else { Stdio::null() })
            .stderr(errors.try_clone()?)
            .spawn()
            .context("Gagal membuka encoder FFmpeg")?;
        let capture = cmd
            .args([
                "-v",
                "error",
                "-ac",
                "1",
                "-ar",
                "24000",
                "-f",
                "s16le",
                "-flush_packets",
                "1",
                "pipe:1",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(capture_errors)
            .spawn();
        let mut capture = match capture {
            Ok(child) => child,
            Err(e) => {
                let _ = encoder.kill();
                let _ = encoder.wait();
                return Err(e).context("Gagal membuka sumber FFmpeg");
            }
        };
        let input = capture.stdout.take().unwrap();
        let output = encoder.stdin.take().unwrap();
        let monitor = Monitor::default();
        let source = monitor.clone();
        let pump = std::thread::spawn(move || source.relay(input, output));
        Ok(Self {
            #[cfg(windows)]
            overlay: None,
            live: encoder
                .stdout
                .take()
                .map(|pipe| crate::transcription::Live::start(pipe, path.with_extension("txt"))),
            capture,
            encoder,
            pump: Some(pump),
            monitor,
            path,
            errors,
        })
    }

    pub fn open_overlay(&mut self) -> std::io::Result<()> {
        #[cfg(windows)]
        if super::setting("PERON_OVERLAY", "true") == "true" {
            self.overlay = Some(crate::overlay::Overlay::open(
                self.monitor.clone(),
                self.live.is_some(),
            )?);
        }
        Ok(())
    }

    pub fn poll(&mut self) -> Result<()> {
        if self.capture.try_wait()?.is_some() || self.encoder.try_wait()?.is_some() {
            self.errors.rewind()?;
            let mut buf = vec![];
            (&self.errors).take(1000).read_to_end(&mut buf)?;
            anyhow::bail!(
                "Rekaman terhenti. Periksa {}. {}",
                self.path.display(),
                String::from_utf8_lossy(&buf)
            )
        }
        Ok(())
    }

    fn finish(&mut self) -> Result<()> {
        self.poll()?;
        if let Some(mut stdin) = self.capture.stdin.take() {
            stdin.write_all(b"q\n")?;
        }
        // Closing the capture pipe lets the relay flush and the encoder finalize FLAC.
        let end = Instant::now() + Duration::from_secs(5);
        for process in [&mut self.capture, &mut self.encoder] {
            loop {
                if let Some(status) = process.try_wait()? {
                    ensure!(
                        status.success(),
                        "FFmpeg berhenti ({status}). Periksa {}",
                        self.path.display()
                    );
                    break;
                }
                ensure!(
                    Instant::now() < end,
                    "FFmpeg tidak merespons. Periksa {}",
                    self.path.display()
                );
                std::thread::sleep(Duration::from_millis(30));
            }
        }
        if let Some(pump) = self.pump.take() {
            pump.join()
                .map_err(|_| anyhow::anyhow!("Aliran audio terhenti"))??;
        }
        ensure!(
            self.monitor.sample_count() > 0 && fs::metadata(&self.path)?.len() > 0,
            "Berkas audio kosong"
        );
        Ok(())
    }

    pub fn stop(mut self) -> Result<Reply> {
        self.finish()?;
        #[cfg(windows)]
        self.overlay.take();
        let mut level = Level::Success;
        let mut info = format!("Rekaman tersimpan di {}", self.path.display());
        if let Some(live) = self.live.take() {
            match live.finish() {
                Ok(()) => info.push_str(&format!(
                    " · Transkrip {}",
                    self.path.with_extension("txt").display()
                )),
                Err(err) => {
                    level = Level::Warning;
                    info.push_str(&format!(" · Whisper gagal: {err:#}"));
                }
            }
        }
        Ok(Reply::new(level, info))
    }
}

impl Drop for Recording {
    fn drop(&mut self) {
        if self.capture.stdin.is_some() && self.capture.try_wait().ok().flatten().is_none() {
            let _ = self.finish();
        }
        for child in [&mut self.capture, &mut self.encoder] {
            if !matches!(child.try_wait(), Ok(Some(_))) {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
        if let Some(pump) = self.pump.take() {
            let _ = pump.join();
        }
    }
}

#[test]
#[ignore = "memerlukan FFmpeg dengan lavfi"]
fn mix_and_decode() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut cmd = Command::new("ffmpeg");
    for freq in ["440", "880"] {
        cmd.args(["-re", "-f", "lavfi", "-i"])
            .arg(format!("sine=frequency={freq}"));
    }
    let recording = Recording::launch(cmd, true, dir.path(), true)?;
    let path = recording.path.clone();
    std::thread::sleep(Duration::from_millis(1200));
    recording.stop()?;
    let audio = Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(path)
        .args(["-f", "s16le", "-"])
        .output()?;
    assert!(audio.status.success());
    let samples: Vec<_> = audio
        .stdout
        .as_chunks::<2>()
        .0
        .iter()
        .map(|b| i16::from_le_bytes(*b) as f64)
        .collect();
    assert!(samples.len() > 6000);
    for hz in [440., 880.] {
        let power = samples
            .iter()
            .enumerate()
            .map(|(i, s)| s * (std::f64::consts::TAU * hz * i as f64 / 24000.).sin())
            .sum::<f64>();
        assert!(power.abs() / samples.len() as f64 > 100.);
    }
    Ok(())
}

#[test]
#[ignore = "memerlukan FFmpeg dengan lavfi"]
fn pause_removes_audio_from_flac_without_whisper() -> Result<()> {
    use std::thread::sleep;
    let dir = tempfile::tempdir()?;
    let mut cmd = Command::new("ffmpeg");
    cmd.args(["-re", "-f", "lavfi", "-i", "sine=frequency=640"]);
    let recording = Recording::launch(cmd, false, dir.path(), false)?;
    let monitor = recording.monitor.clone();
    let file = recording.path.clone();
    let wait_for_audio = |from| -> Result<()> {
        let end = Instant::now() + Duration::from_secs(4);
        while monitor.sample_count() < from + 7200 {
            ensure!(Instant::now() < end, "Tidak ada audio");
            sleep(Duration::from_millis(20));
        }
        Ok(())
    };
    wait_for_audio(0)?;
    assert!(monitor.snapshot().peak > -30.);
    monitor.pause(true);
    let before = monitor.sample_count();
    sleep(Duration::from_millis(650));
    assert_eq!(monitor.sample_count(), before);
    monitor.pause(false);
    wait_for_audio(before)?;
    recording.stop()?;
    let decoded = Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(&file)
        .args(["-f", "s16le", "-"])
        .output()?;
    assert!(decoded.status.success());
    assert_eq!(decoded.stdout.len() as u64, monitor.sample_count() * 2);
    assert!(!file.with_extension("txt").exists());
    Ok(())
}
