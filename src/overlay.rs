//! A recording owns the sender. Dropping it closes the non-activating window.
use crate::monitor::Monitor;
use std::{
    cell::RefCell,
    io,
    ptr::{null, null_mut},
    sync::{OnceLock, mpsc},
    thread,
    time::Duration,
};
use windows_sys::{
    Win32::{
        Foundation::*, Graphics::Gdi::*, System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::*,
    },
    core::w,
};

pub struct Overlay(mpsc::Sender<String>);

impl Overlay {
    pub fn open(monitor: Monitor, live: bool) -> io::Result<Self> {
        let (tx, rx) = mpsc::channel();
        let (ready, wait) = mpsc::sync_channel(1);
        thread::Builder::new()
            .name("peron-overlay".into())
            .spawn(move || {
                let caption = if live {
                    "Whisper  ·  Menunggu ucapan…"
                } else {
                    "Audio saja  ·  Transkripsi nonaktif"
                };
                PANEL.with_borrow_mut(|state| {
                    *state = Some(Panel {
                        monitor: monitor.clone(),
                        caption: caption.into(),
                    })
                });
                // HWND and all GDI resources stay on this thread.
                unsafe {
                    let hwnd = match create() {
                        Ok(hwnd) => hwnd,
                        Err(err) => {
                            let _ = ready.send(Err(err));
                            return;
                        }
                    };
                    let _ = ready.send(Ok(()));
                    let mut msg = MSG::default();
                    let mut prev = monitor.snapshot();
                    loop {
                        while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                            TranslateMessage(&msg);
                            DispatchMessageW(&msg);
                        }
                        let updated = match rx.recv_timeout(Duration::from_millis(33)) {
                            Ok(text) => {
                                PANEL.with_borrow_mut(|p| {
                                    if let Some(p) = p {
                                        p.caption = text;
                                    }
                                });
                                true
                            }
                            Err(mpsc::RecvTimeoutError::Timeout) => false,
                            Err(mpsc::RecvTimeoutError::Disconnected) => break,
                        };
                        let now = monitor.snapshot();
                        if updated || now != prev {
                            InvalidateRect(hwnd, null(), 0);
                            prev = now;
                        }
                    }
                    DestroyWindow(hwnd);
                }
            })?;
        wait.recv_timeout(Duration::from_secs(2))
            .map_err(io::Error::other)??;
        Ok(Self(tx))
    }
    pub fn caption(&self, text: &str) {
        let _ = self.0.send(text.to_owned());
    }
}

struct Panel {
    monitor: Monitor,
    caption: String,
}
thread_local! {static PANEL:RefCell<Option<Panel>>=const{RefCell::new(None)};}
const WIDTH: i32 = 404;
const HEIGHT: i32 = 188;
const PAUSE: RECT = RECT {
    left: 18,
    top: 141,
    right: 197,
    bottom: 175,
};
const STOP: RECT = RECT {
    left: 207,
    top: 141,
    right: 386,
    bottom: 175,
};

fn hit(rect: RECT, x: i32, y: i32) -> bool {
    (rect.left..rect.right).contains(&x) && (rect.top..rect.bottom).contains(&y)
}

unsafe fn create() -> io::Result<HWND> {
    // The class is shared across successive recording sessions.
    static CLASS: OnceLock<Result<(), i32>> = OnceLock::new();
    unsafe {
        let instance = GetModuleHandleW(null());
        let name = w!("Peron.Recording");
        CLASS
            .get_or_init(|| {
                let wc = WNDCLASSW {
                    lpfnWndProc: Some(window_proc),
                    hInstance: instance,
                    lpszClassName: name,
                    hCursor: LoadCursorW(null_mut(), IDC_HAND),
                    ..Default::default()
                };
                if RegisterClassW(&wc) == 0 {
                    Err(GetLastError() as i32)
                } else {
                    Ok(())
                }
            })
            .map_err(io::Error::from_raw_os_error)?;
        let mut area = RECT::default();
        if SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut area as *mut RECT).cast(), 0) == 0 {
            return Err(io::Error::last_os_error());
        }
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
            name,
            w!("Peron"),
            WS_POPUP,
            area.right - WIDTH - 24,
            area.top + 24,
            WIDTH,
            HEIGHT,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if hwnd.is_null() {
            return Err(io::Error::last_os_error());
        }
        let region = CreateRoundRectRgn(0, 0, WIDTH + 1, HEIGHT + 1, 28, 28);
        // A successful SetWindowRgn transfers ownership to Windows.
        if SetWindowRgn(hwnd, region, 0) == 0 {
            DeleteObject(region);
        }
        ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        Ok(hwnd)
    }
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_NCHITTEST => {
                let mut rect = RECT::default();
                GetWindowRect(hwnd, &mut rect);
                let x = lp as i16 as i32 - rect.left;
                let y = (lp >> 16) as i16 as i32 - rect.top;
                if hit(PAUSE, x, y) || hit(STOP, x, y) {
                    HTCLIENT as LRESULT
                } else {
                    HTCAPTION as LRESULT
                }
            }
            WM_LBUTTONDOWN => {
                let x = lp as i16 as i32;
                let y = (lp >> 16) as i16 as i32;
                PANEL.with_borrow(|panel| {
                    if let Some(p) = panel {
                        if hit(PAUSE, x, y) {
                            p.monitor.pause(!p.monitor.snapshot().paused);
                        }
                        if hit(STOP, x, y) {
                            p.monitor.request_stop();
                        }
                    }
                });
                InvalidateRect(hwnd, null(), 0);
                0
            }
            WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
            WM_CLOSE | WM_NCRBUTTONUP => 0,
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(hwnd, &mut ps);
                PANEL.with_borrow(|p| {
                    if let Some(p) = p {
                        paint(dc, p);
                    }
                });
                EndPaint(hwnd, &ps);
                0
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}

