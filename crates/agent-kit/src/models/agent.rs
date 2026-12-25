//! `answer` and `run` for the three providers, and the rules for stopping them.
use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use super::http::{Http, ModelInfo, TurnRequest};
use super::{
    Answer, AnswerRequest, Error, EventSink, Message, Need, ProviderId, Resolved, Result, Role,
    RunEvent, RunOutcome, RunRequest, Stop, TextSink, Usage, claude, http, ollama, openrouter,
};
use crate::{ToolDef, ToolHost, ToolResult};

const CLAUDE_EFFORTS: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];
const FINAL_FORM: &str = "Give your final answer in the required form.";

/// Everything read from the shared folder and secret store for one call.
pub(super) struct Target {
    pub resolved: Resolved,
    pub needs: Vec<Need>,
    /// The provider's settings in `models.json`.
    pub settings: Value,
    pub key: Option<String>,
    pub openrouter_url: String,
}

enum Backend {
    Claude(Option<std::path::PathBuf>),
    Http(Http),
}

fn backend(target: &Target) -> Result<Backend> {
    Ok(match target.resolved.provider {
        ProviderId::Claude => Backend::Claude(
            target.settings["program"]
                .as_str()
                .filter(|p| !p.is_empty())
                .map(Into::into),
        ),
        ProviderId::Openrouter => {
            let key = target.key.clone().ok_or_else(|| {
                Error::NotConnected("No OpenRouter key is saved. Add one under Models.".into())
            })?;
            Backend::Http(Http::OpenRouter(openrouter::OpenRouter {
                client: http::client(true)?,
                base: target.openrouter_url.clone(),
                key,
            }))
        }
        ProviderId::Ollama => Backend::Http(Http::Ollama(ollama::Ollama {
            client: http::client(false)?,
            base: target.settings["base_url"]
                .as_str()
                .filter(|u| !u.is_empty())
                .unwrap_or(super::store::OLLAMA_URL)
                .to_string(),
        })),
    })
}

/// Refuses what the model says it cannot do, and drops a reasoning level it does not report.
async fn check(backend: &Backend, resolved: &mut Resolved, needs: &[Need]) -> Result<()> {
    match backend {
        Backend::Claude(_) => {
            resolved.reasoning = resolved
                .reasoning
                .take()
                .filter(|r| CLAUDE_EFFORTS.contains(&r.as_str()));
        }
        Backend::Http(http) => {
            if resolved.provider == ProviderId::Ollama && needs.contains(&Need::WebSearch) {
                return Err(Error::Unsuitable(
                    "Web search is not offered with Ollama. Choose another provider.".into(),
                ));
            }
            let wanted = resolved.reasoning.is_some()
                || needs
                    .iter()
                    .any(|n| matches!(n, Need::Tools | Need::Schema));
            let info = if wanted {
                http.model_info(&resolved.model).await
            } else {
                ModelInfo::default()
            };
            for (need, has, what) in [
                (Need::Tools, info.tools, "use tools"),
                (Need::Schema, info.schema, "answer in a fixed form"),
            ] {
                if needs.contains(&need) && has == Some(false) {
                    return Err(Error::Unsuitable(format!(
                        "The model {} cannot {what}. Choose another one.",
                        resolved.model
                    )));
                }
            }
            if let Some(levels) = info.reasoning_levels {
                resolved.reasoning = resolved.reasoning.take().filter(|r| levels.contains(r));
            }
        }
    }
    Ok(())
}

/// Ends `work` early on cancel or at the deadline.
async fn unless_stopped<T>(
    cancel: &CancellationToken,
    deadline: Option<Instant>,
    work: impl Future<Output = T>,
) -> std::result::Result<T, Stop> {
    tokio::select! {
        biased;
        () = cancel.cancelled() => Err(Stop::Cancelled),
        () = at(deadline) => Err(Stop::TimeLimit),
        out = work => Ok(out),
    }
}

pub(super) async fn at(deadline: Option<Instant>) {
    match deadline {
        Some(when) => tokio::time::sleep_until(when).await,
        None => std::future::pending().await,
    }
}

fn deadline(seconds: u64) -> Option<Instant> {
    Instant::now().checked_add(Duration::from_secs(seconds))
}

fn chat_messages(system: &str, messages: &[Message]) -> Vec<Value> {
    let mut out = Vec::new();
    if !system.is_empty() {
        out.push(json!({"role": "system", "content": system}));
    }
    out.extend(messages.iter().map(|m| {
        let role = match m.role {
            Role::User => "user",
            Role::Assistant => "assistant",
        };
        json!({"role": role, "content": m.content})
    }));
    out
}

