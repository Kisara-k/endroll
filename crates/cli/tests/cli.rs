//! The built `endroll-cli` driven from outside: one-shot commands and an MCP session over
//! standard input and output. Every child process gets its own temporary `ENDROLL_HOME`, so
//! neither the real time record nor a running recorder is touched.

use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use end_core::settings::Settings;
use end_time::{NewSpan, TimeDb};
use serde_json::{Value, json};

const MIN: i64 = 60_000;
const HOUR: i64 = 60 * MIN;

fn cli(home: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_endroll-cli"));
    command
        .env("ENDROLL_HOME", home)
        .env_remove("ENDROLL_AGENT");
    command
}

struct Outcome {
    code: i32,
    stdout: String,
    stderr: String,
}

impl Outcome {
    /// Standard output as the one JSON value it must be.
    fn json(&self) -> Value {
        serde_json::from_str(&self.stdout)
            .unwrap_or_else(|e| panic!("stdout is not JSON ({e}): {}", self.stdout))
    }
}

fn run(mut command: Command) -> Outcome {
    let output = command.stdin(Stdio::null()).output().unwrap();
    Outcome {
        code: output.status.code().unwrap_or(-1),
        stdout: String::from_utf8(output.stdout).unwrap(),
        stderr: String::from_utf8(output.stderr).unwrap(),
    }
}

/// `endroll-cli call <tool> <arguments>`, expected to succeed.
fn call(home: &Path, tool: &str, arguments: Value) -> Value {
    let mut command = cli(home);
    command.args(["call", tool, &arguments.to_string()]);
    let outcome = run(command);
    assert_eq!(outcome.code, 0, "{tool}: {}", outcome.stderr);
    outcome.json()
}

/// `endroll-cli call <tool> <arguments>`, expected to fail: the message.
fn call_error(home: &Path, tool: &str, arguments: Value) -> String {
    let mut command = cli(home);
    command.args(["call", tool, &arguments.to_string()]);
    let outcome = run(command);
    assert_eq!(outcome.code, 1, "{}", outcome.stdout);
    let message = outcome.json()["error"].as_str().unwrap().to_string();
    assert!(outcome.stderr.contains(&message), "{}", outcome.stderr);
    message
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64
}

#[test]
fn one_shot_calls_round_trip_through_the_time_record() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();

    let project = call(home, "project_create", json!({ "name": "Website" }));
    assert_eq!(project["project"]["name"], "Website");

    let started = call(
        home,
        "timer_start",
        json!({ "project": "website", "description": "Landing page" }),
    );
    assert_eq!(started["timer"]["project"], "Website");
    assert_eq!(started["timer"]["owner"], "user");
    assert_eq!(started["timer"]["created_by"], "agent");
    assert_eq!(started["timer"]["running"], true);
    let id = started["timer"]["id"].as_i64().unwrap();

    // No arguments at all.
    let mut command = cli(home);
    command.args(["call", "status"]);
    let outcome = run(command);
    assert_eq!(outcome.code, 0, "{}", outcome.stderr);
    let status = outcome.json();
    assert_eq!(status["timers"][0]["id"], id);
    // Neither recorder nor viewer runs for this home, and it says so.
    assert_eq!(status["recorder"]["running"], false);
    assert!(status["now"].as_str().unwrap().contains('T'));
    assert!(status["now_ts"].as_i64().unwrap() > 0);

    let stopped = call(home, "timer_stop", json!({}));
    assert_eq!(stopped["stopped"]["id"], id);
    assert_eq!(stopped["stopped"]["running"], false);

    let range = json!({ "from": now_ms() - HOUR, "to": now_ms() + HOUR });
    let listed = call(home, "entries_list", range);
    assert_eq!(listed["count"], 1);
    assert_eq!(listed["entries"][0]["description"], "Landing page");

    // The time record lives in the temporary home.
    assert!(home.join("time.db").is_file());
}

#[test]
fn tags_and_continue_work_one_shot_and_countdowns_need_the_recorder() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let added = call(
        home,
        "entry_add",
        json!({
            "owner": "user",
            "start": now_ms() - 2 * HOUR,
            "end": now_ms() - HOUR,
            "description": "Design",
            "tags": ["deep", "ui"],
        }),
    );
    assert_eq!(added["entry"]["tags"], json!(["deep", "ui"]));
    let id = added["entry"]["id"].as_i64().unwrap();
    let continued = call(home, "entry_continue", json!({ "id": id }));
    assert_eq!(continued["timer"]["description"], "Design");
    assert_eq!(continued["timer"]["tags"], json!(["deep", "ui"]));
    assert_eq!(call(home, "tags_list", json!({}))["count"], 2);
    let report = call(home, "report", json!({ "tag": "UI" }));
    assert_eq!(report["tag"], "UI");

    // The status says that there are no countdowns to see; the countdown tools say why.
    let status = call(home, "status", json!({}));
    assert_eq!(status["countdowns"], Value::Null);
    assert_eq!(status["away"], Value::Null);
    let message = call_error(home, "countdown_list", json!({}));
    assert_eq!(
        message,
        "The Endroll recorder is not running; countdowns need it."
    );
}

