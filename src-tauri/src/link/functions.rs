//! The nine functions. Nothing here calls a model: what needs one becomes a request to Endroll's
//! Assistant, and what a connected agent sends is only the text of such a request or the argument of one
//! of the direct operations.

use std::time::Duration;

use agent_kit::connect::caller;
use agent_kit::connect::protocol::{
    self, ActionArgs, HistoryArgs, OpenArgs, ProgressArgs, ReadArgs, RequestArgs, SettingsArgs,
    WorkflowArgs,
};
use agent_kit::{ToolDef, ToolHost, ToolResult};
use async_trait::async_trait;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::time::Instant;

use super::{OPEN_VIEW, OpenTarget, Pending, ShowWindow, actions, lock, read, settings};
use crate::engine::Engine;
use crate::requests::{NewRequest, Options, QuestionKind, RequestView, Requester, State};

const MAX_WAIT_MS: u64 = 25_000;
const POLL: Duration = Duration::from_millis(100);
const PROGRESS_LINES: usize = 10;

const ABOUT: &str = "Endroll: the owner's time tracker, countdown timers and record of what was on \
the screen, with focus sessions, planned sessions, block lists, to-dos and time goals. open with \
what \"focus\" shows the Focus view. What is listed here is read or done directly. Sorting the unmatched activity of \
some days into projects is the workflow sort_activity, which has its own review and leaves alone \
what the owner undid. Everything else the owner could ask (fix or fill in a timesheet, answer a \
question about their time) is handed to Endroll's own AI with request. Changes made either way are \
in the history and can be undone. \
Deleting a screenshot, deleting more than five entries, projects, tags, rules or assignments at \
once, and lowering how long things are kept wait for the owner's yes in Endroll's window: the \
call then returns state needs_approval with a request_id to follow with progress. The privacy \
switches (excluded applications, window titles for agents and for Endroll's AI) and your own \
access are changed by the owner only.";

/// A refusal, as the connection words it.
#[derive(Debug)]
pub(super) struct Fail {
    pub kind: &'static str,
    pub message: String,
}

impl Fail {
    pub fn new(kind: &'static str, message: impl Into<String>) -> Fail {
        Fail {
            kind,
            message: message.into(),
        }
    }

    pub fn invalid(message: impl Into<String>) -> Fail {
        Fail::new("invalid", message)
    }

    pub fn not_found(message: impl Into<String>) -> Fail {
        Fail::new("not_found", message)
    }
}

/// The engine reports sentences; the two kinds a caller can act on are told apart.
impl From<String> for Fail {
    fn from(message: String) -> Fail {
        let kind = if message.ends_with("no longer exists.") {
            "not_found"
        } else if message.starts_with("That request is still working") {
            "busy"
        } else {
            "invalid"
        };
        Fail { kind, message }
    }
}

pub(super) type Outcome<T = Value> = Result<T, Fail>;

pub(super) fn parse<T: DeserializeOwned>(args: Value) -> Outcome<T> {
    serde_json::from_value(args).map_err(|e| Fail::invalid(format!("Wrong arguments: {e}")))
}

pub(super) fn value(of: impl Serialize) -> Outcome {
    serde_json::to_value(of).map_err(|e| Fail::new("io", e.to_string()))
}

pub(super) fn request_number(id: &str) -> Outcome<i64> {
    id.parse()
        .map_err(|_| Fail::not_found(format!("There is no request {id}.")))
}

/// What `request` returns for something that waits for the owner.
pub(super) fn needs_approval(request: i64) -> Value {
    json!({ "state": "needs_approval", "request_id": request.to_string() })
}

fn connection_state(state: State) -> protocol::State {
    match state {
        State::Waiting => protocol::State::Waiting,
        State::Working => protocol::State::Working,
        State::NeedsAnswer => protocol::State::NeedsAnswer,
        State::NeedsApproval => protocol::State::NeedsApproval,
        State::NeedsReview => protocol::State::ReviewReady,
        State::Done => protocol::State::Done,
        State::Stopped | State::Failed => protocol::State::Stopped,
    }
}

/// A saved request as `read` shows it, with the connection's ids and states.
pub(super) fn request_item(view: &RequestView) -> Outcome {
    let mut out = value(view)?;
    let state = value(connection_state(view.state))?;
    if let Some(map) = out.as_object_mut() {
        map.remove("id");
        map.remove("history_id");
        // An approval is given in the window only; its question is shown, not offered.
        out["request_id"] = json!(view.id.to_string());
        out["state"] = state;
        out["history_request_id"] = json!(view.history_id.map(|id| format!("h{id}")));
    }
    Ok(out)
}

