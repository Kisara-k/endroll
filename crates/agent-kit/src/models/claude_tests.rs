use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};

use super::*;
use crate::models::testing::{Memory, Tools};
use crate::models::{
    AnswerRequest, Limits, Models, RunEvent, RunOutcome, RunRequest, Stop, TaskSpec,
};

fn strings(args: &[OsString]) -> Vec<String> {
    args.iter()
        .map(|a| a.to_string_lossy().into_owned())
        .collect()
}

fn flags<'a>(mcp: Option<&'a Path>, web: bool, schema: Option<&'a Value>) -> Args<'a> {
    Args {
        model: "m",
        effort: schema.map(|_| "low"),
        mcp_config: mcp,
        web_search: web,
        system_file: Path::new("system.txt"),
        schema,
    }
}

#[test]
fn arguments_without_tools() {
    let tail = [
        "--system-prompt-file",
        "system.txt",
        "--no-session-persistence",
        "--output-format",
        "stream-json",
        "--verbose",
        "--include-partial-messages",
    ];
    let head = [
        "-p",
        "--model",
        "m",
        "--setting-sources",
        "project,local",
        "--strict-mcp-config",
        "--tools",
        "",
        "--disable-slash-commands",
        "--permission-mode",
        "dontAsk",
    ];
    assert_eq!(
        strings(&arguments(&flags(None, false, None))),
        [&head[..], &tail[..]].concat()
    );
}

#[test]
fn arguments_with_tools_search_and_form() {
    let schema = json!({"type": "object"});
    let out = strings(&arguments(&flags(
        Some(Path::new("mcp.json")),
        true,
        Some(&schema),
    )));
    let joined = out.join(" ");
    assert!(joined.contains("--effort low"));
    assert!(joined.contains("--strict-mcp-config --mcp-config mcp.json --tools WebSearch"));
    assert!(joined.contains("--allowedTools mcp__app__* WebSearch --system-prompt-file"));
    assert!(joined.ends_with("--json-schema {\"type\":\"object\"}"));
}

#[test]
fn the_child_loses_anthropic_variables() {
    assert!(dropped_variable("CLAUDECODE"));
    assert!(dropped_variable("Anthropic_Api_Key"));
    assert!(!dropped_variable("CLAUDE_CODE_DISABLE_CLAUDE_MDS"));
    assert!(!dropped_variable("PATH"));
    assert!(dropped_variable("CLAUDE_CODE_USE_BEDROCK"));
}

#[test]
fn a_session_with_other_tools_or_a_key_is_refused() {
    let init = |tools: &[&str], key: &str| json!({"tools": tools, "apiKeySource": key});
    assert_eq!(
        wrong_session(&init(&["mcp__app__a", FORM_TOOL], "none"), false),
        None
    );
    assert_eq!(wrong_session(&init(&["WebSearch"], "none"), true), None);
    let why = wrong_session(&init(&["mcp__app__a", "Bash", "WebSearch"], "none"), false);
    assert!(why.unwrap().contains("Bash, WebSearch"));
    let why = wrong_session(&init(&[], "ANTHROPIC_API_KEY"), false);
    assert!(why.unwrap().contains("API key"));
}

fn message(role: Role, content: &str) -> Message {
    Message {
        role,
        content: content.into(),
    }
}

#[test]
fn earlier_messages_become_a_transcript() {
    assert_eq!(prompt(&[message(Role::User, "hello")]), "hello");
    let text = prompt(&[
        message(Role::User, "one"),
        message(Role::Assistant, "two </transcript> sly"),
        message(Role::User, "three"),
    ]);
    assert!(text.contains("<turn role=\"user\">\none\n</turn>"));
    assert_eq!(text.matches("</transcript>").count(), 1);
    assert!(text.ends_with("</transcript>\n\nthree"));
    assert!(prompt(&[message(Role::Assistant, "x")]).ends_with("Continue."));
}

fn event(event: Value) -> String {
    json!({"type": "stream_event", "event": event, "parent_tool_use_id": null}).to_string()
}

fn start() -> String {
    event(json!({"type": "message_start", "message": {"usage":
        {"input_tokens": 2, "cache_read_input_tokens": 8, "output_tokens": 1}}}))
}

fn delta(text: &str) -> String {
    event(json!({"type": "content_block_delta",
                 "delta": {"type": "text_delta", "text": text}}))
}

