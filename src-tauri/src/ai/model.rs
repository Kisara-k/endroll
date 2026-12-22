//! The one seam to models. The real one is the shared `agent-kit` library, which runs every task on
//! the preset the user chose for it; tests script the answers.

// `answer`, `run` and `available` are called by the Assistant and by Sort activity.
#![allow(dead_code)]

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use agent_kit::models::{
    Answer, AnswerRequest, Error, Models, Need, Result, RunOutcome, RunRequest, TaskSpec,
};
use serde_json::Value;

/// Carries out what the user asks and answers questions about the time record.
pub const ASSISTANT: &str = "endroll.assistant";
/// Sorts activity that no assignment and no rule matched into projects.
pub const SORT_ACTIVITY: &str = "endroll.sort_activity";

const APP: &str = "endroll";

pub type ModelFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T>> + Send + 'a>>;

pub trait Model: Send + Sync {
    /// One question, one answer. No tools.
    fn answer<'a>(&'a self, task: &'a str, req: AnswerRequest) -> ModelFuture<'a, Answer>;

    /// An agent run with tools.
    fn run<'a>(&'a self, task: &'a str, req: RunRequest) -> ModelFuture<'a, RunOutcome>;

    /// Says why a task cannot run, for example that no model is chosen for it.
    fn available(&self, task: &str) -> Result<()>;

    /// The commands of the Models page.
    fn ui<'a>(&'a self, cmd: &'a str, args: Value) -> ModelFuture<'a, Value>;
}

/// The model the program runs on. Tests get a scripted one, so none of them touches the shared
/// folder or a stored key.
pub fn default_model() -> Arc<dyn Model> {
    #[cfg(not(test))]
    return Arc::new(Library::open());
    #[cfg(test)]
    return Arc::new(Scripted::default());
}

fn tasks() -> [TaskSpec; 2] {
    let task = |id: &str, name: &str, description: &str, starts_at: &str, need| TaskSpec {
        id: id.into(),
        name: name.into(),
        description: description.into(),
        starts_at: starts_at.into(),
        needs: vec![need],
    };
    [
        task(
            ASSISTANT,
            "Assistant",
            "Carries out what you ask and answers questions about your time",
            "standard",
            Need::Tools,
        ),
        task(
            SORT_ACTIVITY,
            "Sort activity",
            "Sorts activity without a project into your projects",
            "quick",
            Need::Schema,
        ),
    ]
}

/// `agent-kit` models over the folder all the owner's applications share.
pub struct Library {
    /// The message when the shared folder could not be found.
    models: std::result::Result<Models, String>,
}

impl Library {
    pub fn open() -> Library {
        Library::over(Models::open(APP))
    }

    /// A given folder and secret store.
    #[cfg(test)]
    pub fn with(
        dir: std::path::PathBuf,
        secrets: Arc<dyn agent_kit::models::SecretStore>,
    ) -> Library {
        Library::over(Models::with(APP, dir, secrets))
    }

    fn over(models: Result<Models>) -> Library {
        let library = Library {
            models: models.map_err(|e| e.to_string()),
        };
        // Registers the tasks at start. A failure is reported by whatever needs a model next; the
        // rest of the program works without one.
        let _ = library.ready();
        library
    }

    /// Registering is idempotent and keeps the user's choices, so a shared file that was broken or
    /// removed while the program ran heals without a restart.
    fn ready(&self) -> Result<&Models> {
        let models = self.models.as_ref().map_err(|e| Error::Config(e.clone()))?;
        models.register_tasks(&tasks())?;
        Ok(models)
    }
}

impl Model for Library {
    fn answer<'a>(&'a self, task: &'a str, req: AnswerRequest) -> ModelFuture<'a, Answer> {
        Box::pin(async move { self.ready()?.answer(task, req).await })
    }

    fn run<'a>(&'a self, task: &'a str, req: RunRequest) -> ModelFuture<'a, RunOutcome> {
        Box::pin(async move { self.ready()?.run(task, req).await })
    }

    fn available(&self, task: &str) -> Result<()> {
        self.ready()?.resolve(task, None)?;
        Ok(())
    }

    fn ui<'a>(&'a self, cmd: &'a str, args: Value) -> ModelFuture<'a, Value> {
        Box::pin(async move { self.ready()?.ui(cmd, args).await })
    }
}

#[cfg(test)]
#[allow(unused_imports)]
pub use scripted::{Asked, Player, Reply, Scripted, Turn};

#[cfg(test)]
mod scripted {
    use std::collections::VecDeque;
    use std::sync::Mutex;

    use agent_kit::ToolResult;
    use agent_kit::models::{Message, ProviderId, Resolved, Role, RunEvent, Stop, Usage};

    use super::*;