unsafe fn paint(dc: HDC, panel: &Panel) {
    unsafe {
        let mem = CreateCompatibleDC(dc);
        let bitmap = CreateCompatibleBitmap(dc, WIDTH, HEIGHT);
        let original = SelectObject(mem, bitmap);
        let fill = |rect: RECT, color: u32| {
            let brush = CreateSolidBrush(color);
            FillRect(mem, &rect, brush);
            DeleteObject(brush);
        };
        fill(
            RECT {
                left: 0,
                top: 0,
                right: WIDTH,
                bottom: HEIGHT,
            },
            0x241b18,
        );
        fill(
            RECT {
                left: 18,
                top: 40,
                right: 386,
                bottom: 41,
            },
            0x443732,
        );
        SetBkMode(mem, TRANSPARENT as i32);
        let label =
            |text: &str, mut area: RECT, color: u32, size: i32, weight: i32, format: u32| {
                let font = CreateFontW(
                    -size,
                    0,
                    0,
                    0,
                    weight,
                    0,
                    0,
                    0,
                    1,
                    0,
                    0,
                    5,
                    0,
                    w!("Segoe UI"),
                );
                let old = SelectObject(mem, font);
                SetTextColor(mem, color);
                let mut wide: Vec<u16> = text.encode_utf16().collect();
                DrawTextW(
                    mem,
                    wide.as_mut_ptr(),
                    wide.len() as i32,
                    &mut area,
                    format | DT_NOPREFIX,
                );
                SelectObject(mem, old);
                DeleteObject(font);
            };
        let heading = |left, right| RECT {
            left,
            top: 9,
            right,
            bottom: 32,
        };
        let single = DT_SINGLELINE | DT_VCENTER;
        label("Peron", heading(18, 110), 0xe7ecc3, 17, 700, single);
        let state = panel.monitor.snapshot();
        let (mode, accent) = if state.paused {
            ("Ⅱ  JEDA", 0x65ceff)
        } else {
            ("●  REC", 0x7973ff)
        };
        label(mode, heading(237, 305), accent, 13, 700, single);
        label(
            &state.clock(),
            heading(304, 385),
            0xf8f5f3,
            16,
            600,
            single | DT_RIGHT,
        );
        label(
            &panel.caption,
            RECT {
                left: 18,
                top: 49,
                right: 386,
                bottom: 108,
            },
            0xf8f5f3,
            15,
            400,
            DT_WORDBREAK | DT_END_ELLIPSIS,
        );
        // Fill to RMS, with a separate sample peak marker. GDI colors are COLORREF.
        let scale = |db: f32| 18 + ((db + 60.) / 60. * 280.) as i32;
        let bar = |left, right| RECT {
            left,
            top: 117,
            right,
            bottom: 124,
        };
        fill(bar(18, 300), 0x443732);
        for (lo, hi, color) in [
            (-60., -20., 0xb9db66),
            (-20., -9., 0x65ceff),
            (-9., 0., 0x7973ff),
        ] {
            if state.rms > lo {
                fill(bar(scale(lo), scale(state.rms.min(hi))), color);
            }
        }
        let mut db = "Hening".to_string();
        if state.peak > -60. {
            let peak = scale(state.peak);
            fill(bar(peak, peak + 2), 0xffffff);
            db = format!("{:.1} dBFS", state.peak);
        }
        label(
            if state.paused { "Jeda" } else { &db },
            RECT {
                left: 302,
                top: 108,
                right: 386,
                bottom: 133,
            },
            0xd9ccc6,
            12,
            500,
            single | DT_RIGHT,
        );
        fill(PAUSE, 0x443732);
        fill(STOP, 0x38304c);
        label(
            if state.paused { "Lanjutkan" } else { "Jeda" },
            PAUSE,
            0xf8f5f3,
            14,
            600,
            single | DT_CENTER,
        );
        label("■   Stop", STOP, 0xaaa4ff, 14, 600, single | DT_CENTER);
        BitBlt(dc, 0, 0, WIDTH, HEIGHT, mem, 0, 0, SRCCOPY);
        SelectObject(mem, original);
        DeleteObject(bitmap);
        DeleteDC(mem);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "membuka panel sementara di desktop Windows"]
    fn recording_window_lifecycle() -> io::Result<()> {
        let monitor = Monitor::default();
        let panel = Overlay::open(monitor.clone(), true)?;
        panel.caption("[00:00] Uji transkrip Peron");
        // Only match the Peron class in this test process.
        unsafe {
            let hwnd = FindWindowW(w!("Peron.Recording"), w!("Peron"));
            let mut pid = 0;
            GetWindowThreadProcessId(hwnd, &mut pid);
            assert_eq!(pid, std::process::id());
            assert_ne!(IsWindowVisible(hwnd), 0);
            let style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
            assert_ne!(style & WS_EX_TOPMOST, 0);
            assert_ne!(style & WS_EX_NOACTIVATE, 0);
            SendMessageW(hwnd, WM_LBUTTONDOWN, 0, (150 << 16) | 50);
            assert!(monitor.snapshot().paused);
            SendMessageW(hwnd, WM_LBUTTONDOWN, 0, (150 << 16) | 255);
            assert!(monitor.stop_requested());
            drop(panel);
            for _ in 0..50 {
                if IsWindow(hwnd) == 0 {
                    return Ok(());
                }
                thread::sleep(Duration::from_millis(20));
            }
        }
        panic!("Overlay masih terbuka setelah sesi berakhir");
    }
}