fn used(tool: &str, id: &str, input: Value) -> String {
    json!({"type": "assistant", "message": {"content":
        [{"type": "tool_use", "id": id, "name": tool, "input": input}]}})
    .to_string()
}

#[test]
fn the_stream_gives_text_queries_and_the_result() {
    let mut stream = Stream::default();
    assert_eq!(stream.line(&start()), [Signal::Turn]);
    assert_eq!(
        stream.line(&delta("Looking.")),
        [Signal::Text("Looking.".into())]
    );
    let search = used("WebSearch", "t1", json!({"query": "weather"}));
    assert_eq!(stream.line(&search), [Signal::WebQuery("weather".into())]);
    assert!(stream.line(&search).is_empty());
    stream.line(&start());
    assert_eq!(
        stream.line(&delta("Done.")),
        [Signal::Text("\n\nDone.".into())]
    );
    assert_eq!(stream.usage().input_tokens, 20);
    assert!(!stream.closing_form());
    let result = json!({"type": "result", "subtype": "success", "is_error": false,
        "result": "Done.", "usage": {"input_tokens": 1, "output_tokens": 9},
        "structured_output": {"a": 1}});
    assert_eq!(stream.line(&result.to_string()), [Signal::Result]);
    assert_eq!(stream.text, "Looking.\n\nDone.");
    assert_eq!(stream.structured, Some(json!({"a": 1})));
    assert_eq!(stream.usage().output_tokens, 9);
    assert_eq!(stream.steps, 2);
}

#[test]
fn a_form_alone_may_close_past_the_step_limit() {
    let mut stream = Stream::default();
    stream.line(&start());
    stream.line(&used(FORM_TOOL, "t1", json!({})));
    assert!(stream.closing_form());
}

#[test]
fn a_failed_result_keeps_its_reason() {
    let mut stream = Stream::default();
    stream.line(
        &json!({"type": "result", "subtype": "error_during_execution",
                        "is_error": true, "errors": ["boom"]})
        .to_string(),
    );
    assert_eq!(stream.result, Some(Err("boom".into())));
    assert_eq!(claude_error("Please run /login").kind(), "not_connected");
}

#[tokio::test]
async fn the_gate_waits_for_calls_and_refuses_later_ones() {
    let tools = Arc::new(Tools {
        delay: Duration::from_millis(200),
        ..Tools::default()
    });
    let events: Arc<Mutex<Vec<RunEvent>>> = Arc::default();
    let sink = events.clone();
    let on_event: EventSink = Arc::new(move |e| sink.lock().unwrap().push(e));
    let gate = Arc::new(Gate::new(tools.clone(), Some(on_event)));
    let caller = gate.clone();
    let call = tokio::spawn(async move { caller.call("add", json!({})).await });
    tokio::time::sleep(Duration::from_millis(50)).await;
    // The request being dropped does not drop the call.
    call.abort();
    gate.close().await;
    assert_eq!(*tools.finished.lock().unwrap(), 1);
    assert!(gate.call("add", json!({})).await.is_error);
    assert_eq!(tools.calls.lock().unwrap().len(), 1);
    assert_eq!(events.lock().unwrap().len(), 2);
}

async fn on_claude(dir: &tempfile::TempDir, program: Option<&Path>, model: &str) -> Models {
    let models = Models::with("test", dir.path().into(), Arc::new(Memory::default())).unwrap();
    models
        .register_tasks(&[TaskSpec {
            id: "test.ask".into(),
            name: "Ask".into(),
            description: String::new(),
            starts_at: "quick".into(),
            needs: vec![],
        }])
        .unwrap();
    let preset = json!({"id": "quick", "name": "Quick", "provider": "claude",
                        "model": model, "reasoning": "low"});
    models.ui("save_preset", preset).await.unwrap();
    if let Some(program) = program {
        let set = json!({"provider": "claude", "program": program});
        models.ui("set_provider", set).await.unwrap();
    }
    models
}

fn ask(text: &str) -> AnswerRequest {
    AnswerRequest {
        system: "You follow instructions exactly.".into(),
        messages: vec![message(Role::User, text)],
        ..AnswerRequest::default()
    }
}

/// A stand-in program: reads stdin, then prints the given lines and optionally waits.
#[cfg(windows)]
fn stand_in(dir: &Path, lines: &[String], wait: bool) -> PathBuf {
    std::fs::write(dir.join("out.jsonl"), format!("{}\n", lines.join("\n"))).unwrap();
    let pause = if wait {
        "@ping -n 30 127.0.0.1 >nul\r\n"
    } else {
        ""
    };
    let script = format!("@more >nul\r\n@type \"%~dp0out.jsonl\"\r\n{pause}");
    let path = dir.join("claude.cmd");
    std::fs::write(&path, script).unwrap();
    path
}