    pub enum Reply {
        Text(String),
        /// The fixed form, as a provider that honours the schema returns it.
        Structured(Value),
        /// Tool calls made in order by `run`, then the closing text.
        Tools(Vec<(String, Value)>, String),
        /// `run` asks for one turn after another, showing every tool result so far.
        Play(Player),
    }

    pub type Player = Arc<dyn Fn(&[ToolResult]) -> Turn + Send + Sync>;

    /// What a played run does next.
    pub enum Turn {
        Call(String, Value),
        Say(String),
        /// The provider fails.
        Fail(Error),
        /// Thinks until it is stopped.
        Hang,
    }

    /// What one call asked for.
    #[derive(Clone)]
    pub struct Asked {
        pub task: String,
        pub system: String,
        pub messages: Vec<(Role, String)>,
        pub schema: Option<Value>,
        /// The names of the tools offered; empty for `answer`.
        pub tools: Vec<String>,
    }

    impl Asked {
        fn new(task: &str, system: &str, messages: &[Message], schema: &Option<Value>) -> Asked {
            Asked {
                task: task.into(),
                system: system.into(),
                messages: messages
                    .iter()
                    .map(|m| (m.role, m.content.clone()))
                    .collect(),
                schema: schema.clone(),
                tools: Vec::new(),
            }
        }

        /// The system text and every message.
        pub fn text(&self) -> String {
            std::iter::once(self.system.as_str())
                .chain(self.messages.iter().map(|(_, text)| text.as_str()))
                .collect::<Vec<_>>()
                .join("\n")
        }
    }

    /// Canned answers for automated tests, one for each call in order. It is never offered as a
    /// connected model.
    #[derive(Default)]
    pub struct Scripted {
        script: Mutex<VecDeque<Result<Reply>>>,
        asked: Mutex<Vec<Asked>>,
        /// No task has a model when set.
        pub no_model: bool,
    }

    impl Scripted {
        pub fn with(replies: Vec<Result<Reply>>) -> Self {
            Scripted {
                script: Mutex::new(replies.into()),
                ..Default::default()
            }
        }

        /// What the `i`th call asked for.
        pub fn asked(&self, i: usize) -> Asked {
            self.asked.lock().unwrap()[i].clone()
        }

        fn take(&self, asked: Asked) -> Result<Reply> {
            self.available(&asked.task)?;
            self.asked.lock().unwrap().push(asked);
            self.script
                .lock()
                .unwrap()
                .pop_front()
                .unwrap_or_else(|| Ok(Reply::Text("(no scripted reply)".into())))
        }
    }

    fn resolved() -> Resolved {
        Resolved {
            preset: "standard".into(),
            provider: ProviderId::Claude,
            model: "scripted".into(),
            reasoning: None,
        }
    }

    impl Model for Scripted {
        fn answer<'a>(&'a self, task: &'a str, req: AnswerRequest) -> ModelFuture<'a, Answer> {
            Box::pin(async move {
                if req.cancel.is_cancelled() {
                    return Err(Error::Cancelled);
                }
                let asked = Asked::new(task, &req.system, &req.messages, &req.schema);
                let (text, structured) = match self.take(asked)? {
                    Reply::Text(text) | Reply::Tools(_, text) => (text, None),
                    Reply::Structured(value) => (value.to_string(), Some(value)),
                    Reply::Play(_) => return Err(Error::Config("A played run uses tools.".into())),
                };
                if let Some(on_text) = &req.on_text {
                    on_text(&text);
                }
                Ok(Answer {
                    text,
                    structured,
                    usage: Usage::default(),
                    resolved: resolved(),
                })
            })
        }

        fn run<'a>(&'a self, task: &'a str, req: RunRequest) -> ModelFuture<'a, RunOutcome> {
            Box::pin(async move {
                let mut asked = Asked::new(task, &req.system, &req.messages, &req.schema);
                asked.tools = req.tools.tools().into_iter().map(|t| t.name).collect();
                let (calls, mut text, structured, play) = match self.take(asked)? {
                    Reply::Text(text) => (Vec::new(), text, None, None),
                    Reply::Structured(value) => (Vec::new(), value.to_string(), Some(value), None),
                    Reply::Tools(calls, text) => (calls, text, None, None),
                    Reply::Play(play) => (Vec::new(), String::new(), None, Some(play)),
                };
                let emit = |event| {
                    if let Some(on_event) = &req.on_event {
                        on_event(event);
                    }
                };
                let mut steps = 0;
                let mut calls = VecDeque::from(calls);
                let mut results = Vec::new();
                let mut limited = false;
                while !req.cancel.is_cancelled() {
                    let turn = match &play {
                        Some(play) => play(&results),
                        None => match calls.pop_front() {
                            Some((name, args)) => Turn::Call(name, args),
                            None => break,
                        },
                    };
                    match turn {
                        Turn::Call(name, args) => {
                            if steps >= req.limits.max_steps {
                                limited = true;
                                break;
                            }
                            steps += 1;
                            emit(RunEvent::ToolStarted {
                                name: name.clone(),
                                args: args.clone(),
                            });
                            let result = req.tools.call(&name, args).await;
                            emit(RunEvent::ToolFinished {
                                name,
                                is_error: result.is_error,
                            });
                            results.push(result);
                        }
                        Turn::Say(said) => {
                            text = said;
                            break;
                        }
                        Turn::Fail(e) => return Err(e),
                        Turn::Hang => req.cancel.cancelled().await,
                    }
                }
                emit(RunEvent::Text(text.clone()));
                let stop = if req.cancel.is_cancelled() {
                    Stop::Cancelled
                } else if limited {
                    Stop::StepLimit
                } else {
                    Stop::Done
                };
                Ok(RunOutcome {
                    text,
                    structured,
                    stop,
                    steps,
                    usage: Usage::default(),
                    resolved: resolved(),
                })
            })
        }