#[test]
fn the_agent_name_comes_from_the_option_the_environment_or_the_argument() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let entry = json!({ "owner": "self", "start": now_ms() - HOUR, "end": now_ms() });

    let message = call_error(home, "entry_add", entry.clone());
    assert!(
        message.contains("--agent") && message.contains("ENDROLL_AGENT"),
        "{message}"
    );

    let mut command = cli(home);
    command.args(["--agent", "codex", "call", "entry_add", &entry.to_string()]);
    let by_option = run(command);
    assert_eq!(by_option.code, 0, "{}", by_option.stderr);
    assert_eq!(by_option.json()["entry"]["owner"], "codex");
    assert_eq!(by_option.json()["entry"]["created_by"], "codex");

    let mut command = cli(home);
    command
        .env("ENDROLL_AGENT", "envbot")
        .args(["call", "entry_add", &entry.to_string()]);
    let by_env = run(command);
    assert_eq!(by_env.json()["entry"]["owner"], "envbot");

    let mut with_argument = entry.clone();
    with_argument["agent"] = json!("reviewer");
    let by_argument = call(home, "entry_add", with_argument);
    assert_eq!(by_argument["entry"]["owner"], "reviewer");

    let report = call(
        home,
        "report",
        json!({ "from": now_ms() - 2 * HOUR, "to": now_ms() + HOUR }),
    );
    assert_eq!(report["user"]["total_ms"], 0);
    assert_eq!(report["agents"]["by_project"].as_array().unwrap().len(), 3);
}

