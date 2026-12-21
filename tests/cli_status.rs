use std::process::Command;

#[test]
fn redirected_commands_keep_json_and_plain_errors() {
    let dir = tempfile::tempdir().unwrap();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_peron"))
            .current_dir(dir.path())
            .env("PERON_PROVIDER", "ollama")
            .args(args)
            .output()
            .unwrap()
    };
    for args in [
        &["/remind", "09:30", "Rapat"][..],
        &["/list"],
        &["/delete", "09:30"],
    ] {
        let out = run(args);
        assert!(out.status.success());
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&out.stdout).unwrap(),
            serde_json::json!([{"time":"09:30","message":"Rapat"}])
        );
    }
    let err = run(&["/remind", "25:30", "Rapat"]);
    assert!(!err.status.success());
    assert!(err.stdout.is_empty());
    let message = String::from_utf8(err.stderr).unwrap();
    assert!(message.contains("ERROR") && message.contains("HH:MM"));
    assert!(!message.contains('\x1b'));
}

#[test]
fn local_commands_ignore_invalid_ai_settings() {
    let dir = tempfile::tempdir().unwrap();
    let run = |cmd: &str| {
        Command::new(env!("CARGO_BIN_EXE_peron"))
            .current_dir(dir.path())
            .env("PERON_PROVIDER", "broken")
            .env("PERON_BASE_URL", "not a url")
            .arg(cmd)
            .output()
            .unwrap()
    };
    for cmd in [
        "/help",
        "/profile",
        "/remind 08:00 sarapan",
        "/list",
        "/delete 08:00",
    ] {
        let result = run(cmd);
        assert!(result.status.success(), "{cmd} {:?}", result.stderr);
    }
    let missing = run("/transcribe missing.flac");
    assert!(!missing.status.success());
    assert!(!String::from_utf8_lossy(&missing.stderr).contains("PERON_PROVIDER"));
    assert!(String::from_utf8_lossy(&run("/doctor").stdout).contains("Konfigurasi"));
    assert!(String::from_utf8_lossy(&run("halo").stderr).contains("PERON_PROVIDER"));
}
