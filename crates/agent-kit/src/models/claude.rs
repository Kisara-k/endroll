//! Claude through the Claude Code program in `-p` mode, which runs its own tool loop.
//! Flags and event shapes checked on Claude Code 2.1.330 (2026-12-22).
use std::collections::HashSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;
use tokio::sync::watch;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use super::{Error, EventSink, Message, Resolved, Result, Role, RunEvent, Stop, Usage};
use crate::{ToolDef, ToolHost, ToolResult};

const SERVER: &str = "app";
/// The tool Claude Code uses to hand over a `--json-schema` answer.
const FORM_TOOL: &str = "StructuredOutput";

pub(super) struct Request<'a> {
    pub program: Option<PathBuf>,
    pub resolved: &'a Resolved,
    pub system: &'a str,
    pub prompt: String,
    pub schema: Option<&'a Value>,
    pub web_search: bool,
    pub tools: Option<Arc<dyn ToolHost>>,
    pub max_steps: u32,
    pub max_output_tokens: Option<u32>,
    pub cancel: &'a CancellationToken,
    pub deadline: Option<Instant>,
    pub on_event: Option<EventSink>,
}

pub(super) struct Outcome {
    pub text: String,
    pub structured: Option<Value>,
    pub stop: Stop,
    pub steps: u32,
    pub usage: Usage,
}

/// The configured program, or `claude.exe` on `PATH`, or the native installer's place.
pub(super) fn find_program(configured: Option<&Path>) -> Result<PathBuf> {
    if let Some(path) = configured {
        return if path.is_file() {
            Ok(path.to_path_buf())
        } else {
            Err(Error::NotConnected(format!(
                "Claude Code was not found at {}.",
                path.display()
            )))
        };
    }
    let name = if cfg!(windows) {
        "claude.exe"
    } else {
        "claude"
    };
    let on_path = std::env::var_os("PATH")
        .into_iter()
        .flat_map(|p| std::env::split_paths(&p).collect::<Vec<_>>())
        .map(|dir| dir.join(name));
    let installed = std::env::var_os("USERPROFILE")
        .map(|home| PathBuf::from(home).join(".local").join("bin").join(name));
    on_path
        .chain(installed)
        .find(|p| p.is_file())
        .ok_or_else(|| Error::NotConnected("Claude Code is not installed.".into()))
}

/// A command for the program: clean environment, no console window, gone when dropped.
pub(super) fn command(program: &Path) -> Command {
    let mut command = Command::new(program);
    for (name, _) in std::env::vars_os() {
        if dropped_variable(&name.to_string_lossy()) {
            command.env_remove(name);
        }
    }
    for (name, value) in [
        ("CLAUDE_CODE_DISABLE_CLAUDE_MDS", "1"),
        ("CLAUDE_CODE_DISABLE_AUTO_MEMORY", "1"),
        ("CLAUDE_CODE_DISABLE_BUNDLED_SKILLS", "1"),
        ("CLAUDE_CODE_MCP_AUTO_BACKGROUND_MS", "0"),
        ("MAX_MCP_OUTPUT_TOKENS", "1000000"),
    ] {
        command.env(name, value);
    }
    command.kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    command
}

fn dropped_variable(name: &str) -> bool {
    let name = name.to_ascii_uppercase();
    // CLAUDE_CODE_USE_*: another company's cloud instead of the sign-in.
    name == "CLAUDECODE" || name.starts_with("ANTHROPIC_") || name.starts_with("CLAUDE_CODE_USE_")
}

pub(super) struct Args<'a> {
    pub model: &'a str,
    pub effort: Option<&'a str>,
    pub mcp_config: Option<&'a Path>,
    pub web_search: bool,
    pub system_file: &'a Path,
    pub schema: Option<&'a Value>,
}