#[test]
fn arguments_can_come_from_standard_input() {
    let dir = tempfile::tempdir().unwrap();
    let mut child = cli(dir.path())
        .args(["call", "project_create", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(br#"{"name": "From a pipe"}"#)
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    let result: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(result["project"]["name"], "From a pipe");
}

#[test]
fn failures_print_an_error_object_and_exit_with_one() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let message = call_error(home, "timer_start", json!({ "project": "Nowhere" }));
    assert!(
        message.contains("Nowhere") && message.contains("no projects yet"),
        "{message}"
    );
    let message = call_error(home, "timer_begin", json!({}));
    assert!(message.contains("unknown tool"), "{message}");

    let mut command = cli(home);
    command.args(["call", "status", "{not json"]);
    let outcome = run(command);
    assert_eq!(outcome.code, 1);
    assert!(
        outcome.json()["error"]
            .as_str()
            .unwrap()
            .contains("not valid JSON")
    );
}

#[test]
fn the_registry_and_the_help_are_printed() {
    let dir = tempfile::tempdir().unwrap();
    let mut command = cli(dir.path());
    command.arg("tools");
    let outcome = run(command);
    assert_eq!(outcome.code, 0);
    let listed = outcome.json();
    let tools = listed["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 48);
    for tool in tools {
        assert!(tool["name"].is_string());
        assert!(tool["description"].as_str().unwrap().len() > 40);
        assert_eq!(tool["input_schema"]["type"], "object");
    }

    let mut command = cli(dir.path());
    command.arg("--help");
    let help = run(command);
    assert_eq!(help.code, 0);
    for word in ["mcp", "call <tool>", "tools", "--agent", "ENDROLL_AGENT"] {
        assert!(help.stdout.contains(word), "{word}");
    }

    let mut command = cli(dir.path());
    command.arg("frobnicate");
    let unknown = run(command);
    assert_eq!(unknown.code, 2);
    assert!(unknown.stdout.is_empty());
    assert!(unknown.stderr.contains("unknown command"));
    // Printing the registry or the help opens nothing.
    assert!(!dir.path().join("time.db").exists());
}

#[test]
fn titles_excluded_applications_and_the_archive_stay_private() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let now = now_ms();
    let db = TimeDb::open(&home.join("time.db")).unwrap();
    let span = |start: i64, end: i64, app: &str, name: &str, title: &str| {
        let id = db
            .span_open(&NewSpan {
                start_ts: now + start,
                app: app.into(),
                app_name: name.into(),
                title: title.into(),
                ..Default::default()
            })
            .unwrap();
        db.span_touch(id, now + end).unwrap();
    };
    span(
        -3 * HOUR,
        -2 * HOUR,
        "code.exe",
        "Code",
        "budget-2027.xlsx - Code",
    );
    span(
        -2 * HOUR,
        -HOUR,
        "keepass.exe",
        "KeePass",
        "Vault - KeePass",
    );
    let settings = |titles: bool| {
        Settings {
            archive_dir: r"D:\Hidden\ShotArchive".into(),
            excluded_apps: vec!["keepass.exe".into()],
            agent_window_titles: titles,
            ..Settings::default()
        }
        .save_to(&home.join("settings.json"))
        .unwrap();
    };
    let range = json!({ "from": now - 4 * HOUR, "to": now });
    let with = |extra: Value| {
        let mut args = range.clone();
        for (key, value) in extra.as_object().unwrap() {
            args[key] = value.clone();
        }
        args
    };
    let everything = |home: &Path| -> Vec<Value> {
        vec![
            call(home, "status", json!({})),
            call(home, "activity_timeline", range.clone()),
            call(home, "activity_summary", range.clone()),
            call(
                home,
                "activity_summary",
                with(json!({ "group_by": "window" })),
            ),
            call(
                home,
                "activity_summary",
                with(json!({ "group_by": "project" })),
            ),
            call(home, "suggest_entries", range.clone()),
            call(home, "rules_list", json!({})),
            call(home, "report", range.clone()),
            call(home, "entries_list", range.clone()),
        ]
    };

    // Titles off (the default).
    settings(false);
    let results = everything(home);
    for result in &results {
        let text = result.to_string().to_lowercase();
        for secret in [
            "budget",
            "keepass",
            "vault",
            "shotarchive",
            "hidden",
            ".webp",
            "archive",
        ] {
            assert!(!text.contains(secret), "{secret} in {text}");
        }
    }
    let timeline = &results[1];
    assert_eq!(timeline["titles"], false);
    assert_eq!(timeline["periods"][0]["app"], "code.exe");
    assert!(timeline["periods"][0].get("title").is_none());
    assert_eq!(timeline["periods"][1]["app"], "(excluded)");
    let windows = &results[3];
    assert_eq!(windows["group_by"], "app");
    assert!(windows["note"].is_string());
    let err = call_error(
        home,
        "rule_create",
        json!({ "project": "x", "field": "title", "pattern": "budget" }),
    );
    assert!(err.contains("not shared"), "{err}");

    // Titles on: read at the next call. The excluded application stays unnamed.
    settings(true);
    let results = everything(home);
    for result in &results {
        let text = result.to_string().to_lowercase();
        for secret in [
            "keepass",
            "vault",
            "shotarchive",
            "hidden",
            ".webp",
            "archive",
        ] {
            assert!(!text.contains(secret), "{secret} in {text}");
        }
    }
    assert_eq!(results[1]["periods"][0]["title"], "budget-2027.xlsx - Code");
    assert_eq!(results[3]["group_by"], "window");
    let code = results[3]["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["app"] == "code.exe")
        .unwrap();
    assert_eq!(code["title"], "budget-2027.xlsx - Code");

    // The screenshot archive was never opened or created.
    assert!(!home.join("archive").exists());
}

// ---------------------------------------------------------------------------------------------

/// A raw MCP client: JSON-RPC lines over the child's standard input and output.
struct Session {
    child: Child,
    stdin: Option<ChildStdin>,
    lines: Receiver<String>,
}

impl Session {
    fn start(home: &Path, args: &[&str]) -> Self {
        let mut child = cli(home)
            .args(args)
            .arg("mcp")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let stdout = child.stdout.take().unwrap();
        let (tx, lines) = channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        Self {
            stdin: child.stdin.take(),
            child,
            lines,
        }
    }

    fn send(&mut self, message: Value) {
        let stdin = self.stdin.as_mut().unwrap();
        stdin.write_all(format!("{message}\n").as_bytes()).unwrap();
        stdin.flush().unwrap();
    }

    /// Send a request and return the response with its id. Every line the server writes must be
    /// a JSON-RPC message.
    fn request(&mut self, id: i64, method: &str, params: Value) -> Value {
        self.send(json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let line = self
                .lines
                .recv_timeout(left)
                .unwrap_or_else(|_| panic!("no response to {method}"));
            let message: Value = serde_json::from_str(&line)
                .unwrap_or_else(|e| panic!("not a protocol message ({e}): {line}"));
            assert_eq!(message["jsonrpc"], "2.0", "{line}");
            if message["id"] == id {
                return message;
            }
        }
    }

    fn tool(&mut self, id: i64, name: &str, arguments: Value) -> Value {
        let response = self.request(
            id,
            "tools/call",
            json!({ "name": name, "arguments": arguments }),
        );
        assert!(response.get("error").is_none(), "{response}");
        response["result"].clone()
    }

    /// Close standard input and wait for the server to leave. Returns its exit code.
    fn finish(mut self) -> i32 {
        drop(self.stdin.take());
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                // Whatever was still written must be protocol, too.
                while let Ok(line) = self.lines.recv_timeout(Duration::from_millis(200)) {
                    assert!(serde_json::from_str::<Value>(&line).is_ok(), "{line}");
                }
                return status.code().unwrap_or(-1);
            }
            assert!(Instant::now() < deadline, "the server did not exit");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn initialize(session: &mut Session, client: &str) -> Value {
    let response = session.request(
        1,
        "initialize",
        json!({
            "protocolVersion": "2025-06-18",
            "capabilities": {},
            "clientInfo": { "name": client, "version": "0.0.1" },
        }),
    );
    session.send(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));
    response
}

#[test]
fn an_mcp_session_lists_the_tools_and_runs_them() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = Session::start(dir.path(), &[]);

    let init = initialize(&mut session, "test-client");
    assert!(init.get("error").is_none(), "{init}");
    assert_eq!(init["result"]["serverInfo"]["name"], "endroll-cli");
    assert!(init["result"]["protocolVersion"].is_string());
    assert!(init["result"]["capabilities"]["tools"].is_object());
    assert!(
        init["result"]["instructions"]
            .as_str()
            .unwrap()
            .contains("entry_add")
    );

    let listed = session.request(2, "tools/list", json!({}));
    let tools = listed["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 48);
    let names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    for name in [
        "status",
        "timer_start",
        "timer_stop",
        "entry_add",
        "report",
        "suggest_entries",
        "entry_continue",
        "tags_list",
        "countdown_list",
        "countdown_add",
        "countdown_control",
        "countdown_remove",
        "focus",
        "focus_start",
        "todos",
        "day_review",
    ] {
        assert!(names.contains(&name), "{name}");
    }
    for tool in tools {
        assert_eq!(tool["inputSchema"]["type"], "object", "{tool}");
        assert!(tool["description"].as_str().unwrap().len() > 40);
    }
    let status = tools.iter().find(|t| t["name"] == "status").unwrap();
    assert_eq!(status["annotations"]["readOnlyHint"], true);

    let started = session.tool(3, "timer_start", json!({ "description": "From MCP" }));
    assert_ne!(started["isError"], true, "{started}");
    let timer = &started["structuredContent"]["timer"];
    assert_eq!(timer["owner"], "user");
    assert_eq!(timer["description"], "From MCP");
    // The client's reported name is the creator when no agent name was given.
    assert_eq!(timer["created_by"], "test-client");
    // The text content is the same JSON, for clients that read only text.
    let as_text: Value =
        serde_json::from_str(started["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(as_text, started["structuredContent"]);

    let status = session.tool(4, "status", json!({}));
    let status = &status["structuredContent"];
    assert_eq!(status["timers"].as_array().unwrap().len(), 1);
    assert_eq!(status["timers"][0]["id"], timer["id"]);
    assert_eq!(status["recorder"]["running"], false);
    assert_eq!(status["agent"]["name"], Value::Null);

    let stopped = session.tool(5, "timer_stop", json!({}));
    assert_eq!(stopped["structuredContent"]["stopped"]["id"], timer["id"]);
    assert_eq!(stopped["structuredContent"]["stopped"]["running"], false);

    // A failing tool is a tool error with a readable message, and the server lives on.
    let own = session.tool(6, "timer_start", json!({ "owner": "self" }));
    assert_eq!(own["isError"], true, "{own}");
    assert!(
        own["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("--agent"),
        "{own}"
    );
    let unknown = session.tool(7, "timer_begin", json!({}));
    assert_eq!(unknown["isError"], true);
    let no_arguments = session.request(8, "tools/call", json!({ "name": "projects_list" }));
    assert_eq!(no_arguments["result"]["structuredContent"]["count"], 0);

    assert_eq!(session.finish(), 0);
}

#[test]
fn an_mcp_server_started_with_an_agent_name_owns_its_own_time() {
    let dir = tempfile::tempdir().unwrap();
    let mut session = Session::start(dir.path(), &["--agent", "codex"]);
    initialize(&mut session, "some-client");
    let started = session.tool(2, "timer_start", json!({ "owner": "self" }));
    assert_eq!(started["structuredContent"]["timer"]["owner"], "codex");
    assert_eq!(started["structuredContent"]["timer"]["created_by"], "codex");
    let user = session.tool(3, "timer_start", json!({}));
    assert_eq!(user["structuredContent"]["timer"]["owner"], "user");
    assert_eq!(user["structuredContent"]["timer"]["created_by"], "codex");
    let status = session.tool(4, "status", json!({}));
    assert_eq!(
        status["structuredContent"]["timers"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(status["structuredContent"]["agent"]["name"], "codex");
    assert_eq!(session.finish(), 0);
}