#[cfg(windows)]
#[tokio::test]
async fn a_stand_in_program_answers_and_is_stopped() {
    let dir = tempfile::tempdir().unwrap();
    let result = json!({"type": "result", "subtype": "success", "is_error": false,
                        "result": "Hi", "usage": {"input_tokens": 3, "output_tokens": 1}});
    let program = stand_in(
        dir.path(),
        &[start(), delta("Hi"), result.to_string()],
        false,
    );
    let models = on_claude(&dir, Some(&program), "m").await;
    let answer = models.answer("test.ask", ask("hello")).await.unwrap();
    assert_eq!(answer.text, "Hi");
    assert_eq!(answer.usage.input_tokens, 3);

    stand_in(dir.path(), &[start(), delta("Part")], true);
    let mut request = ask("hello");
    let cancel = request.cancel.clone();
    request.on_text = Some(Arc::new(move |_| cancel.cancel()));
    let began = std::time::Instant::now();
    let err = models.answer("test.ask", request).await.unwrap_err();
    assert_eq!(err.kind(), "cancelled");
    assert!(began.elapsed() < Duration::from_secs(15));
}

// Live checks against the installed, signed-in Claude Code. Run by hand:
// cargo test live_claude -- --ignored --nocapture --test-threads=1

struct NoTools;

#[async_trait::async_trait]
impl ToolHost for NoTools {
    fn tools(&self) -> Vec<ToolDef> {
        Vec::new()
    }
    async fn call(&self, _: &str, _: Value) -> ToolResult {
        ToolResult::error("none")
    }
}

fn searching(limits: Limits, events: Arc<Mutex<Vec<RunEvent>>>) -> RunRequest {
    RunRequest {
        system: "Use web search before answering. Answer in one short sentence.".into(),
        messages: vec![message(
            Role::User,
            "Search the web: what is the latest stable Rust version?",
        )],
        tools: Arc::new(NoTools),
        web_search: true,
        schema: None,
        preset: None,
        limits,
        cancel: CancellationToken::new(),
        on_event: Some(Arc::new(move |e| events.lock().unwrap().push(e))),
    }
}

#[tokio::test]
#[ignore = "calls Claude"]
async fn live_claude_text_system_prompt_and_stdin() {
    let dir = tempfile::tempdir().unwrap();
    let models = on_claude(&dir, None, "haiku").await;
    let pieces: Arc<Mutex<Vec<String>>> = Arc::default();
    let sink = pieces.clone();
    let request = AnswerRequest {
        system: "Begin every reply with the word PLUM.".into(),
        messages: vec![
            message(Role::User, "My number is 41."),
            message(Role::Assistant, "PLUM. Noted."),
            message(
                Role::User,
                "What is my number plus one? Digits only after PLUM.",
            ),
        ],
        on_text: Some(Arc::new(move |t| sink.lock().unwrap().push(t.into()))),
        ..AnswerRequest::default()
    };
    let answer = models.answer("test.ask", request).await.unwrap();
    println!("text {:?}", answer.text);
    println!("pieces {:?}", pieces.lock().unwrap());
    println!("usage {:?} resolved {:?}", answer.usage, answer.resolved);
    assert!(answer.text.contains("PLUM") && answer.text.contains("42"));
}

#[tokio::test]
#[ignore = "calls Claude"]
async fn live_claude_fixed_form() {
    let dir = tempfile::tempdir().unwrap();
    let models = on_claude(&dir, None, "haiku").await;
    let mut request = ask("What is 2 plus 3?");
    request.schema = Some(
        json!({"type": "object", "properties": {"sum": {"type": "integer"}},
                                 "required": ["sum"], "additionalProperties": false}),
    );
    let answer = models.answer("test.ask", request).await.unwrap();
    println!(
        "text {:?} structured {:?} usage {:?}",
        answer.text, answer.structured, answer.usage
    );
    assert_eq!(answer.structured, Some(json!({"sum": 5})));
}