fn progress_of(engine: &Engine, view: &RequestView) -> Outcome {
    let state = connection_state(view.state);
    let mut question = None;
    let summary = match (state, &view.question) {
        (protocol::State::NeedsApproval, Some(q)) => format!(
            "Waiting for the owner's approval in Endroll's window: {}",
            q.text
        ),
        (protocol::State::NeedsAnswer, Some(q)) => {
            question = Some(protocol::Question {
                id: q.id.clone(),
                text: q.text.clone(),
                kind: match q.kind {
                    QuestionKind::Choice => protocol::QuestionKind::Choice,
                    _ => protocol::QuestionKind::Fact,
                },
                options: q.options.clone(),
            });
            "Waiting for an answer.".to_string()
        }
        // A job's review is its own screen and its answer says what waits there; only the
        // Assistant's plan has changes that are still to be made.
        (protocol::State::ReviewReady, _) => match (&view.review, &view.answer) {
            (None, Some(answer)) => answer.clone(),
            _ => "The planned changes wait for the owner to look at them in Endroll's window."
                .to_string(),
        },
        (protocol::State::Waiting, _) => "Waiting its turn.".to_string(),
        (protocol::State::Working, _) => view
            .progress
            .last()
            .cloned()
            .unwrap_or_else(|| "Working.".to_string()),
        _ => view
            .answer
            .clone()
            .filter(|_| view.state == State::Done)
            .or_else(|| view.reason.clone())
            .or_else(|| view.error.as_ref().map(|e| e.message.clone()))
            .unwrap_or_else(|| "Stopped before it finished.".to_string()),
    };
    let changes = match view.history_id {
        Some(id) => engine.history_request(id)?.len(),
        None => 0,
    };
    let mut out = value(protocol::Progress {
        request_id: view.id.to_string(),
        state,
        summary,
        result: view.answer.clone(),
        files: Vec::new(),
        question,
        review_id: view.review.as_ref().map(|_| view.id.to_string()),
        changes,
        error: view.error.as_ref().map(|e| protocol::ErrorBody {
            kind: e.kind.clone(),
            message: e.message.clone(),
        }),
    })?;
    let shown = view.progress.len().saturating_sub(PROGRESS_LINES);
    out["progress"] = json!(view.progress[shown..]);
    // Totals from the counting code, to be quoted instead of the words.
    out["figures"] = value(&view.figures)?;
    Ok(out)
}

/// What a workflow's input or a request may carry.
struct Handover {
    text: String,
    user_words: String,
    review: Option<protocol::Review>,
    preset: Option<String>,
    follows: Option<i64>,
}

const SORT: &str = "sort_activity";

fn workflows() -> Vec<protocol::Entry> {
    let day = || json!({ "type": "string", "description": "A day, YYYY-MM-DD." });
    vec![protocol::Entry {
        name: SORT.into(),
        description: "Sorts the unmatched activity of the days from to to (both included) into \
                      projects. What it is not sure about waits in Endroll's window for the \
                      owner. Needs window titles to be allowed for Endroll's AI."
            .into(),
        args: json!({
            "type": "object",
            "properties": { "from": day(), "to": day() },
            "required": ["from", "to"],
        }),
    }]
}

#[derive(Deserialize)]
struct SortInput {
    from: String,
    to: String,
}

/// The nine functions.
pub(super) struct Functions {
    pub engine: Engine,
    pub show: ShowWindow,
    pub pending: Pending,
}

impl Functions {
    fn submit(&self, handover: Handover) -> Outcome {
        let view = self.engine.request_submit(NewRequest {
            text: handover.text,
            // Always given: without it the engine would take its wording for the owner's.
            user_words: Some(handover.user_words),
            origin: Requester::Agent(caller()),
            options: Options {
                check_first: handover.review == Some(protocol::Review::Ask),
                preset: handover.preset,
            },
            follows: handover.follows,
        })?;
        value(protocol::Accepted {
            request_id: view.id.to_string(),
        })
    }

    fn request(&self, args: RequestArgs) -> Outcome {
        if !args.files.is_empty() {
            return Err(Fail::invalid(
                "Endroll takes no files with a request. A CSV file is added with the action \
                 import_csv.",
            ));
        }
        let follows = match args.request_id.as_deref() {
            Some(id) => Some(self.engine.request(request_number(id)?)?.id),
            None => None,
        };
        if args.resume {
            let Some(id) = follows else {
                return Err(Fail::invalid("Give the \"request_id\" to continue."));
            };
            let view = self.engine.request_continue(id)?;
            return value(protocol::Accepted {
                request_id: view.id.to_string(),
            });
        }
        let mut text = args.text;
        if let Some(background) = args.background.filter(|b| !b.trim().is_empty()) {
            text = format!("{text}\n\nBackground: {background}");
        }
        self.submit(Handover {
            text,
            user_words: args.user_words,
            review: args.review,
            preset: args.preset,
            follows,
        })
    }

