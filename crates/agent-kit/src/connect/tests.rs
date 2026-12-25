use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use connect_reqwest as reqwest;
use serde_json::json;

use super::*;

#[derive(Default)]
struct Host {
    started: AtomicUsize,
    finished: AtomicUsize,
}

#[async_trait::async_trait]
impl ToolHost for Host {
    fn tools(&self) -> Vec<ToolDef> {
        ["echo", "fail", "big", "slow"]
            .into_iter()
            .map(|name| ToolDef {
                name: name.into(),
                description: format!("The {name} tool."),
                schema: json!({ "type": "object", "properties": { "text": { "type": "string" } } }),
            })
            .collect()
    }
    async fn call(&self, name: &str, args: Value) -> ToolResult {
        self.started.fetch_add(1, Ordering::SeqCst);
        let result = match name {
            "echo" => ToolResult::ok(args["text"].as_str().unwrap_or("")),
            "caller" => ToolResult::ok(caller().as_str()),
            "picture" => ToolResult::ok("one").with_images(vec![crate::Image {
                mime_type: "image/png".into(),
                data: "iVBORw0KGgo=".into(),
            }]),
            "big" => ToolResult::ok("x".repeat(1024 * 1024)),
            "huge" => ToolResult::ok("x".repeat(17 * 1024 * 1024)),
            "slow" => {
                tokio::time::sleep(Duration::from_secs(2)).await;
                ToolResult::ok("slept")
            }
            _ => ToolResult::error("no luck"),
        };
        self.finished.fetch_add(1, Ordering::SeqCst);
        result
    }
}

async fn served() -> (tempfile::TempDir, Apps, Arc<Host>, ServerHandle) {
    let dir = tempfile::tempdir().unwrap();
    let apps = Apps::at(dir.path().into());
    let host = Arc::new(Host::default());
    let server = apps
        .serve("test.dev", "Test", "1.0.0", host.clone())
        .await
        .unwrap();
    (dir, apps, host, server)
}

async fn connected(apps: &Apps) -> AppClient {
    let r = apps.find("test.dev").unwrap().unwrap();
    AppClient::connect(&r, "Test agent").await.unwrap()
}

#[tokio::test]
async fn round_trip_with_tool_error_and_large_result() {
    let (_dir, apps, host, server) = served().await;
    let r = apps.find("test.dev").unwrap().unwrap();
    assert_eq!(r.title, "Test");
    assert_eq!(r.version, "1.0.0");
    assert_eq!(r.exe, std::env::current_exe().unwrap());
    assert_eq!(r.pid, Some(std::process::id()));
    assert_eq!(r.port, Some(server.port()));
    assert_eq!(r.token.as_deref(), Some(server.token()));
    assert_eq!(server.token().len(), 64);
    assert!(apps.is_running(&r).await);

    let client = AppClient::connect(&r, "Test agent").await.unwrap();
    assert_eq!(client.tools().await.unwrap(), host.tools());
    let echoed = client.call("echo", json!({ "text": "hi" })).await.unwrap();
    assert_eq!(echoed, ToolResult::ok("hi"));
    let named = client.call("caller", json!({})).await.unwrap();
    assert_eq!(named.content, "Test agent");
    let nameless = AppClient::connect(&r, "").await.unwrap();
    let unnamed = nameless.call("caller", json!({})).await.unwrap();
    assert_eq!(unnamed.content, "");
    let failed = client.call("fail", Value::Null).await.unwrap();
    assert_eq!(failed, ToolResult::error("no luck"));
    let picture = client.call("picture", json!({})).await.unwrap();
    assert_eq!(picture.content, "one");
    assert_eq!(picture.images[0].mime_type, "image/png");
    assert_eq!(picture.images[0].data, "iVBORw0KGgo=");
    let big = client.call("big", json!({})).await.unwrap();
    assert_eq!(big.content.len(), 1024 * 1024);
    let too_big = json!({ "text": "x".repeat(4 * 1024 * 1024) });
    assert_eq!(
        client.call("echo", too_big).await.unwrap_err().kind(),
        "protocol"
    );

    let huge = client.call("huge", json!({})).await.unwrap_err();
    assert_eq!(huge.kind(), "protocol", "{huge}");
    client.call("echo", json!({})).await.unwrap();

    server.stop().await;
    let cleared = apps.find("test.dev").unwrap().unwrap();
    assert_eq!(
        (
            cleared.pid,
            cleared.port,
            &cleared.token,
            &cleared.started_at
        ),
        (None, None, &None, &None)
    );
    assert_eq!(cleared.exe, r.exe);
    assert!(!apps.is_running(&r).await);
    let lost = client.call("echo", json!({})).await.unwrap_err();
    assert_eq!(lost.kind(), "disconnected");
}

