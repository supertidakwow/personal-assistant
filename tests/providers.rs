use axum::{Json, Router, http::HeaderMap, routing::post};
use serde_json::{Value, json};
use tokio::{net::TcpListener, process::Command};

async fn exercise(api: bool) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let path = if api {
        "/v1/chat/completions"
    } else {
        "/api/chat"
    };
    let app=Router::new().route(path,post(move |headers:HeaderMap,Json(body):Json<Value>|async move{
 assert_eq!(body["model"],"test-model");
 if api{assert_eq!(headers["authorization"],"Bearer fixture");}
 let messages=body["messages"].as_array().unwrap();
 let last=messages.last().unwrap();
 let done=last["role"]=="tool";
 let mut msg=json!({"role":"assistant","content":"OK"});
 if !done{
 assert_eq!(body["tools"].as_array().unwrap().len(),7);
 let args=json!({"time":"14:30","message":"demo"});
 msg=json!({"role":"assistant","content":"","tool_calls":[{"id":"call_1","type":"function","function":{"name":"set_reminder","arguments":if api{Value::String(args.to_string())}else{args}}}]});
 }else{assert!(last.to_string().contains("demo"));}
 Json(if api{json!({"id":"demo","object":"chat.completion","created":1,"model":"test-model","choices":[{"index":0,"message":msg,"finish_reason":if done{"stop"}else{"tool_calls"}}],"usage":{"prompt_tokens":2,"completion_tokens":1,"total_tokens":3}})}else{
 json!({"model":"test-model","created_at":"2026-01-01T00:00:00Z","message":msg,"done":true})
 })
 }));
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let dir = tempfile::tempdir().unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_peron"))
        .current_dir(dir.path())
        .env("PERON_PROVIDER", if api { "api" } else { "ollama" })
        .env(
            "PERON_BASE_URL",
            if api { format!("{base}/v1") } else { base },
        )
        .env("PERON_MODEL", "test-model")
        .env("PERON_API_KEY", "fixture")
        .env("NO_PROXY", "127.0.0.1")
        .arg("test")
        .output()
        .await
        .unwrap();
    server.abort();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(output.stdout, b"OK\n");
    let db = rusqlite::Connection::open(dir.path().join("reminder/peron.sqlite3")).unwrap();
    let stored = db
        .query_row(
            "SELECT substr(due,12),message FROM reminders WHERE delivered IS NULL",
            [],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
        )
        .unwrap();
    assert_eq!(stored, ("14:30".into(), "demo".into()));
}
#[tokio::test]
async fn ollama() {
    exercise(false).await
}
#[tokio::test]
async fn api() {
    exercise(true).await
}