/// Every argument. The prompt goes to stdin and the system text to a file.
pub(super) fn arguments(args: &Args<'_>) -> Vec<OsString> {
    let mut out: Vec<OsString> = Vec::new();
    let mut push = |items: &[&str]| out.extend(items.iter().map(OsString::from));
    push(&["-p", "--model", args.model]);
    if let Some(effort) = args.effort {
        push(&["--effort", effort]);
    }
    push(&["--setting-sources", "project,local", "--strict-mcp-config"]);
    if let Some(file) = args.mcp_config {
        push(&["--mcp-config", &file.to_string_lossy()]);
    }
    push(&["--tools", if args.web_search { "WebSearch" } else { "" }]);
    push(&["--disable-slash-commands", "--permission-mode", "dontAsk"]);
    let mut allowed = Vec::new();
    if args.mcp_config.is_some() {
        allowed.push(format!("mcp__{SERVER}__*"));
    }
    if args.web_search {
        allowed.push("WebSearch".to_string());
    }
    if !allowed.is_empty() {
        push(&["--allowedTools"]);
        for tool in &allowed {
            push(&[tool]);
        }
    }
    push(&["--system-prompt-file", &args.system_file.to_string_lossy()]);
    push(&["--no-session-persistence", "--output-format", "stream-json"]);
    push(&["--verbose", "--include-partial-messages"]);
    if let Some(schema) = args.schema {
        push(&["--json-schema", &schema.to_string()]);
    }
    out
}

