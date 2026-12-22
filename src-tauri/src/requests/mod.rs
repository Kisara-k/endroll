//! The saved queue of requests to the Assistant: what was asked, how far it got and what it needs.
//! One request runs at a time; [`Engine::run_requests`] runs the queue and `ai::assistant` carries
//! one out. The queue lives in `state.db`, never in the journal, and is never given to a model
//! wholesale.

mod store;
#[cfg(test)]
pub(crate) mod tests;

pub use store::{Store, now};

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use end_time::history::RequestState;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::Notify;

use crate::ai::model::ASSISTANT;
use crate::ai::{assistant, sort};
use crate::engine::{Engine, Guard, Result};

pub const REQUESTS_CHANGED: &str = "requests-changed";
const STATE_FILE: &str = "state.db";
const CLOSED: &str = "Endroll was closed while it was working.";
pub(crate) const STOPPED: &str = "You stopped it.";

/// Stops the run that is going on.
pub type Stopper = Arc<dyn Fn() + Send + Sync>;

/// What the engine holds to run the queue.
#[derive(Default)]
pub struct Queue {
    /// Opened on first use.
    store: Mutex<Option<Arc<Store>>>,
    wake: Notify,
    /// The request being carried out and the switch that stops it.
    current: Mutex<Option<(i64, Stopper)>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Waiting,
    Working,
    /// A question waits for the user.
    NeedsAnswer,
    /// Something destructive waits for the user's yes.
    NeedsApproval,
    /// What it would change waits to be looked at.
    NeedsReview,
    Done,
    /// Stopped before the end, by the user, a limit or a closed program; it can be continued.
    Stopped,
    /// The model or the program failed; it can be tried again.
    Failed,
}

impl State {
    pub fn name(self) -> &'static str {
        match self {
            State::Waiting => "waiting",
            State::Working => "working",
            State::NeedsAnswer => "needs_answer",
            State::NeedsApproval => "needs_approval",
            State::NeedsReview => "needs_review",
            State::Done => "done",
            State::Stopped => "stopped",
            State::Failed => "failed",
        }
    }
}

/// Who handed the request over.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Requester {
    /// The user, in Endroll's instruction box.
    #[default]
    User,
    /// Franziska, in the user's name.
    Franziska,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Options {
    /// "Let me check first": show what would change before changing it.
    pub check_first: bool,
    /// A preset named for this one request.
    pub preset: Option<String>,
}

/// Work the queue carries out that is not an instruction to the Assistant.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Job {
    /// Sort activity for the days `from` to `to`, both `YYYY-MM-DD` and included.
    Sort { from: String, to: String },
}

/// What a caller hands over.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct NewRequest {
    /// The instruction as the Assistant gets it.
    pub text: String,
    /// The user's own words; `text` when absent for [`Requester::User`]. Only they name what may
    /// be deleted without asking.
    pub user_words: Option<String>,
    pub origin: Requester,
    pub options: Options,
    /// The request this one follows up on.
    pub follows: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuestionKind {
    Fact,
    Choice,
    /// A yes or no before something destructive.
    Approval,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Question {
    pub id: String,
    pub text: String,
    pub kind: QuestionKind,
    /// The choices; for an approval the words of its two buttons, the refusal first.
    #[serde(default)]
    pub options: Vec<String>,
    #[serde(default)]
    pub answer: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Failure {
    pub kind: String,
    pub message: String,
}

/// One tool call. It is saved before it runs, so a call cut off by a closed program is known.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Step {
    pub id: u32,
    pub name: String,
    pub args: Value,
    /// `None` while the call runs, and for good when the program closed during it.
    pub result: Option<String>,
    pub is_error: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Call {
    pub name: String,
    pub args: Value,
}

/// A change a review shows before it is made.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Planned {
    pub name: String,
    pub args: Value,
    pub summary: String,
    /// The entries it was planned on, so that a later edit of the user is left alone.
    #[serde(default)]
    pub was: Vec<Value>,
}

/// Something that waits for the user in `state.db`'s table of reviews.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Review {
    /// `plan`: the changes of a "Let me check first" request.
    pub kind: String,
    pub data: Value,
}

