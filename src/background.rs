use crate::status::{Level, Reply, colors_enabled};
use anyhow::{Context, Result, bail, ensure};
use std::{
    fs,
    io::{self, BufRead, IsTerminal, Write},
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

fn choose(dir: &Path, mut input: impl BufRead, mut output: impl Write) -> Result<bool> {
    if dir.join("background-setup.done").try_exists()? {
        return Ok(false);
    }
    if dir.join("peron-worker.exe").try_exists()? {
        remember(dir)?;
        return Ok(false);
    }
    writeln!(
        output,
        "Peron · Pengaturan pengingat\nPengingat bisa tetap muncul saat terminal ditutup. Layanan otomatis mulai saat login Windows.\nPilihan ini bisa diubah nanti lewat /background."
    )?;
    loop {
        write!(output, "Pasang layanan pengingat di latar? [y/N] ")?;
        output.flush()?;
        let mut answer = String::new();
        if input.read_line(&mut answer)? == 0 {
            return Ok(false);
        }
        match answer.trim().to_ascii_lowercase().as_str() {
            "y" | "ya" | "yes" => return Ok(true),
            "" | "n" | "no" | "tidak" => {
                remember(dir)?;
                return Ok(false);
            }
            _ => writeln!(
                output,
                "{}",
                Level::Warning.format("Ketik y atau n.", colors_enabled())
            )?,
        }
    }
}

pub async fn setup() -> Result<Option<Reply>> {
    if !cfg!(windows) || !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        return Ok(None);
    }
    if !choose(&folder()?, io::stdin().lock(), io::stdout().lock())? {
        return Ok(None);
    }
    Reply::new(
        Level::Info,
        "Memasang layanan Peron. Kompilasi pertama bisa memakan beberapa menit.",
    )
    .print();
    Ok(Some(command("install").await?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_skips_and_never_prompts_twice() -> Result<()> {
        let dir = tempfile::tempdir()?;
        assert!(!choose(dir.path(), &b"\n"[..], io::sink())?);
        let mut out = Vec::new();
        assert!(!choose(dir.path(), &b"y\n"[..], &mut out)?);
        assert!(out.is_empty());
        Ok(())
    }

    #[test]
    fn only_explicit_yes_installs_and_failed_install_can_retry() -> Result<()> {
        let dir = tempfile::tempdir()?;
        assert!(!choose(dir.path(), io::empty(), io::sink())?);
        assert!(choose(dir.path(), &b"?\nYa\n"[..], io::sink())?);
        assert!(choose(dir.path(), &b"Y\n"[..], io::sink())?);
        remember(dir.path())?;
        assert!(!choose(dir.path(), &b"y\n"[..], io::sink())?);
        Ok(())
    }

    #[test]
    fn existing_worker_skips_setup() -> Result<()> {
        let dir = tempfile::tempdir()?;
        fs::write(dir.path().join("peron-worker.exe"), [])?;
        assert!(!choose(dir.path(), &b"y\n"[..], io::sink())?);
        Ok(())
    }

    #[test]
    fn background_is_read_only_without_arguments() {
        assert_eq!(action("").unwrap(), "status");
        assert_eq!(action(" install ").unwrap(), "install");
        assert!(action("start extra").is_err());
    }
}