    fn workflow(&self, args: WorkflowArgs) -> Outcome {
        if args.name != SORT {
            return Err(Fail::not_found(format!(
                "There is no workflow {}. Hand the task over with request.",
                args.name
            )));
        }
        let days: SortInput = parse(args.input)?;
        let view = self
            .engine
            .sort_submit(&days.from, &days.to, Requester::Agent(caller()))?;
        value(protocol::Accepted {
            request_id: view.id.to_string(),
        })
    }

    async fn progress(&self, args: ProgressArgs) -> Outcome {
        let id = request_number(&args.request_id)?;
        if let Some(answer) = &args.answer {
            let question = self.engine.request(id)?.question;
            if question.is_some_and(|q| q.kind == QuestionKind::Approval) {
                return Err(Fail::new(
                    "needs_approval",
                    "This needs the owner's approval, which is given in Endroll's window and not \
                     through the connection. The request keeps waiting.",
                ));
            }
            self.engine
                .request_answer(id, &answer.question_id, &answer.text)?;
        }
        if args.cancel {
            self.engine.request_stop(id)?;
        }
        let mut view = self.engine.request(id)?;
        let wait = Duration::from_millis(args.wait_ms.unwrap_or(0).min(MAX_WAIT_MS));
        let deadline = Instant::now() + wait;
        let seen = view.state;
        while matches!(seen, State::Waiting | State::Working)
            && view.state == seen
            && Instant::now() < deadline
        {
            tokio::time::sleep(POLL).await;
            view = self.engine.request(id)?;
        }
        progress_of(&self.engine, &view)
    }

    /// Where `open` leads; refused for a thing that does not exist.
    fn target(&self, args: &OpenArgs) -> Outcome<Option<OpenTarget>> {
        let view = |view| Some(OpenTarget { view, ts: None });
        let id = args.id.as_deref().filter(|i| !i.trim().is_empty());
        Ok(match args.what.as_str() {
            "item" => match id {
                Some(id) => Some(read::locate(&self.engine, id)?),
                None => None,
            },
            "request" | "review" => {
                if let Some(id) = id {
                    self.engine.request(request_number(id)?)?;
                }
                view("assistant")
            }
            "setting" => view("settings"),
            "history" => view("history"),
            "focus" => view("focus"),
            other => return Err(Fail::invalid(format!("Endroll cannot open \"{other}\"."))),
        })
    }

    fn open(&self, args: OpenArgs) -> Outcome {
        let target = self.target(&args)?;
        let shows = target.is_some();
        if shows {
            *lock(&self.pending) = target;
        }
        (self.show)();
        if shows {
            self.engine.emit(OPEN_VIEW, ());
        }
        Ok(json!({}))
    }

    async fn describe(&self) -> Outcome {
        value(protocol::Describe {
            app: ABOUT.to_string(),
            version: env!("CARGO_PKG_VERSION").to_string(),
            read: read::kinds(),
            workflows: workflows(),
            actions: actions::offered(),
            settings: settings::info(&self.engine).await?,
        })
    }

    async fn run(&self, name: &str, args: Value) -> Outcome {
        match name {
            "describe" => self.describe().await,
            "read" => read::read(&self.engine, parse::<ReadArgs>(args)?),
            "workflow" => self.workflow(parse(args)?),
            "request" => self.request(parse(args)?),
            "progress" => self.progress(parse(args)?).await,
            "open" => self.open(parse(args)?),
            "settings" => settings::settings(&self.engine, parse::<SettingsArgs>(args)?).await,
            "history" => settings::history(&self.engine, parse::<HistoryArgs>(args)?).await,
            "action" => actions::run(&self.engine, parse::<ActionArgs>(args)?),
            other => Err(Fail::not_found(format!(
                "There is no function \"{other}\"."
            ))),
        }
    }
}

#[async_trait]
impl ToolHost for Functions {
    fn tools(&self) -> Vec<ToolDef> {
        protocol::app_tools()
    }

    async fn call(&self, name: &str, args: Value) -> ToolResult {
        // A running call keeps the program; its end starts the idle time again.
        let _work = self.engine.begin_work();
        match self.run(name, args).await {
            Ok(result) => ToolResult::ok(result.to_string()),
            Err(e) => {
                ToolResult::error(json!({ "kind": e.kind, "message": e.message }).to_string())
            }
        }
    }
}