        fn available(&self, task: &str) -> Result<()> {
            match self.no_model {
                true => Err(Error::NoModel(task.into())),
                false => Ok(()),
            }
        }

        fn ui<'a>(&'a self, cmd: &'a str, _args: Value) -> ModelFuture<'a, Value> {
            Box::pin(async move {
                Err(Error::Config(format!(
                    "A scripted model has no Models page: {cmd}."
                )))
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::Mutex;

    use agent_kit::models::{Message, Role, RunEvent, SecretStore, Stop};
    use agent_kit::{ToolDef, ToolHost, ToolResult};
    use async_trait::async_trait;
    use serde_json::json;

    use super::*;
    use crate::engine::testutil::Events;
    use crate::engine::{Caller, Engine};

    #[derive(Default)]
    struct Memory(Mutex<HashMap<String, String>>);

    impl SecretStore for Memory {
        fn get(&self, account: &str) -> Result<Option<String>> {
            Ok(self.0.lock().unwrap().get(account).cloned())
        }
        fn set(&self, account: &str, value: &str) -> Result<()> {
            self.0.lock().unwrap().insert(account.into(), value.into());
            Ok(())
        }
        fn delete(&self, account: &str) -> Result<()> {
            self.0.lock().unwrap().remove(account);
            Ok(())
        }
    }

    fn library(dir: &std::path::Path) -> Library {
        Library::with(dir.to_path_buf(), Arc::new(Memory::default()))
    }

    fn preset_of(page: &Value, task: &str) -> String {
        page["tasks"][task]["preset"].as_str().unwrap().to_string()
    }

    #[tokio::test]
    async fn models_registers_both_tasks_at_their_starting_presets() {
        let dir = tempfile::tempdir().unwrap();
        let library = library(dir.path());
        assert!(dir.path().join("models/models.json").is_file());
        let page = library.ui("get", json!({})).await.unwrap();
        for (task, name, starts_at, need) in [
            (ASSISTANT, "Assistant", "standard", "tools"),
            (SORT_ACTIVITY, "Sort activity", "quick", "schema"),
        ] {
            let found = &page["tasks"][task];
            assert_eq!(found["app"], "endroll");
            assert_eq!(found["name"], name);
            assert_eq!(found["starts_at"], starts_at);
            assert_eq!(found["needs"], json!([need]));
            assert_eq!(preset_of(&page, task), starts_at);
            assert_eq!(found["resolved"]["problem"]["kind"], "no_model");
        }
    }

    #[tokio::test]
    async fn models_preset_can_be_given_to_a_task_and_deleting_it_returns_the_task() {
        let dir = tempfile::tempdir().unwrap();
        let first = library(dir.path());
        let preset =
            json!({ "name": "Careful", "provider": "ollama", "model": "m", "reasoning": null });
        let added = first.ui("save_preset", preset).await.unwrap();
        let id = added["id"].as_str().unwrap();
        for task in [ASSISTANT, SORT_ACTIVITY] {
            first
                .ui("set_task", json!({ "task": task, "preset": id }))
                .await
                .unwrap();
            first.available(task).unwrap();
        }
        // A second start registers again and keeps the choice.
        let second = library(dir.path());
        let page = second.ui("get", json!({})).await.unwrap();
        assert_eq!(preset_of(&page, ASSISTANT), id);

        second
            .ui("delete_preset", json!({ "id": id }))
            .await
            .unwrap();
        let page = second.ui("get", json!({})).await.unwrap();
        assert_eq!(preset_of(&page, ASSISTANT), "standard");
        assert_eq!(preset_of(&page, SORT_ACTIVITY), "quick");
    }

    #[tokio::test]
    async fn models_none_chosen_is_said_while_timers_and_reports_work() {
        let dir = tempfile::tempdir().unwrap();
        let engine = Engine::with_model(
            dir.path().to_path_buf(),
            Arc::new(Events::default()),
            Arc::new(|_| Err(std::io::ErrorKind::NotFound.into())),
            Arc::new(library(&dir.path().join("shared"))),
        );
        let error = engine.model().available(ASSISTANT).unwrap_err();
        assert_eq!(error.kind(), "no_model");
        assert_eq!(error.to_string(), "No model is chosen for Assistant.");
        let error = engine
            .model()
            .answer(SORT_ACTIVITY, AnswerRequest::default())
            .await
            .unwrap_err();
        assert_eq!(error.kind(), "no_model");

        engine
            .timer_start(Caller::VIEWER, None, "Work".into(), Vec::new())
            .unwrap();
        assert_eq!(engine.running().unwrap().len(), 1);
        assert!(engine.timer_stop().unwrap().is_some());
        engine.range_totals(0, i64::MAX, None).unwrap();
    }

    #[test]
    fn models_broken_shared_file_is_reported_and_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("models/models.json");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, "not json").unwrap();
        let error = library(dir.path()).available(ASSISTANT).unwrap_err();
        assert_eq!(error.kind(), "config");
        assert!(error.to_string().contains("models.json"), "{error}");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "not json");
    }