#[tokio::test]
async fn missing_or_wrong_token_is_refused() {
    let (_dir, apps, host, server) = served().await;
    let url = format!("http://127.0.0.1:{}/mcp", server.port());
    let body = r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"echo"}}"#;
    for auth in [None, Some("Bearer wrong".to_string())] {
        let mut request = client::http()
            .unwrap()
            .post(&url)
            .header("content-type", "application/json")
            .header("accept", "application/json, text/event-stream")
            .body(body);
        if let Some(auth) = auth {
            request = request.header("authorization", auth);
        }
        let response = request.send().await.unwrap();
        assert_eq!(response.status(), reqwest::StatusCode::UNAUTHORIZED);
    }
    assert_eq!(host.started.load(Ordering::SeqCst), 0);

    let mut r = apps.find("test.dev").unwrap().unwrap();
    r.token = Some("0".repeat(64));
    let error = AppClient::connect(&r, "Test agent").await.err().unwrap();
    assert_eq!(error.kind(), "unauthorized");
    server.stop().await;
}

#[tokio::test]
async fn a_slow_call_does_not_delay_another() {
    let (_dir, apps, host, server) = served().await;
    let one = connected(&apps).await;
    let two = connected(&apps).await;
    let start = Instant::now();
    let (slow, fast) = tokio::join!(one.call("slow", json!({})), async {
        while host.started.load(Ordering::SeqCst) == 0 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        one.call("echo", json!({ "text": "a" })).await.unwrap();
        two.call("echo", json!({ "text": "b" })).await.unwrap();
        start.elapsed()
    });
    assert_eq!(slow.unwrap().content, "slept");
    assert!(
        fast < Duration::from_millis(1500),
        "fast calls took {fast:?}"
    );
    assert!(start.elapsed() >= Duration::from_secs(2));
    server.stop().await;
}

#[tokio::test]
async fn a_call_finishes_when_the_client_goes_away() {
    let (_dir, apps, host, server) = served().await;
    let client = connected(&apps).await;
    // The timeout drops the call, then the client.
    let cut =
        tokio::time::timeout(Duration::from_millis(500), client.call("slow", json!({}))).await;
    assert!(cut.is_err());
    drop(client);
    assert_eq!(host.started.load(Ordering::SeqCst), 1);
    assert_eq!(host.finished.load(Ordering::SeqCst), 0);
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert_eq!(host.finished.load(Ordering::SeqCst), 1);
    server.stop().await;
}

