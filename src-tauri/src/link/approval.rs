//! What a connected agent asks for that only the owner may allow. It waits in the queue as a request that
//! needs approval, so the window shows the question; the owner's yes carries it out here, without
//! a model. Only the window's approval command reaches [`Engine::approve_direct`].

use agent_kit::AgentName;
use agent_kit::connect::caller;
use serde_json::Value;

use super::actions;
use super::functions::{Fail, Outcome};
use super::settings;
use crate::engine::{Engine, Guard, Result};
use crate::requests::{
    Call, Failure, Question, QuestionKind, Request, RequestView, Requester, State, Step, now,
};

/// Marks a held call as one of these, not a tool of the Assistant.
const MARK: &str = "link:";
pub(super) const DELETE: &str = "link:delete";
pub(super) const DELETE_SCREENSHOT: &str = "link:delete_screenshot";
pub(super) const SET_SETTING: &str = "link:set_setting";

fn is_direct(request: &Request) -> bool {
    request
        .steps
        .first()
        .is_some_and(|s| s.name.starts_with(MARK))
}

/// Carries out an approved call. Returns the sentence about it and the history request, if any.
fn carry_out(engine: &Engine, agent: AgentName, call: &Call) -> Outcome<(String, Option<i64>)> {
    let args = &call.args;
    let number = |v: &Value| v.as_i64().unwrap_or_default();
    Ok(match call.name.as_str() {
        DELETE => {
            let ids: Vec<i64> = args["ids"]
                .as_array()
                .into_iter()
                .flatten()
                .map(number)
                .collect();
            let kind = args["kind"].as_str().unwrap_or_default();
            let (deleted, history) = actions::delete(engine, agent, kind, &ids)?;
            (format!("Deleted {deleted}."), history)
        }
        DELETE_SCREENSHOT => {
            let text = match engine.delete_shot(number(&args["id"]))? {
                true => "The screenshot is deleted.",
                false => "The screenshot was already gone.",
            };
            (text.to_string(), None)
        }
        SET_SETTING => {
            let key = args["key"].as_str().unwrap_or_default();
            settings::apply(engine, agent, key, args["value"].clone())?;
            ("The setting is changed.".to_string(), None)
        }
        other => return Err(Fail::invalid(format!("Endroll has no call {other}."))),
    })
}

impl Engine {
    /// Save a request that waits for the owner's yes to one call, and say so to the window.
    pub(super) fn hold_for_approval(
        &self,
        text: String,
        name: &str,
        args: Value,
        question: String,
        buttons: [&str; 2],
    ) -> Result<i64> {
        let at = now();
        let request = self.request_store()?.insert(Request {
            id: 0,
            text,
            // Nothing here is the owner's own words.
            user_words: String::new(),
            origin: Requester::Agent(caller()),
            options: Default::default(),
            follows: None,
            job: None,
            state: State::NeedsApproval,
            progress: Vec::new(),
            answer: None,
            figures: Vec::new(),
            reason: None,
            error: None,
            history_id: None,
            questions: vec![Question {
                id: "q1".to_string(),
                text: question,
                kind: QuestionKind::Approval,
                options: buttons.map(str::to_string).to_vec(),
                answer: None,
            }],
            created: at.clone(),
            updated: at,
            steps: vec![Step {
                id: 1,
                name: name.to_string(),
                args: args.clone(),
                result: None,
                is_error: false,
            }],
            guard: Guard::default(),
            held: Some(Call {
                name: name.to_string(),
                args,
            }),
            apply: None,
        })?;
        // Emits the event for a request that changed.
        self.request_update(request.id, |_| Ok(()))?;
        Ok(request.id)
    }

    /// The owner's answer to a call held by the connection; `None` for any other request.
    pub(crate) fn approve_direct(
        &self,
        id: i64,
        question: &str,
        yes: bool,
    ) -> Result<Option<RequestView>> {
        if !is_direct(&self.request_store()?.get(id)?) {
            return Ok(None);
        }
        let _work = self.begin_work();
        let (view, held) = self.request_update(id, |r| {
            let open = r
                .open_question()
                .is_some_and(|q| q.id == question && q.kind == QuestionKind::Approval);
            if !open {
                return Err("That question is no longer open.".to_string());
            }
            if let Some(q) = r.questions.last_mut() {
                q.answer = Some(if yes { "yes" } else { "no" }.to_string());
            }
            let held = r.held.take().filter(|_| yes);
            if held.is_some() {
                r.state = State::Working;
            } else {
                r.state = State::Done;
                r.answer = Some("The owner said no. Nothing was changed.".to_string());
            }
            Ok(held)
        })?;
        if let Some(call) = held {
            // The owner said yes to what this agent asked, so it stays the agent's change.
            let agent = match view.origin {
                Requester::Agent(name) => name,
                _ => AgentName::default(),
            };
            let done = carry_out(self, agent, &call);
            self.request_update(id, |r| {
                match done {
                    Ok((text, history)) => {
                        r.state = State::Done;
                        r.answer = Some(text);
                        r.history_id = history;
                    }
                    Err(e) => {
                        r.state = State::Failed;
                        r.error = Some(Failure {
                            kind: e.kind.to_string(),
                            message: e.message,
                        });
                    }
                }
                Ok(())
            })?;
        }
        self.request(id).map(Some)
    }

    /// A held call is asked for again, never continued: the Assistant has no part in it.
    pub(crate) fn refuse_direct_continue(&self, id: i64) -> Result<()> {
        if is_direct(&self.request_store()?.get(id)?) {
            return Err("Ask for it again; this one cannot be continued.".to_string());
        }
        Ok(())
    }
}