/// Figures from the counting code for one range of days, as a counting tool returned them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Figures {
    /// `YYYY-MM-DD`, both included.
    pub from: String,
    pub to: String,
    /// Time the user's entries cover.
    pub yours_ms: i64,
    pub agents_ms: i64,
    /// Time of activity periods.
    pub active_ms: i64,
    /// Entry time per project and owner, longest first.
    pub projects: Vec<ProjectFigure>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectFigure {
    pub name: String,
    /// `user` or the name of an agent.
    pub owner: String,
    pub ms: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Request {
    pub id: i64,
    pub text: String,
    pub user_words: String,
    pub origin: Requester,
    #[serde(default)]
    pub options: Options,
    #[serde(default)]
    pub follows: Option<i64>,
    /// None for an instruction to the Assistant.
    #[serde(default)]
    pub job: Option<Job>,
    pub state: State,
    /// Short lines saying what was done, oldest first.
    #[serde(default)]
    pub progress: Vec<String>,
    #[serde(default)]
    pub answer: Option<String>,
    #[serde(default)]
    pub figures: Vec<Figures>,
    /// Why it stopped.
    #[serde(default)]
    pub reason: Option<String>,
    #[serde(default)]
    pub error: Option<Failure>,
    /// The journal request that groups its changes.
    #[serde(default)]
    pub history_id: Option<i64>,
    #[serde(default)]
    pub questions: Vec<Question>,
    pub created: String,
    pub updated: String,
    #[serde(default)]
    pub steps: Vec<Step>,
    #[serde(default)]
    pub guard: Guard,
    /// A call held back until the user says yes, then made.
    #[serde(default)]
    pub held: Option<Call>,
    /// Reviewed changes the user told it to make.
    #[serde(default)]
    pub apply: Option<Vec<Planned>>,
}

impl Request {
    pub fn open_question(&self) -> Option<&Question> {
        matches!(self.state, State::NeedsAnswer | State::NeedsApproval)
            .then(|| self.questions.iter().rev().find(|q| q.answer.is_none()))
            .flatten()
    }
}

/// A request as callers see it: the transcript and the guard stay inside.
#[derive(Debug, Clone, Serialize)]
pub struct RequestView {
    pub id: i64,
    pub text: String,
    pub origin: Requester,
    pub options: Options,
    pub follows: Option<i64>,
    pub state: State,
    pub progress: Vec<String>,
    pub answer: Option<String>,
    pub figures: Vec<Figures>,
    pub reason: Option<String>,
    pub error: Option<Failure>,
    /// For [`Engine::history_request`] and [`Engine::history_undo_request`].
    pub history_id: Option<i64>,
    pub question: Option<Question>,
    pub review: Option<Review>,
    pub created: String,
    pub updated: String,
}

/// Whether the Assistant can run at all.
#[derive(Debug, Serialize)]
pub struct Ready {
    pub ready: bool,
    /// Why not, in a sentence.
    pub problem: Option<String>,
    /// `no_model` and the other kinds of the models library.
    pub kind: Option<&'static str>,
}

impl Engine {
    /// The queue's file, opened at the first use. A request it finds working was cut off by the
    /// program closing: it is shown as stopped, and its changes can be undone.
    pub(crate) fn request_store(&self) -> Result<Arc<Store>> {
        let mut slot = lock(&self.queue().store);
        if let Some(store) = &*slot {
            return Ok(store.clone());
        }
        let store = Arc::new(Store::open(&self.home().join(STATE_FILE))?);
        for request in store.in_state(State::Working)? {
            if let Some(id) = request.history_id {
                // A damaged history must not keep the queue from opening.
                let _ = self.journal_state(id, RequestState::Stopped(CLOSED.into()));
            }
            store.update(request.id, |r| {
                r.state = State::Stopped;
                r.reason = Some(CLOSED.into());
                Ok(())
            })?;
        }
        *slot = Some(store.clone());
        Ok(store)
    }

    /// Change one request and say so.
    pub(crate) fn request_update<T>(
        &self,
        id: i64,
        change: impl FnOnce(&mut Request) -> Result<T>,
    ) -> Result<(Request, T)> {
        let (request, out) = self.request_store()?.update(id, change)?;
        self.request_changed(&request);
        Ok((request, out))
    }

    fn request_changed(&self, request: &Request) {
        self.emit(
            REQUESTS_CHANGED,
            serde_json::json!({ "id": request.id, "state": request.state }),
        );
    }

    fn view(&self, store: &Store, request: Request) -> Result<RequestView> {
        let question = request.open_question().cloned();
        // A job has its own review screen; only the Assistant's plan is shown with the request.
        let review = match request.state {
            State::NeedsReview if request.job.is_none() => store.review(request.id)?,
            _ => None,
        };
        Ok(RequestView {
            id: request.id,
            text: request.text,
            origin: request.origin,
            options: request.options,
            follows: request.follows,
            state: request.state,
            progress: request.progress,
            answer: request.answer,
            figures: request.figures,
            reason: request.reason,
            error: request.error,
            history_id: request.history_id,
            question,
            review,
            created: request.created,
            updated: request.updated,
        })
    }

    pub fn requests_ready(&self) -> Ready {
        match self.model().available(ASSISTANT) {
            Ok(()) => Ready {
                ready: true,
                problem: None,
                kind: None,
            },
            Err(e) => Ready {
                ready: false,
                problem: Some(e.to_string()),
                kind: Some(e.kind()),
            },
        }
    }

    /// Put a request in line.
    pub fn request_submit(&self, new: NewRequest) -> Result<RequestView> {
        self.request_submit_job(new, None)
    }

    /// [`Engine::request_submit`] for work that is not the Assistant's.
    pub(crate) fn request_submit_job(
        &self,
        new: NewRequest,
        job: Option<Job>,
    ) -> Result<RequestView> {
        let text = new.text.trim().to_string();
        if text.is_empty() {
            return Err("Write what Endroll should do.".to_string());
        }
        let user_words = new.user_words.unwrap_or_else(|| match new.origin {
            Requester::User => text.clone(),
            // Without the user's words nothing counts as named.
            Requester::Franziska => String::new(),
        });
        let store = self.request_store()?;
        let at = now();
        let request = store.insert(Request {
            id: 0,
            text,
            user_words,
            origin: new.origin,
            options: new.options,
            follows: new.follows,
            job,
            state: State::Waiting,
            progress: Vec::new(),
            answer: None,
            figures: Vec::new(),
            reason: None,
            error: None,
            history_id: None,
            questions: Vec::new(),
            created: at.clone(),
            updated: at,
            steps: Vec::new(),
            guard: Guard::default(),
            held: None,
            apply: None,
        })?;
        self.request_changed(&request);
        self.queue().wake.notify_one();
        self.view(&store, request)
    }

    /// The newest requests first.
    pub fn requests(&self, limit: usize) -> Result<Vec<RequestView>> {
        let store = self.request_store()?;
        store
            .list(limit)?
            .into_iter()
            .map(|r| self.view(&store, r))
            .collect()
    }

    /// One request, for the connection for Franziska.
    pub fn request(&self, id: i64) -> Result<RequestView> {
        let store = self.request_store()?;
        let request = store.get(id)?;
        self.view(&store, request)
    }

    /// Change a request that waits for the user, and put it back in line.
    fn resume(
        &self,
        id: i64,
        change: impl FnOnce(&mut Request) -> Result<()>,
    ) -> Result<RequestView> {
        let (request, ()) = self.request_update(id, change)?;
        self.queue().wake.notify_one();
        self.view(&*self.request_store()?, request)
    }

    fn open_question(request: &Request, question: &str) -> Result<Question> {
        request
            .open_question()
            .filter(|q| q.id == question)
            .cloned()
            .ok_or_else(|| "That question is no longer open.".to_string())
    }

    fn set_answer(request: &mut Request, question: &str, answer: &str) {
        if let Some(q) = request.questions.iter_mut().find(|q| q.id == question) {
            q.answer = Some(answer.to_string());
        }
        request.state = State::Waiting;
    }

    /// Answer a question. An approval is not a question of this kind: see
    /// [`Engine::request_approve`].
    pub fn request_answer(&self, id: i64, question: &str, answer: &str) -> Result<RequestView> {
        let answer = answer.trim().to_string();
        if answer.is_empty() {
            return Err("Write an answer.".to_string());
        }
        self.resume(id, |r| {
            if Self::open_question(r, question)?.kind == QuestionKind::Approval {
                return Err("Approve or refuse that in Endroll's window.".to_string());
            }
            Self::set_answer(r, question, &answer);
            Ok(())
        })
    }

    /// The user's yes or no to something destructive. Only the viewer's window calls this.
    pub fn request_approve(&self, id: i64, question: &str, yes: bool) -> Result<RequestView> {
        // A call the connection for Franziska holds is carried out there, without the Assistant.
        if let Some(view) = self.approve_direct(id, question, yes)? {
            return Ok(view);
        }
        self.resume(id, |r| {
            if Self::open_question(r, question)?.kind != QuestionKind::Approval {
                return Err("That question is not an approval.".to_string());
            }
            Self::set_answer(r, question, if yes { "yes" } else { "no" });
            if !yes {
                r.held = None;
                r.guard.declined = true;
            }
            Ok(())
        })
    }

    /// Make the reviewed changes, or none of them. Only the viewer's window calls this.
    pub fn request_review(&self, id: i64, apply: bool) -> Result<RequestView> {
        let store = self.request_store()?;
        let planned: Vec<Planned> = match store.review(id)? {
            Some(review) if review.kind == "plan" => serde_json::from_value(review.data)
                .map_err(|e| format!("The review could not be read: {e}"))?,
            _ => return Err("There is nothing to review.".to_string()),
        };
        self.resume(id, |r| {
            if r.state != State::NeedsReview {
                return Err("That review is no longer open.".to_string());
            }
            if apply {
                r.apply = Some(planned);
                r.state = State::Waiting;
            } else {
                r.state = State::Done;
                r.answer = Some("Nothing was changed.".to_string());
            }
            Ok(())
        })
    }

    /// Stop a request, whether it works, waits in line or waits for the user.
    pub fn request_stop(&self, id: i64) -> Result<RequestView> {
        let running = lock(&self.queue().current)
            .as_ref()
            .filter(|(current, _)| *current == id)
            .map(|(_, stop)| stop.clone());
        let (request, ()) = self.request_update(id, |r| {
            if matches!(r.state, State::Done | State::Stopped | State::Failed) {
                return Err("That request has already ended.".to_string());
            }
            r.state = State::Stopped;
            r.reason = Some(STOPPED.to_string());
            r.held = None;
            r.apply = None;
            Ok(())
        })?;
        if let Some(stop) = running {
            stop();
        }
        self.view(&*self.request_store()?, request)
    }

    /// Carry on with a stopped request, or try a failed one again.
    pub fn request_continue(&self, id: i64) -> Result<RequestView> {
        if lock(&self.queue().current)
            .as_ref()
            .is_some_and(|(current, _)| *current == id)
        {
            return Err("It is still stopping. Try again in a moment.".to_string());
        }
        self.refuse_direct_continue(id)?;
        self.resume(id, |r| {
            if !matches!(r.state, State::Stopped | State::Failed) {
                return Err("Only a stopped request can be continued.".to_string());
            }
            r.state = State::Waiting;
            r.reason = None;
            r.error = None;
            Ok(())
        })
    }

    /// Name the request being carried out, so that [`Engine::request_stop`] reaches it.
    pub(crate) fn set_running(&self, running: Option<(i64, Stopper)>) {
        *lock(&self.queue().current) = running;
    }

    /// Carry out the request that has waited longest; `None` when none waits.
    pub(crate) async fn run_next_request(&self) -> Result<Option<i64>> {
        let Some(id) = self.request_store()?.next_waiting()? else {
            return Ok(None);
        };
        let _work = self.begin_work();
        let outcome = match self.request_store()?.get(id)?.job {
            Some(Job::Sort { .. }) => sort::carry_out(self, id).await,
            None => assistant::carry_out(self, id).await,
        };
        if let Err(message) = outcome {
            if let Some(journal) = self.request_store()?.get(id)?.history_id {
                let _ = self.journal_state(journal, RequestState::Stopped(message.clone()));
            }
            self.request_update(id, |r| {
                r.state = State::Failed;
                r.error = Some(Failure {
                    kind: "program".to_string(),
                    message,
                });
                Ok(())
            })?;
        }
        self.set_running(None);
        Ok(Some(id))
    }

    /// Run the queue for as long as the program runs, one request at a time.
    pub async fn run_requests(self) {
        let mut last = None;
        loop {
            match self.run_next_request().await {
                // The same one again means it could not be taken off the line: wait.
                Ok(Some(id)) if last != Some(id) => {
                    last = Some(id);
                    continue;
                }
                Ok(_) => {}
                Err(e) => eprintln!("The requests could not be run: {e}"),
            }
            last = None;
            self.queue().wake.notified().await;
        }
    }
}