/// Why the session may not go on: it has a tool that was not given to it, or runs on an API key
/// instead of the subscription. The flags should prevent both; a newer Claude Code may not.
fn wrong_session(init: &Value, web_search: bool) -> Option<String> {
    let ours = format!("mcp__{SERVER}__");
    let stray: Vec<&str> = init["tools"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter(|t| !t.starts_with(&ours) && *t != FORM_TOOL && !(web_search && *t == "WebSearch"))
        .collect();
    if !stray.is_empty() {
        return Some(format!(
            "Claude Code offered tools it was not given: {}. Nothing was run.",
            stray.join(", ")
        ));
    }
    match init["apiKeySource"].as_str() {
        None | Some("none" | "oauth") => None,
        Some(source) => Some(format!(
            "Claude Code would use an API key ({source}) instead of your subscription."
        )),
    }
}

/// The text for stdin: the last user message, after any earlier ones as a marked transcript.
pub(super) fn prompt(messages: &[Message]) -> String {
    let (earlier, last) = match messages.split_last() {
        Some((last, earlier)) if last.role == Role::User => (earlier, Some(last)),
        _ => (messages, None),
    };
    let last = last.map_or("Continue.", |m| m.content.as_str());
    if earlier.is_empty() {
        return last.to_string();
    }
    let mut out = String::from(
        "The conversation so far, oldest first. Answer the message that follows it.\n<transcript>\n",
    );
    for message in earlier {
        let role = match message.role {
            Role::User => "user",
            Role::Assistant => "assistant",
        };
        // A message cannot close the block it is in.
        let content = message
            .content
            .replace("</turn", "< /turn")
            .replace("</transcript", "< /transcript");
        out.push_str(&format!("<turn role=\"{role}\">\n{content}\n</turn>\n"));
    }
    out.push_str("</transcript>\n\n");
    out.push_str(last);
    out
}

#[derive(Debug, PartialEq)]
pub(super) enum Signal {
    /// The session is open: its tools and sign-in.
    Init(Value),
    /// A new model turn started.
    Turn,
    Text(String),
    WebQuery(String),
    Result,
}

/// Reads the `stream-json` lines.
#[derive(Default)]
pub(super) struct Stream {
    pub text: String,
    pub structured: Option<Value>,
    pub steps: u32,
    /// `Some` once the result line arrived; the error text when it failed.
    pub result: Option<std::result::Result<(), String>>,
    /// Usage of finished turns, used when the run is stopped before the result.
    usage: Usage,
    turn: Usage,
    total: Option<Usage>,
    seen: HashSet<String>,
    new_turn: bool,
    /// Tools asked for, apart from the fixed form.
    other_tools: bool,
    form_given: bool,
}

fn usage_of(value: &Value) -> Usage {
    let count = |k: &str| value[k].as_u64().unwrap_or(0);
    Usage {
        input_tokens: count("input_tokens")
            + count("cache_creation_input_tokens")
            + count("cache_read_input_tokens"),
        output_tokens: count("output_tokens"),
    }
}

impl Stream {
    pub fn usage(&self) -> Usage {
        self.total.unwrap_or(Usage {
            input_tokens: self.usage.input_tokens + self.turn.input_tokens,
            output_tokens: self.usage.output_tokens + self.turn.output_tokens,
        })
    }

    /// Whether the turn that just started only reports an answer already handed over.
    pub fn closing_form(&self) -> bool {
        self.form_given && !self.other_tools
    }

    pub fn line(&mut self, line: &str) -> Vec<Signal> {
        let Ok(value) = serde_json::from_str::<Value>(line) else {
            return Vec::new();
        };
        // Work of a subagent is not part of this answer.
        if !value["parent_tool_use_id"].is_null() {
            return Vec::new();
        }
        match value["type"].as_str() {
            Some("system") if value["subtype"] == "init" => vec![Signal::Init(value)],
            Some("stream_event") => self.event(&value["event"]),
            Some("assistant") => self.assistant(&value["message"]),
            Some("result") => {
                self.total = value.get("usage").filter(|u| u.is_object()).map(usage_of);
                self.structured = value
                    .get("structured_output")
                    .filter(|v| !v.is_null())
                    .cloned();
                let failed = value["is_error"] == true || value["subtype"] != "success";
                self.result = Some(if failed {
                    Err(value["result"]
                        .as_str()
                        .or_else(|| value["errors"][0].as_str())
                        .or_else(|| value["subtype"].as_str())
                        .unwrap_or("unknown error")
                        .to_string())
                } else {
                    if self.text.is_empty()
                        && self.structured.is_none()
                        && let Some(text) = value["result"].as_str()
                    {
                        self.text = text.to_string();
                    }
                    Ok(())
                });
                vec![Signal::Result]
            }
            _ => Vec::new(),
        }
    }

    fn event(&mut self, event: &Value) -> Vec<Signal> {
        match event["type"].as_str() {
            Some("message_start") => {
                self.usage.input_tokens += self.turn.input_tokens;
                self.usage.output_tokens += self.turn.output_tokens;
                self.turn = usage_of(&event["message"]["usage"]);
                self.steps += 1;
                self.new_turn = true;
                vec![Signal::Turn]
            }
            Some("message_delta") => {
                if let Some(out) = event["usage"]["output_tokens"].as_u64() {
                    self.turn.output_tokens = out;
                }
                Vec::new()
            }
            Some("content_block_delta") if event["delta"]["type"] == "text_delta" => {
                let Some(piece) = event["delta"]["text"].as_str().filter(|t| !t.is_empty()) else {
                    return Vec::new();
                };
                let mut piece = piece.to_string();
                if std::mem::take(&mut self.new_turn) && !self.text.is_empty() {
                    piece.insert_str(0, "\n\n");
                }
                self.text.push_str(&piece);
                vec![Signal::Text(piece)]
            }
            _ => Vec::new(),
        }
    }

    fn assistant(&mut self, message: &Value) -> Vec<Signal> {
        let mut out = Vec::new();
        for block in message["content"].as_array().into_iter().flatten() {
            if block["type"] != "tool_use" && block["type"] != "server_tool_use" {
                continue;
            }
            let id = block["id"].as_str().unwrap_or_default();
            if !self.seen.insert(id.to_string()) {
                continue;
            }
            if block["name"] == FORM_TOOL {
                self.form_given = true;
                continue;
            }
            self.other_tools = true;
            if block["name"] == "WebSearch"
                && let Some(query) = block["input"]["query"].as_str()
            {
                out.push(Signal::WebQuery(query.to_string()));
            }
        }
        out
    }
}

/// The app's tools as Claude reaches them: events, and no new call after a stop.
pub(super) struct Gate {
    inner: Arc<dyn ToolHost>,
    on_event: Option<EventSink>,
    stopped: AtomicBool,
    running: watch::Sender<usize>,
}

struct Running(watch::Sender<usize>);

impl Drop for Running {
    fn drop(&mut self) {
        self.0.send_modify(|n| *n -= 1);
    }
}

impl Gate {
    pub fn new(inner: Arc<dyn ToolHost>, on_event: Option<EventSink>) -> Self {
        Self {
            inner,
            on_event,
            stopped: AtomicBool::new(false),
            running: watch::Sender::new(0),
        }
    }

    /// Refuses further calls and waits for the ones in progress.
    pub async fn close(&self) {
        self.stopped.store(true, Ordering::SeqCst);
        let _ = self.running.subscribe().wait_for(|n| *n == 0).await;
    }
}

#[async_trait::async_trait]
impl ToolHost for Gate {
    fn tools(&self) -> Vec<ToolDef> {
        self.inner.tools()
    }

    async fn call(&self, name: &str, args: Value) -> ToolResult {
        self.running.send_modify(|n| *n += 1);
        let running = Running(self.running.clone());
        if self.stopped.load(Ordering::SeqCst) {
            return ToolResult::error("The request was stopped.");
        }
        let inner = self.inner.clone();
        let on_event = self.on_event.clone();
        let name = name.to_string();
        // Its own task: the call finishes even if the server drops the request.
        tokio::spawn(async move {
            let _running = running;
            if let Some(sink) = &on_event {
                sink(RunEvent::ToolStarted {
                    name: name.clone(),
                    args: args.clone(),
                });
            }
            let result = inner.call(&name, args).await;
            if let Some(sink) = &on_event {
                sink(RunEvent::ToolFinished {
                    name,
                    is_error: result.is_error,
                });
            }
            result
        })
        .await
        .unwrap_or_else(|_| ToolResult::error("The tool failed."))
    }
}

/// Ends the child, and anything it started, when this program ends or this is dropped.
#[cfg(windows)]
struct Job {
    _handle: std::os::windows::io::OwnedHandle,
}

#[cfg(windows)]
impl Job {
    fn holding(child: &tokio::process::Child) -> Option<Job> {
        use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
        use windows_sys::Win32::System::JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
            SetInformationJobObject,
        };
        let process = child.raw_handle()?;
        // SAFETY: the handle is new and owned here; the structure is plain data that lives
        // through the call that reads it; `process` stays open while `child` is borrowed.
        unsafe {
            let raw = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if raw.is_null() {
                return None;
            }
            let job = OwnedHandle::from_raw_handle(raw);
            let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let set = SetInformationJobObject(
                job.as_raw_handle(),
                JobObjectExtendedLimitInformation,
                (&raw const limits).cast(),
                size_of_val(&limits) as u32,
            );
            let assigned = set != 0 && AssignProcessToJobObject(job.as_raw_handle(), process) != 0;
            assigned.then_some(Job { _handle: job })
        }
    }
}

