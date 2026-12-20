//! A recording owns the sender. Dropping it closes the non-activating window.
use std::{
    cell::RefCell,
    io,
    ptr::{null, null_mut},
    sync::{OnceLock, mpsc},
    thread,
    time::{Duration, Instant},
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
    pub fn open(start: Instant, live: bool) -> io::Result<Self> {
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
                        start,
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
                    let mut prev = 0;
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
                        let now = start.elapsed().as_secs();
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
    start: Instant,
    caption: String,
}
thread_local! {static PANEL:RefCell<Option<Panel>>=const{RefCell::new(None)};}
const WIDTH: i32 = 404;
const HEIGHT: i32 = 118;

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
                    hCursor: LoadCursorW(null_mut(), IDC_SIZEALL),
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
            WM_NCHITTEST => HTCAPTION as LRESULT,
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
        label("●  REC", heading(239, 305), 0x7973ff, 13, 700, single);
        let t = panel.start.elapsed().as_secs();
        label(
            &format!("{:02}:{:02}", t / 60, t % 60),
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
        let panel = Overlay::open(Instant::now(), true)?;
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
