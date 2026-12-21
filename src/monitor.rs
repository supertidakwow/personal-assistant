//! One recording clock for the encoder, dashboard and floating controls.
use std::{
    io::{self, Read, Write},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

const RATE: u64 = 24_000;
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Snapshot {
    pub seconds: u64,
    pub paused: bool,
    pub rms: f32,
    pub peak: f32,
}
impl Snapshot {
    pub fn clock(self) -> String {
        let t = self.seconds;
        format!("{:02}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60)
    }
}

#[derive(Default)]
struct State {
    samples: u64,
    paused: bool,
    level: Option<(Instant, f32, f32)>,
    stop: bool,
}

#[derive(Clone, Default)]
pub struct Monitor(Arc<Mutex<State>>);

impl Monitor {
    pub fn snapshot(&self) -> Snapshot {
        let state = self.0.lock().unwrap();
        let (rms, peak) = match state.level {
            Some((when, r, p)) if !state.paused && when.elapsed() < Duration::from_millis(500) => {
                (r, p)
            }
            _ => (-60., -60.),
        };
        Snapshot {
            seconds: state.samples / RATE,
            paused: state.paused,
            rms,
            peak,
        }
    }

    pub fn sample_count(&self) -> u64 {
        self.0.lock().unwrap().samples
    }

    pub fn pause(&self, paused: bool) {
        let mut state = self.0.lock().unwrap();
        state.paused = paused;
        state.level = None;
    }

    #[cfg(windows)]
    pub fn request_stop(&self) {
        self.0.lock().unwrap().stop = true;
    }
    #[cfg(windows)]
    pub fn stop_requested(&self) -> bool {
        self.0.lock().unwrap().stop
    }

    // Drain the input while paused. Only forwarded samples advance the clock.
    pub fn relay(&self, mut input: impl Read, mut output: impl Write) -> io::Result<()> {
        let mut bytes = [0u8; 2400]; // 50 ms of mono signed 16-bit PCM
        let mut carry = 0;
        loop {
            let n = input.read(&mut bytes[carry..])?;
            if n == 0 {
                if carry != 0 {
                    return Err(io::Error::new(
                        io::ErrorKind::UnexpectedEof,
                        "PCM terpotong",
                    ));
                }
                return Ok(());
            }
            let len = n + carry;
            let end = len & !1;
            if end > 0 {
                let chunk = &bytes[..end];
                let mut state = self.0.lock().unwrap();
                if !state.paused && !state.stop {
                    let mut sum = 0.0;
                    let mut peak = 0f32;
                    for pair in chunk.chunks_exact(2) {
                        let v = i16::from_le_bytes([pair[0], pair[1]]) as f32 / 32768.;
                        peak = peak.max(v.abs());
                        sum += v * v;
                    }
                    let count = end / 2;
                    let db = |value: f32| (20. * value.log10()).max(-60.);
                    state.level = Some((Instant::now(), db((sum / count as f32).sqrt()), db(peak)));
                    state.samples += count as u64;
                    drop(state);
                    output.write_all(chunk)?;
                }
            }
            carry = len - end;
            if carry != 0 {
                bytes[0] = bytes[end];
            }
        }
    }
}

#[test]
fn pause_excludes_samples_and_freezes_clock() {
    let monitor = Monitor::default();
    let mut audio = vec![];
    let one_second = [0, 64].repeat(RATE as usize);
    monitor.relay(one_second.as_slice(), &mut audio).unwrap();
    let sample = monitor.snapshot();
    assert_eq!(sample.clock(), "00:00:01");
    assert!((sample.peak + 6.02).abs() < 0.01);
    assert_eq!(sample.peak, sample.rms);
    monitor.pause(true);
    monitor.relay(one_second.as_slice(), &mut audio).unwrap();
    assert_eq!(audio, one_second);
    assert_eq!(monitor.snapshot().seconds, 1);
    assert_eq!(monitor.snapshot().peak, -60.);
    monitor.pause(false);
    monitor.relay(one_second.as_slice(), &mut audio).unwrap();
    assert_eq!(monitor.snapshot().seconds, 2);
    assert_eq!(audio.len(), 96000);
}