/// The fixed form from a model's text: bare, in a code fence, or with words around it.
fn structured(text: &str) -> Result<Value> {
    let mut body = text.trim();
    if let Some(inner) = body.strip_prefix("```") {
        let inner = inner.strip_prefix("json").unwrap_or(inner);
        body = inner.strip_suffix("```").unwrap_or(inner).trim();
    }
    if let Ok(value) = serde_json::from_str(body) {
        return Ok(value);
    }
    // Some models put a sentence before or after: take the outermost object.
    let inner = match (text.find('{'), text.rfind('}')) {
        (Some(start), Some(end)) if start < end => &text[start..=end],
        _ => "",
    };
    serde_json::from_str(inner)
        .map_err(|_| Error::Provider("The model did not answer in the required form.".into()))
}

#[cfg(test)]
mod form_tests {
    use super::structured;
    use serde_json::json;

    #[test]
    fn the_form_is_found_bare_fenced_or_inside_words() {
        let want = json!({"a": [1, {"b": "}"}]});
        for text in [
            r#"{"a": [1, {"b": "}"}]}"#,
            "```json\n{\"a\": [1, {\"b\": \"}\"}]}\n```",
            "Here it is:\n```json\n{\"a\": [1, {\"b\": \"}\"}]}\n```\nDone.",
            r#"Sure. {"a": [1, {"b": "}"}]} Hope that helps."#,
        ] {
            assert_eq!(structured(text).unwrap(), want, "{text}");
        }
        assert!(structured("no form here").is_err());
        assert!(structured("} backwards {").is_err());
    }
}

fn add(total: &mut Usage, more: Usage) {
    total.input_tokens += more.input_tokens;
    total.output_tokens += more.output_tokens;
}

pub(super) async fn answer(mut target: Target, req: AnswerRequest) -> Result<Answer> {
    if req.messages.is_empty() {
        return Err(Error::Config("There is no message to answer.".into()));
    }
    let claude = target.resolved.provider == ProviderId::Claude;
    let deadline = deadline(req.limits.max_seconds);
    let work = async {
        let backend = backend(&target)?;
        let needs: &[Need] = if req.schema.is_some() {
            &[Need::Schema]
        } else {
            &[]
        };
        check(&backend, &mut target.resolved, needs).await?;
        match backend {
            Backend::Claude(program) => {
                let out = claude::run(claude::Request {
                    program,
                    resolved: &target.resolved,
                    system: &req.system,
                    prompt: claude::prompt(&req.messages),
                    schema: req.schema.as_ref(),
                    web_search: false,
                    tools: None,
                    // No tools, so there is nothing to limit.
                    max_steps: u32::MAX,
                    max_output_tokens: req.limits.max_output_tokens,
                    cancel: &req.cancel,
                    deadline,
                    on_event: req.on_text.clone().map(text_events),
                })
                .await?;
                match out.stop {
                    Stop::Cancelled => Err(Error::Cancelled),
                    Stop::TimeLimit => Err(Error::Timeout),
                    _ if req.schema.is_some() && out.structured.is_none() => Err(Error::Provider(
                        "The model did not answer in the required form.".into(),
                    )),
                    Stop::Done | Stop::StepLimit => Ok(Answer {
                        text: match (&out.structured, out.text.is_empty()) {
                            (Some(value), true) => value.to_string(),
                            _ => out.text,
                        },
                        structured: out.structured,
                        usage: out.usage,
                        resolved: target.resolved.clone(),
                    }),
                }
            }
            Backend::Http(http) => {
                let messages = chat_messages(&req.system, &req.messages);
                let sink = req.on_text.clone();
                let turn = http
                    .turn(
                        TurnRequest {
                            model: &target.resolved.model,
                            messages: &messages,
                            tools: &[],
                            reasoning: target.resolved.reasoning.as_deref(),
                            schema: req.schema.as_ref(),
                            web_search: false,
                            max_output_tokens: req.limits.max_output_tokens,
                        },
                        &move |text| {
                            if let Some(sink) = &sink {
                                sink(text);
                            }
                        },
                    )
                    .await?;
                Ok(Answer {
                    structured: match req.schema {
                        Some(_) => Some(structured(&turn.text)?),
                        None => None,
                    },
                    text: turn.text,
                    usage: turn.usage,
                    resolved: target.resolved.clone(),
                })
            }
        }
    };
    // Claude ends its own child process on a stop, so it is not dropped from outside.
    if claude {
        return work.await;
    }
    match unless_stopped(&req.cancel, deadline, work).await {
        Ok(out) => out,
        Err(Stop::Cancelled) => Err(Error::Cancelled),
        Err(_) => Err(Error::Timeout),
    }
}

