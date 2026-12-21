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
