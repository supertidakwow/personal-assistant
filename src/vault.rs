use windows_sys::Win32::Security::Credentials::*;
fn target(url: &str) -> Vec<u16> {
    format!("Peron/{url}\0").encode_utf16().collect()
}
pub fn read(url: &str) -> Option<String> {
    let mut ptr = std::ptr::null_mut();
    // CredReadW owns the buffer until CredFree. Copy the blob before releasing it.
    unsafe {
        if CredReadW(target(url).as_ptr(), CRED_TYPE_GENERIC, 0, &mut ptr) == 0 {
            return None;
        }
        let cred = &*ptr;
        let key = if cred.CredentialBlobSize > 0 && !cred.CredentialBlob.is_null() {
            String::from_utf8(
                std::slice::from_raw_parts(cred.CredentialBlob, cred.CredentialBlobSize as usize)
                    .to_vec(),
            )
            .ok()
        } else {
            None
        };
        CredFree(ptr.cast());
        key
    }
}
pub fn write(url: &str, key: &str) -> std::io::Result<()> {
    let mut name = target(url);
    let mut bytes = key.as_bytes().to_vec();
    let cred = CREDENTIALW {
        Type: CRED_TYPE_GENERIC,
        TargetName: name.as_mut_ptr(),
        CredentialBlobSize: bytes.len() as u32,
        CredentialBlob: bytes.as_mut_ptr(),
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        ..Default::default()
    };
    // Name and blob stay alive for the synchronous write.
    if unsafe { CredWriteW(&cred, 0) } == 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}