fn text_events(sink: TextSink) -> EventSink {
    Arc::new(move |event| {
        if let RunEvent::Text(text) = event {
            sink(&text);
        }
    })
}

/// The text of a run, kept outside the request futures so a stop does not lose it.
#[derive(Clone)]
struct Transcript {
    text: Arc<Mutex<String>>,
    on_event: Option<EventSink>,
}

impl Transcript {
    fn emit(&self, event: RunEvent) {
        if let Some(sink) = &self.on_event {
            sink(event);
        }
    }

    fn push(&self, piece: &str, new_turn: bool) {
        let gap = {
            let mut text = self.text.lock().unwrap_or_else(PoisonError::into_inner);
            let gap = new_turn && !text.is_empty();
            if gap {
                text.push_str("\n\n");
            }
            text.push_str(piece);
            gap
        };
        if gap {
            self.emit(RunEvent::Text("\n\n".into()));
        }
        self.emit(RunEvent::Text(piece.to_string()));
    }

    fn take(&self) -> String {
        std::mem::take(&mut *self.text.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

/// Runs one tool call in its own task, so it finishes even if the run is dropped.
async fn call_tool(tools: &Arc<dyn ToolHost>, name: &str, args: Value) -> ToolResult {
    let tools = tools.clone();
    let name = name.to_string();
    tokio::spawn(async move { tools.call(&name, args).await })
        .await
        .unwrap_or_else(|_| ToolResult::error("The tool failed."))
}

pub(super) async fn run(mut target: Target, req: RunRequest) -> Result<RunOutcome> {
    if req.messages.is_empty() {
        return Err(Error::Config("There is no message to answer.".into()));
    }
    let deadline = deadline(req.limits.max_seconds);
    let tools = req.tools.tools();
    let mut needs = std::mem::take(&mut target.needs);
    for (wanted, need) in [
        (!tools.is_empty(), Need::Tools),
        (req.schema.is_some(), Need::Schema),
        (req.web_search, Need::WebSearch),
    ] {
        if wanted && !needs.contains(&need) {
            needs.push(need);
        }
    }
    // A task may be able to search without this request asking for it.
    if !req.web_search {
        needs.retain(|n| *n != Need::WebSearch);
    }
    let backend = backend(&target)?;
    let checked = unless_stopped(
        &req.cancel,
        deadline,
        check(&backend, &mut target.resolved, &needs),
    )
    .await;
    match checked {
        Ok(checked) => checked?,
        Err(stop) => {
            return Ok(RunOutcome {
                text: String::new(),
                structured: None,
                stop,
                steps: 0,
                usage: Usage::default(),
                resolved: target.resolved,
            });
        }
    }
    match backend {
        Backend::Claude(program) => {
            run_claude(program, target.resolved, req, tools, deadline).await
        }
        Backend::Http(http) => run_http(http, target.resolved, req, tools, deadline).await,
    }
}

async fn run_http(
    http: Http,
    resolved: Resolved,
    req: RunRequest,
    tools: Vec<ToolDef>,
    deadline: Option<Instant>,
) -> Result<RunOutcome> {
    let log = Transcript {
        text: Arc::default(),
        on_event: req.on_event.clone(),
    };
    let mut messages = chat_messages(&req.system, &req.messages);
    let mut usage = Usage::default();
    let mut steps = 0;
    let mut form = None;
    // A fixed form would keep the model from calling tools, so it is asked for afterwards.
    let direct = req.schema.as_ref().filter(|_| tools.is_empty());
    let halted = || {
        if req.cancel.is_cancelled() {
            Some(Stop::Cancelled)
        } else {
            deadline
                .is_some_and(|d| Instant::now() >= d)
                .then_some(Stop::TimeLimit)
        }
    };
    let stop = 'steps: loop {
        if let Some(stop) = halted() {
            break stop;
        }
        if steps >= req.limits.max_steps {
            break Stop::StepLimit;
        }
        steps += 1;
        let first = AtomicBool::new(true);
        let sink = log.clone();
        let on_text = move |piece: &str| sink.push(piece, first.swap(false, Ordering::Relaxed));
        let request = TurnRequest {
            model: &resolved.model,
            messages: &messages,
            tools: &tools,
            reasoning: resolved.reasoning.as_deref(),
            schema: direct,
            web_search: req.web_search,
            max_output_tokens: req.limits.max_output_tokens,
        };
        let turn = match unless_stopped(&req.cancel, deadline, http.turn(request, &on_text)).await {
            Ok(turn) => turn?,
            Err(stop) => break stop,
        };
        add(&mut usage, turn.usage);
        for query in &turn.web_queries {
            log.emit(RunEvent::WebQuery(query.clone()));
        }
        messages.push(turn.assistant);
        if turn.calls.is_empty() {
            if let Some(schema) = &req.schema {
                if direct.is_some() {
                    form = Some(structured(&turn.text)?);
                } else {
                    messages.push(json!({"role": "user", "content": FINAL_FORM}));
                    steps += 1;
                    let request = TurnRequest {
                        model: &resolved.model,
                        messages: &messages,
                        tools: &[],
                        reasoning: resolved.reasoning.as_deref(),
                        schema: Some(schema),
                        web_search: false,
                        max_output_tokens: req.limits.max_output_tokens,
                    };
                    let silent = |_: &str| {};
                    let last = http.turn(request, &silent);
                    let turn = match unless_stopped(&req.cancel, deadline, last).await {
                        Ok(turn) => turn?,
                        Err(stop) => break stop,
                    };
                    add(&mut usage, turn.usage);
                    form = Some(structured(&turn.text)?);
                }
            }
            break Stop::Done;
        }
        let mut images = Vec::new();
        for call in &turn.calls {
            if let Some(stop) = halted() {
                break 'steps stop;
            }
            let result = match &call.args {
                Ok(args) => {
                    log.emit(RunEvent::ToolStarted {
                        name: call.name.clone(),
                        args: args.clone(),
                    });
                    let result = call_tool(&req.tools, &call.name, args.clone()).await;
                    log.emit(RunEvent::ToolFinished {
                        name: call.name.clone(),
                        is_error: result.is_error,
                    });
                    result
                }
                Err(_) => ToolResult::error("The arguments were not a JSON object."),
            };
            messages.push(http.tool_message(call, &result));
            images.extend(result.images);
        }
        if !images.is_empty() {
            messages.push(http.image_message(&images));
        }
    };
    Ok(RunOutcome {
        text: log.take(),
        structured: form,
        stop,
        steps,
        usage,
        resolved,
    })
}

async fn run_claude(
    program: Option<std::path::PathBuf>,
    resolved: Resolved,
    req: RunRequest,
    tools: Vec<ToolDef>,
    deadline: Option<Instant>,
) -> Result<RunOutcome> {
    let request = claude::Request {
        program: program.clone(),
        resolved: &resolved,
        system: &req.system,
        prompt: claude::prompt(&req.messages),
        schema: req.schema.as_ref(),
        web_search: req.web_search,
        tools: (!tools.is_empty()).then(|| req.tools.clone()),
        max_steps: req.limits.max_steps,
        max_output_tokens: req.limits.max_output_tokens,
        cancel: &req.cancel,
        deadline,
        on_event: req.on_event.clone(),
    };
    let mut out = claude::run(request).await?;
    // If the program gave no fixed form alongside its tools, ask once more for it alone.
    if let Some(schema) = &req.schema
        && out.stop == Stop::Done
        && out.structured.is_none()
    {
        let mut messages = req.messages.clone();
        messages.push(Message {
            role: Role::Assistant,
            content: out.text.clone(),
        });
        messages.push(Message {
            role: Role::User,
            content: FINAL_FORM.into(),
        });
        let last = claude::run(claude::Request {
            program,
            resolved: &resolved,
            system: &req.system,
            prompt: claude::prompt(&messages),
            schema: Some(schema),
            web_search: false,
            tools: None,
            max_steps: u32::MAX,
            max_output_tokens: req.limits.max_output_tokens,
            cancel: &req.cancel,
            deadline,
            on_event: None,
        })
        .await?;
        add(&mut out.usage, last.usage);
        out.steps += last.steps;
        out.stop = last.stop;
        out.structured = last.structured;
        if out.stop == Stop::Done && out.structured.is_none() {
            return Err(Error::Provider(
                "The model did not answer in the required form.".into(),
            ));
        }
    }
    Ok(RunOutcome {
        text: out.text,
        structured: out.structured,
        stop: out.stop,
        steps: out.steps,
        usage: out.usage,
        resolved,
    })
}