#[tokio::test]
#[ignore = "calls Claude"]
async fn live_claude_event_shapes() {
    let program = find_program(None).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let system = dir.path().join("system.txt");
    std::fs::write(&system, "Use web search once, then give the form.").unwrap();
    let schema = json!({"type": "object", "properties": {"version": {"type": "string"}},
                        "required": ["version"]});
    let mut args = flags(None, true, Some(&schema));
    args.model = "haiku";
    args.system_file = &system;
    let mut child = command(&program)
        .args(arguments(&args))
        .current_dir(dir.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    stdin
        .write_all(b"Search for the latest stable Rust version.")
        .await
        .unwrap();
    drop(stdin);
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let mut stream = Stream::default();
    while let Some(line) = lines.next_line().await.unwrap() {
        let v: Value = serde_json::from_str(&line).unwrap();
        let kind = v["type"].as_str().unwrap_or("");
        match kind {
            "stream_event" => {
                let e = &v["event"];
                if e["type"] != "content_block_delta" {
                    println!(
                        "stream_event {} {} {}",
                        e["type"], e["content_block"]["type"], e["content_block"]["name"]
                    );
                }
            }
            "assistant" | "user" => {
                for b in v["message"]["content"].as_array().into_iter().flatten() {
                    println!("{kind} block {} {}", b["type"], b["name"]);
                }
            }
            "result" => println!(
                "result subtype {} is_error {} num_turns {} usage in {} out {} structured {}",
                v["subtype"],
                v["is_error"],
                v["num_turns"],
                v["usage"]["input_tokens"],
                v["usage"]["output_tokens"],
                v["structured_output"]
            ),
            _ => println!("{kind} {}", v["subtype"]),
        }
        for signal in stream.line(&line) {
            if let Signal::WebQuery(q) = signal {
                println!("web query {q:?}");
            }
        }
    }
    println!("steps counted {}", stream.steps);
    assert!(stream.structured.is_some());
}

#[tokio::test]
#[ignore = "calls Claude"]
async fn live_claude_web_search_and_limits() {
    let dir = tempfile::tempdir().unwrap();
    let models = on_claude(&dir, None, "haiku").await;

    let events: Arc<Mutex<Vec<RunEvent>>> = Arc::default();
    let out = models
        .run("test.ask", searching(Limits::default(), events.clone()))
        .await
        .unwrap();
    let queries: Vec<_> = events
        .lock()
        .unwrap()
        .iter()
        .filter(|e| matches!(e, RunEvent::WebQuery(_)))
        .cloned()
        .collect();
    println!(
        "full: {:?} steps {} usage {:?} text {:?} queries {queries:?}",
        out.stop, out.steps, out.usage, out.text
    );
    assert_eq!(out.stop, Stop::Done);
    assert!(!queries.is_empty());

    let one = Limits {
        max_steps: 1,
        ..Limits::default()
    };
    let out = models
        .run("test.ask", searching(one, Arc::default()))
        .await
        .unwrap();
    println!(
        "max_steps 1: {:?} steps {} usage {:?}",
        out.stop, out.steps, out.usage
    );
    assert_eq!((out.stop, out.steps), (Stop::StepLimit, 1));

    let brief = Limits {
        max_seconds: 1,
        ..Limits::default()
    };
    let out = models
        .run("test.ask", searching(brief, Arc::default()))
        .await
        .unwrap();
    println!("max_seconds 1: {:?} steps {}", out.stop, out.steps);
    assert_eq!(out.stop, Stop::TimeLimit);

    let mut request = ask("Count from 1 to 200, one number per line.");
    let cancel = request.cancel.clone();
    request.on_text = Some(Arc::new(move |_| cancel.cancel()));
    let err = models.answer("test.ask", request).await.unwrap_err();
    println!("cancel on first text: {}", err.kind());
    assert_eq!(err.kind(), "cancelled");

    let mut request = ask("Count from 1 to 200, one number per line.");
    request.limits.max_output_tokens = Some(20);
    match models.answer("test.ask", request).await {
        Ok(a) => println!(
            "max_output_tokens 20: ok, {} chars {:?}",
            a.text.len(),
            a.usage
        ),
        Err(e) => println!("max_output_tokens 20: {} {e}", e.kind()),
    }
}

/// A host whose one tool returns only a picture: a red square.
struct Album;

const RED: &str = "iVBORw0KGgoAAAANSUhEUgAAAEAAAABACAIAAAAlC+aJAAAAT0lEQVR42u3PQQkAAAgEsItw/dMZxQi+hcEKLNO+FgEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQGBywLQTQDx3uY1cQAAAABJRU5ErkJggg==";

#[async_trait::async_trait]
impl ToolHost for Album {
    fn tools(&self) -> Vec<ToolDef> {
        vec![ToolDef {
            name: "look".into(),
            description: "Shows the picture.".into(),
            schema: json!({"type": "object", "properties": {}}),
        }]
    }
    async fn call(&self, _: &str, _: Value) -> ToolResult {
        ToolResult::ok("The picture:").with_images(vec![crate::Image {
            mime_type: "image/png".into(),
            data: RED.into(),
        }])
    }
}

#[tokio::test]
#[ignore = "calls Claude"]
async fn live_claude_sees_a_picture_from_a_tool() {
    let dir = tempfile::tempdir().unwrap();
    let models = on_claude(&dir, None, "haiku").await;
    let request = RunRequest {
        tools: Arc::new(Album),
        web_search: false,
        messages: vec![message(
            Role::User,
            "Look at the picture. Which one color fills it? Answer with the color only.",
        )],
        ..searching(Limits::default(), Arc::default())
    };
    let outcome = models.run("test.ask", request).await.unwrap();
    println!("text {:?}", outcome.text);
    assert!(outcome.text.to_lowercase().contains("red"));
}

/// A host with one tool that returns a word the model cannot know.
struct Vault {
    calls: Arc<Mutex<Vec<(String, Value)>>>,
}

#[async_trait::async_trait]
impl crate::ToolHost for Vault {
    fn tools(&self) -> Vec<crate::ToolDef> {
        vec![crate::ToolDef {
            name: "read_note".into(),
            description: "Returns the text of a note by its title.".into(),
            schema: json!({"type": "object", "properties": {"title": {"type": "string"}},
                           "required": ["title"]}),
        }]
    }
    async fn call(&self, name: &str, args: Value) -> crate::ToolResult {
        self.calls.lock().unwrap().push((name.to_string(), args));
        crate::ToolResult::ok("The secret fruit is quince.")
    }
}

async fn run_with_tools(
    schema: Option<Value>,
) -> (RunOutcome, Vec<(String, Value)>, Vec<RunEvent>) {
    let dir = tempfile::tempdir().unwrap();
    let models = on_claude(&dir, None, "haiku").await;
    let calls: Arc<Mutex<Vec<(String, Value)>>> = Arc::default();
    let events: Arc<Mutex<Vec<RunEvent>>> = Arc::default();
    let sink = events.clone();
    let request = RunRequest {
        system: "Use the tools to answer. Never guess.".into(),
        messages: vec![message(
            Role::User,
            "Read the note titled Fruit and tell me the secret fruit.",
        )],
        tools: Arc::new(Vault {
            calls: calls.clone(),
        }),
        web_search: false,
        schema,
        preset: None,
        limits: Limits::default(),
        cancel: CancellationToken::new(),
        on_event: Some(Arc::new(move |e| sink.lock().unwrap().push(e))),
    };
    let outcome = models.run("test.ask", request).await.unwrap();
    let seen = calls.lock().unwrap().clone();
    let events = events.lock().unwrap().clone();
    (outcome, seen, events)
}

#[tokio::test]
#[ignore = "calls Claude"]
async fn live_claude_run_with_app_tools() {
    let (outcome, calls, events) = run_with_tools(None).await;
    println!(
        "text {:?} stop {:?} steps {}",
        outcome.text, outcome.stop, outcome.steps
    );
    println!("calls {calls:?}");
    let names: Vec<String> = events
        .iter()
        .filter_map(|e| match e {
            RunEvent::ToolStarted { name, .. } => Some(name.clone()),
            _ => None,
        })
        .collect();
    println!("tool events {names:?}");
    assert_eq!(outcome.stop, Stop::Done);
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "read_note");
    assert_eq!(names, ["read_note"]);
    assert!(outcome.text.to_lowercase().contains("quince"));
}

#[tokio::test]
#[ignore = "calls Claude"]
async fn live_claude_run_with_app_tools_and_fixed_form() {
    let schema = json!({"type": "object", "properties": {"fruit": {"type": "string"}},
                        "required": ["fruit"], "additionalProperties": false});
    let (outcome, calls, _) = run_with_tools(Some(schema)).await;
    println!(
        "structured {:?} steps {} calls {}",
        outcome.structured,
        outcome.steps,
        calls.len()
    );
    assert_eq!(calls.len(), 1);
    let fruit = outcome.structured.unwrap()["fruit"]
        .as_str()
        .unwrap()
        .to_lowercase();
    assert!(fruit.contains("quince"));
}