#[tokio::test]
async fn stopping_the_server_during_a_call_reports_disconnected() {
    let (_dir, apps, host, server) = served().await;
    let client = connected(&apps).await;
    let (result, ()) = tokio::join!(client.call("slow", json!({})), async {
        while host.started.load(Ordering::SeqCst) == 0 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        server.stop().await;
    });
    assert_eq!(result.unwrap_err().kind(), "disconnected");
    // The tool is not cut off with it.
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert_eq!(host.finished.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn stale_registrations_read_as_not_running() {
    let (dir, apps, _host, first) = served().await;
    let old = apps.find("test.dev").unwrap().unwrap();

    // A crash: a dead pid and a port nothing listens on.
    let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let mut crashed = old.clone();
    crashed.pid = Some(u32::MAX);
    crashed.port = Some(free.local_addr().unwrap().port());
    drop(free);
    assert!(!apps.is_running(&crashed).await);

    // Another server took the port.
    let other = serve_tools(Arc::new(Host::default())).await.unwrap();
    let mut taken = old.clone();
    taken.port = Some(other.port());
    assert!(!apps.is_running(&taken).await);

    // A second instance registers; stopping the first leaves its file alone.
    let second = apps
        .serve("test.dev", "Test", "1.0.0", Arc::new(Host::default()))
        .await
        .unwrap();
    let new = apps.find("test.dev").unwrap().unwrap();
    assert_ne!(new.token, old.token);
    assert_ne!(new.started_at, old.started_at);
    let mut outdated = old.clone();
    outdated.port = new.port;
    assert!(!apps.is_running(&outdated).await);
    first.stop().await;
    assert_eq!(apps.find("test.dev").unwrap().unwrap(), new);
    assert!(apps.is_running(&new).await);

    let path = dir.path().join("apps").join("test.dev.json");
    std::fs::write(&path, "not json").unwrap();
    assert_eq!(apps.find("test.dev").unwrap_err().kind(), "protocol");
    second.stop().await;
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "not json");
    other.stop().await;
}

const HELPER_DIR: &str = "AGENT_KIT_CONNECT_HELPER_DIR";

/// Not a test: the second program that `ensure_running_starts_the_app` launches.
#[tokio::test]
#[ignore]
async fn helper_app() {
    let Some(dir) = std::env::var_os(HELPER_DIR).map(PathBuf::from) else {
        return;
    };
    let server = Apps::at(dir.clone())
        .serve("helper", "Helper", "1.0.0", Arc::new(Host::default()))
        .await
        .unwrap();
    let end = Instant::now() + Duration::from_secs(30);
    while !dir.join("quit").exists() && Instant::now() < end {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    server.stop().await;
}

/// The test harness rejects `--background`, so the way of starting is passed in here.
/// The real one is covered by `ensure_running_times_out_when_nothing_registers`.
#[tokio::test]
async fn ensure_running_starts_the_app() {
    let dir = tempfile::tempdir().unwrap();
    let apps = Apps::at(dir.path().into());
    let wait = Duration::from_secs(20);
    let unknown = apps.ensure_running("helper", None, wait).await;
    assert_eq!(unknown.unwrap_err().kind(), "not_found");

    let mut child = None;
    let exe = std::env::current_exe().unwrap();
    let r = apps
        .ensure_running_with("helper", Some(&exe), wait, |exe| {
            child = Some(
                std::process::Command::new(exe)
                    .args(["--exact", "connect::tests::helper_app", "--ignored"])
                    .env(HELPER_DIR, dir.path())
                    .stdout(std::process::Stdio::null())
                    .spawn()?,
            );
            Ok(())
        })
        .await
        .unwrap();
    assert_ne!(r.pid, Some(std::process::id()));
    assert!(apps.is_running(&r).await);
    // Already running: returned without starting anything.
    let again = apps.ensure_running("helper", None, wait).await.unwrap();
    assert_eq!(again, r);

    std::fs::write(dir.path().join("quit"), "").unwrap();
    assert!(child.unwrap().wait().unwrap().success());
    assert_eq!(apps.find("helper").unwrap().unwrap().port, None);
}

#[cfg(windows)]
#[tokio::test]
async fn ensure_running_times_out_when_nothing_registers() {
    let dir = tempfile::tempdir().unwrap();
    let apps = Apps::at(dir.path().into());
    let script = dir.path().join("silent.cmd");
    std::fs::write(&script, "@echo %1> \"%~dp0started\"\r\n").unwrap();
    let start = Instant::now();
    let result = apps
        .ensure_running("silent", Some(&script), Duration::from_secs(3))
        .await;
    assert_eq!(result.unwrap_err().kind(), "start_timeout");
    assert!(start.elapsed() >= Duration::from_secs(3));
    let argument = std::fs::read_to_string(dir.path().join("started")).unwrap();
    assert_eq!(argument.trim(), "--background");

    let missing = dir.path().join("missing.exe");
    let result = apps
        .ensure_running("silent", Some(&missing), Duration::from_secs(1))
        .await;
    assert_eq!(result.unwrap_err().kind(), "not_found");
}

#[tokio::test]
async fn serve_tools_is_unregistered_and_its_config_matches() {
    let host = Arc::new(Host::default());
    let server = serve_tools(host).await.unwrap();
    let config: Value = serde_json::from_str(&server.mcp_config_json("app")).unwrap();
    let url = format!("http://127.0.0.1:{}/mcp", server.port());
    assert_eq!(
        config,
        json!({ "mcpServers": { "app": { "type": "http", "url": url,
            "headers": { "Authorization": format!("Bearer {}", server.token()) } } } })
    );
    assert!(server.registered.is_none());
    let health = client::health(server.port()).await.unwrap();
    assert_eq!(health.name, "");
    assert!(!health.started_at.is_empty());
    server.stop().await;
}

/// There is no session that could expire: the server issues none, so an idle client
/// (or one whose server forgot everything) simply calls again, and nothing is resent.
#[tokio::test]
async fn an_idle_client_still_works_because_there_is_no_session() {
    let (_dir, apps, host, server) = served().await;
    let response = client::http()
        .unwrap()
        .post(format!("http://127.0.0.1:{}/mcp", server.port()))
        .header("authorization", format!("Bearer {}", server.token()))
        .header("content-type", "application/json")
        .header("accept", "application/json, text/event-stream")
        .body(
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"t","version":"1"}}}"#,
        )
        .send()
        .await
        .unwrap();
    assert!(response.status().is_success());
    assert!(response.headers().get("mcp-session-id").is_none());

    let client = connected(&apps).await;
    client.call("echo", json!({})).await.unwrap();
    client.call("echo", json!({})).await.unwrap();
    assert_eq!(host.started.load(Ordering::SeqCst), 2);
    server.stop().await;
}

