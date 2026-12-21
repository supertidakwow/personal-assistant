use crate::status::{Level, Reply};
use anyhow::{Context, Result, bail, ensure};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Stdio,
};

const HELP: &str = "/background install   Pasang atau perbarui\n/background start     Jalankan\n/background stop      Hentikan sementara\n/background uninstall Hapus layanan, simpan data";

fn action(args: &str) -> Result<&str> {
    match args.trim() {
        "" => Ok("status"),
        name @ ("status" | "install" | "start" | "stop" | "uninstall") => Ok(name),
        _ => bail!("Gunakan /background untuk status.\n{HELP}"),
    }
}

fn folder() -> Result<PathBuf> {
    Ok(
        PathBuf::from(std::env::var_os("LOCALAPPDATA").context("LOCALAPPDATA tidak tersedia")?)
            .join("Peron"),
    )
}

fn remember(dir: &Path) -> Result<()> {
    fs::create_dir_all(dir)?;
    fs::write(dir.join("background-setup.done"), b"1")?;
    Ok(())
}

async fn invoke(name: &str) -> Result<String> {
    let script = Path::new("scripts/peron-service.ps1");
    ensure!(
        script.is_file(),
        "Jalankan Peron dari folder proyek yang berisi scripts/peron-service.ps1"
    );
    let output = tokio::process::Command::new("powershell.exe")
        .args(["-NoLogo", "-NoProfile", "-NonInteractive", "-File"])
        .arg(script)
        .arg(name)
        .stdin(Stdio::null())
        .output()
        .await
        .context("Gagal menjalankan Windows PowerShell")?;
    ensure!(
        output.status.success(),
        "Perintah latar gagal. {}",
        String::from_utf8_lossy(&output.stderr).trim()
    );
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

pub async fn command(args: &str) -> Result<Reply> {
    let name = action(args)?;
    if !cfg!(windows) {
        if name == "status" {
            return Ok(Reply::new(
                Level::Info,
                "Installer latar tersedia di Windows. Di Linux jalankan cargo run --locked --bin peron-worker.",
            ));
        }
        bail!("Pengelolaan layanan otomatis memerlukan Windows.");
    }
    let mut reply = invoke(name).await?;
    let mut level = if name == "status" {
        Level::Info
    } else {
        Level::Success
    };
    if matches!(name, "install" | "uninstall") {
        if let Err(err) = folder().and_then(|dir| remember(&dir)) {
            level = Level::Warning;
            reply.push_str(&format!("\nPilihan setup gagal disimpan. {err}"));
        }
    }
    if args.trim().is_empty() {
        reply.push_str(&format!("\n{HELP}"));
    }
    Ok(Reply::new(level, reply))
}

pub fn offer() -> bool {
    cfg!(windows) && folder().is_ok_and(|dir| pending(&dir))
}
fn pending(dir: &Path) -> bool {
    !dir.join("background-setup.done").exists() && !dir.join("peron-worker.exe").exists()
}
pub fn skip() -> Result<()> {
    remember(&folder()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn remember_background_choice() -> Result<()> {
        let dir = tempfile::tempdir()?;
        assert!(pending(dir.path()));
        remember(dir.path())?;
        assert!(!pending(dir.path()));
        let existing = tempfile::tempdir()?;
        fs::write(existing.path().join("peron-worker.exe"), [])?;
        assert!(!pending(existing.path()));
        Ok(())
    }
    #[test]
    fn background_is_read_only_without_arguments() {
        assert_eq!(action("").unwrap(), "status");
        assert_eq!(action(" install ").unwrap(), "install");
        assert!(action("start extra").is_err());
    }
}
