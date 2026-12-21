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
    child: Child,
    #[cfg(windows)]
    pub overlay: Option<crate::overlay::Overlay>,
    pub live: Option<crate::transcription::Live>,
    path: PathBuf,
    errors: fs::File,
    start: Instant,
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
        let source = if mix {
            "[0:a][1:a]amix=inputs=2:duration=shortest"
        } else {
            "[0:a]anull"
        };
        if live {
            cmd.args([
                "-filter_complex",
                &format!("{source},asplit=2[archive][speech]"),
                "-map",
                "[archive]",
            ]);
        } else if mix {
            cmd.args(["-filter_complex", source]);
        }
        cmd.args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-n",
            "-ac",
            "1",
            "-ar",
            "24000",
            "-c:a",
            "flac",
        ])
        .arg(&path);
        if live {
            cmd.args(["-map", "[speech]"])
                .args(crate::transcription::PCM)
                .arg("pipe:1");
        }
        let mut child = cmd
            .stdin(Stdio::piped())
            .stdout(if live { Stdio::piped() } else { Stdio::null() })
            .stderr(errors.try_clone()?)
            .spawn()
            .context("Gagal membuka FFmpeg. Periksa PATH.")?;
        Ok(Self {
            #[cfg(windows)]
            overlay: None,
            live: child
                .stdout
                .take()
                .map(|pipe| crate::transcription::Live::start(pipe, path.with_extension("txt"))),
            child,
            path,
            errors,
            start: Instant::now(),
        })
    }

    pub fn open_overlay(&mut self) -> std::io::Result<()> {
        #[cfg(windows)]
        if super::setting("PERON_OVERLAY", "true") == "true" {
            self.overlay = Some(crate::overlay::Overlay::open(
                self.start,
                self.live.is_some(),
            )?);
        }
        Ok(())
    }

    pub fn seconds(&self) -> u64 {
        self.start.elapsed().as_secs()
    }

    pub fn poll(&mut self) -> Result<()> {
        if let Some(status) = self.child.try_wait()? {
            self.errors.rewind()?;
            let mut buf = vec![];
            (&self.errors).take(1000).read_to_end(&mut buf)?;
            anyhow::bail!(
                "Rekaman terhenti ({status}). Periksa {}. {}",
                self.path.display(),
                String::from_utf8_lossy(&buf)
            )
        }
        Ok(())
    }

    fn finish(&mut self) -> Result<()> {
        self.poll()?;
        if let Some(mut stdin) = self.child.stdin.take() {
            stdin.write_all(b"q\n")?;
        }
        let end = Instant::now() + Duration::from_secs(4);
        loop {
            if let Some(status) = self.child.try_wait()? {
                ensure!(
                    status.success() && fs::metadata(&self.path)?.len() > 0,
                    "Periksa berkas rekaman {}",
                    self.path.display()
                );
                return Ok(());
            }
            ensure!(
                Instant::now() < end,
                "FFmpeg tidak merespons. Periksa {}",
                self.path.display()
            );
            std::thread::sleep(Duration::from_millis(30));
        }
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
        if !matches!(self.child.try_wait(), Ok(Some(_))) {
            if self.child.stdin.is_some() {
                let _ = self.finish();
            }
            if !matches!(self.child.try_wait(), Ok(Some(_))) {
                let _ = self.child.kill();
                let _ = self.child.wait();
            }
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
        .chunks_exact(2)
        .map(|b| i16::from_le_bytes([b[0], b[1]]) as f64)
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