/// Manual check against the installed Claude Code. Makes a model call on the user's
/// account, so it runs only when asked:
/// `AGENT_KIT_CLAUDE_CHECK=1 cargo test claude_code -- --ignored --nocapture`
#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn claude_code_uses_the_mcp_config() {
    if std::env::var_os("AGENT_KIT_CLAUDE_CHECK").is_none() {
        return;
    }
    let host = Arc::new(Host::default());
    let server = serve_tools(host.clone()).await.unwrap();
    let config_dir = tempfile::tempdir().unwrap();
    let config = config_dir.path().join("mcp.json");
    std::fs::write(&config, server.mcp_config_json("app")).unwrap();
    let cwd = tempfile::tempdir().unwrap();

    let mut command = std::process::Command::new("claude");
    command
        .args(["-p", "--model", "haiku", "--effort", "low"])
        .args(["--setting-sources", "project,local", "--strict-mcp-config"])
        .arg("--mcp-config")
        .arg(&config)
        .args(["--tools", "", "--disable-slash-commands"])
        .args([
            "--permission-mode",
            "dontAsk",
            "--allowedTools",
            "mcp__app__*",
        ])
        .args(["--no-session-persistence", "--output-format", "json"])
        .current_dir(cwd.path())
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    for (key, _) in std::env::vars_os() {
        let name = key.to_string_lossy().to_uppercase();
        if name == "CLAUDECODE" || name.starts_with("ANTHROPIC_") {
            command.env_remove(&key);
        }
    }
    let mut child = command.spawn().unwrap();
    std::io::Write::write_all(
        &mut child.stdin.take().unwrap(),
        b"Call the echo tool with text \"pineapple\" and reply with exactly what it returned.",
    )
    .unwrap();
    let output = tokio::task::spawn_blocking(move || child.wait_with_output())
        .await
        .unwrap()
        .unwrap();
    let text = String::from_utf8_lossy(&output.stdout).replace(server.token(), "<token>");
    let report: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    println!("exit: {}", output.status);
    println!(
        "tool calls seen by the host: {}",
        host.started.load(Ordering::SeqCst)
    );
    for field in [
        "subtype",
        "is_error",
        "num_turns",
        "result",
        "permission_denials",
    ] {
        println!("{field}: {}", report[field]);
    }
    if report.is_null() {
        println!("stdout: {text}");
        let errors = String::from_utf8_lossy(&output.stderr).replace(server.token(), "<token>");
        println!("stderr: {errors}");
    }
    server.stop().await;
    assert!(host.started.load(Ordering::SeqCst) > 0);
    assert_eq!(report["is_error"], false);
}