fn failed(what: &str, e: impl std::fmt::Display) -> Error {
    Error::Provider(format!("Could not {what}: {e}"))
}

pub(super) async fn run(req: Request<'_>) -> Result<Outcome> {
    let program = find_program(req.program.as_deref())?;
    // Declared before the child so it is removed after the child is gone.
    let dir = tempfile::tempdir().map_err(|e| failed("create a working folder", e))?;
    let system_file = dir.path().join("system.txt");
    std::fs::write(&system_file, req.system).map_err(|e| failed("write the instructions", e))?;

    let mut server = None;
    let mut gate = None;
    let mut mcp_config = None;
    if let Some(tools) = req.tools.clone() {
        let guarded = Arc::new(Gate::new(tools, req.on_event.clone()));
        let handle = crate::connect::serve_tools(guarded.clone())
            .await
            .map_err(|e| failed("offer the tools to Claude", e))?;
        let file = dir.path().join("mcp.json");
        std::fs::write(&file, handle.mcp_config_json(SERVER))
            .map_err(|e| failed("write the tool settings", e))?;
        server = Some(handle);
        gate = Some(guarded);
        mcp_config = Some(file);
    }

    let mut command = command(&program);
    command
        .args(arguments(&Args {
            model: &req.resolved.model,
            effort: req.resolved.reasoning.as_deref(),
            mcp_config: mcp_config.as_deref(),
            web_search: req.web_search,
            system_file: &system_file,
            schema: req.schema,
        }))
        .current_dir(dir.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(max) = req.max_output_tokens {
        command.env("CLAUDE_CODE_MAX_OUTPUT_TOKENS", max.to_string());
    }
    let mut child = command
        .spawn()
        .map_err(|e| Error::NotConnected(format!("Claude Code could not be started: {e}")))?;
    #[cfg(windows)]
    let _job = Job::holding(&child);

    if let Some(mut stdin) = child.stdin.take() {
        let prompt = req.prompt;
        tokio::spawn(async move {
            // A child that ended early is reported through its output.
            let _ = stdin.write_all(prompt.as_bytes()).await;
            let _ = stdin.shutdown().await;
        });
    }
    let errors = child.stderr.take().map(|mut stderr| {
        tokio::spawn(async move {
            let mut all = Vec::new();
            let mut chunk = [0u8; 4096];
            while let Ok(n @ 1..) = stderr.read(&mut chunk).await {
                all.extend_from_slice(&chunk[..n]);
                let extra = all.len().saturating_sub(2000);
                all.drain(..extra);
            }
            String::from_utf8_lossy(&all).trim().to_string()
        })
    });
    let Some(stdout) = child.stdout.take() else {
        return Err(Error::Provider("Claude Code gave no output.".into()));
    };
    let mut lines = BufReader::new(stdout).split(b'\n');
    let mut stream = Stream::default();
    let emit = |event| {
        if let Some(sink) = &req.on_event {
            sink(event);
        }
    };
    let mut refused = None;
    let stop = 'read: loop {
        let line = tokio::select! {
            biased;
            () = req.cancel.cancelled() => break Stop::Cancelled,
            () = super::agent::at(req.deadline) => break Stop::TimeLimit,
            line = lines.next_segment() => line.map_err(|e| failed("read from Claude Code", e))?,
        };
        let Some(line) = line else { break Stop::Done };
        for signal in stream.line(&String::from_utf8_lossy(&line)) {
            match signal {
                Signal::Init(init) => {
                    refused = wrong_session(&init, req.web_search);
                    if refused.is_some() {
                        break 'read Stop::Cancelled;
                    }
                }
                Signal::Turn if stream.steps > req.max_steps && !stream.closing_form() => {
                    stream.steps = req.max_steps;
                    break 'read Stop::StepLimit;
                }
                Signal::Turn => {}
                Signal::Text(piece) => emit(RunEvent::Text(piece)),
                Signal::WebQuery(query) => emit(RunEvent::WebQuery(query)),
                Signal::Result => break 'read Stop::Done,
            }
        }
    };

    // A tool call in flight finishes before the program is ended.
    if let Some(gate) = &gate {
        gate.close().await;
    }
    if stop == Stop::Done && stream.result.is_some() {
        // The answer is in; give the program a moment to leave by itself.
        let _ = tokio::time::timeout(Duration::from_secs(5), child.wait()).await;
    }
    let _ = child.kill().await;
    if let Some(server) = server {
        server.stop().await;
    }

    if let Some(why) = refused {
        return Err(Error::Provider(why));
    }
    if stop == Stop::Done {
        match &stream.result {
            Some(Ok(())) => {}
            Some(Err(message)) => return Err(claude_error(message)),
            None => {
                let text = match errors {
                    Some(task) => task.await.unwrap_or_default(),
                    None => String::new(),
                };
                return Err(claude_error(if text.is_empty() {
                    "it ended without an answer"
                } else {
                    &text
                }));
            }
        }
    }
    Ok(Outcome {
        steps: stream.steps,
        usage: stream.usage(),
        structured: stream.structured.take(),
        text: std::mem::take(&mut stream.text),
        stop,
    })
}

fn claude_error(message: &str) -> Error {
    let short: String = message.trim().chars().take(400).collect();
    let lower = short.to_lowercase();
    if lower.contains("/login") || lower.contains("not logged in") || lower.contains("authenticat")
    {
        Error::NotConnected("Claude Code is not signed in. Sign in and try again.".into())
    } else {
        Error::Provider(format!("Claude Code reported: {short}"))
    }
}

#[cfg(test)]
#[path = "claude_tests.rs"]
mod tests;
