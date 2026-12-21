use windows_sys::Win32::{
    System::RemoteDesktop::{WTS_CURRENT_SERVER_HANDLE, WTS_CURRENT_SESSION, WTSSendMessageW},
    UI::WindowsAndMessaging::MB_ICONINFORMATION,
};

pub fn show(text: &str) -> std::io::Result<()> {
    let title: Vec<u16> = "Peron • Pengingat".encode_utf16().collect();
    let body: Vec<u16> = text.encode_utf16().collect();
    let mut response = 0;
    // The session belongs to the signed-in user. Lengths are in bytes.
    // bWait=false lets SQLite commit without waiting for the user to click.
    let sent = unsafe {
        WTSSendMessageW(
            WTS_CURRENT_SERVER_HANDLE,
            WTS_CURRENT_SESSION,
            title.as_ptr(),
            (title.len() * 2) as u32,
            body.as_ptr(),
            (body.len() * 2) as u32,
            MB_ICONINFORMATION,
            60,
            &mut response,
            0,
        )
    };
    if sent == 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}