    struct Tools(Mutex<Vec<String>>);

    #[async_trait]
    impl ToolHost for Tools {
        fn tools(&self) -> Vec<ToolDef> {
            Vec::new()
        }
        async fn call(&self, name: &str, _args: Value) -> ToolResult {
            self.0.lock().unwrap().push(name.to_string());
            ToolResult {
                content: "done".into(),
                is_error: false,
            }
        }
    }

    fn run_request(tools: Arc<Tools>) -> RunRequest {
        RunRequest {
            system: "s".into(),
            messages: vec![Message {
                role: Role::User,
                content: "u".into(),
            }],
            tools,
            web_search: false,
            schema: None,
            preset: None,
            limits: Default::default(),
            cancel: Default::default(),
            on_event: None,
        }
    }

    #[tokio::test]
    async fn models_scripted_answers_in_order_and_records_what_was_asked() {
        let form = json!({ "groups": [] });
        let scripted = Scripted::with(vec![
            Ok(Reply::Structured(form.clone())),
            Err(Error::Timeout),
        ]);
        let answer = scripted
            .answer(SORT_ACTIVITY, AnswerRequest::default())
            .await
            .unwrap();
        assert_eq!(answer.structured, Some(form));
        let tools = Arc::new(Tools(Mutex::default()));
        let error = scripted
            .run(ASSISTANT, run_request(tools))
            .await
            .unwrap_err();
        assert_eq!(error.kind(), "timeout");
        assert_eq!(scripted.asked(0).task, SORT_ACTIVITY);
        assert_eq!(scripted.asked(1).text(), "s\nu");
    }

    #[tokio::test]
    async fn models_scripted_run_calls_the_tools_in_order_and_can_be_played() {
        let play: Player = Arc::new(|results| match results.len() {
            0 => Turn::Call("overview".into(), json!({})),
            _ => Turn::Say(format!("It said {}.", results[0].content)),
        });
        let scripted = Scripted::with(vec![
            Ok(Reply::Tools(
                vec![("entries".into(), json!({})), ("rules".into(), json!({}))],
                "Found it.".into(),
            )),
            Ok(Reply::Play(play)),
            Ok(Reply::Play(Arc::new(|_| Turn::Hang))),
            Ok(Reply::Play(Arc::new(|_| {
                Turn::Fail(Error::Provider("down".into()))
            }))),
        ]);
        let tools = Arc::new(Tools(Mutex::default()));
        let events = Arc::new(Mutex::new(Vec::new()));
        let seen = events.clone();
        let mut request = run_request(tools.clone());
        request.on_event = Some(Arc::new(move |e: RunEvent| seen.lock().unwrap().push(e)));
        let outcome = scripted.run(ASSISTANT, request).await.unwrap();
        assert_eq!((outcome.text.as_str(), outcome.steps), ("Found it.", 2));
        assert_eq!(*tools.0.lock().unwrap(), ["entries", "rules"]);
        assert_eq!(events.lock().unwrap().len(), 5);

        let outcome = scripted
            .run(ASSISTANT, run_request(tools.clone()))
            .await
            .unwrap();
        assert_eq!(outcome.text, "It said done.");

        let request = run_request(tools.clone());
        let cancel = request.cancel.clone();
        cancel.cancel();
        let outcome = scripted.run(ASSISTANT, request).await.unwrap();
        assert_eq!(outcome.stop, Stop::Cancelled);
        let error = scripted
            .run(ASSISTANT, run_request(tools))
            .await
            .unwrap_err();
        assert_eq!(error.kind(), "provider");
    }
}
