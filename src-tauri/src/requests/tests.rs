//! The queue with a scripted model and a temporary home.

use std::sync::Arc;
use std::time::Duration;

use end_time::EntryPatch;
use serde_json::{Value, json};

use super::*;
use crate::ai::model::{Player, Reply, Scripted, Turn};
use crate::engine::testutil::Events;
use crate::engine::{Caller, Engine};

pub(crate) struct Home {
    pub dir: tempfile::TempDir,
    pub engine: Engine,
    pub model: Arc<Scripted>,
}

/// An engine over `dir` whose model gives these replies.
pub(crate) fn open(dir: tempfile::TempDir, model: Scripted) -> Home {
    let model = Arc::new(model);
    let engine = Engine::with_model(
        dir.path().to_path_buf(),
        Arc::new(Events::default()),
        Arc::new(|_| Err(std::io::ErrorKind::NotFound.into())),
        model.clone(),
    );
    Home { dir, engine, model }
}

pub(crate) fn home(replies: Vec<Reply>) -> Home {
    open(
        tempfile::tempdir().unwrap(),
        Scripted::with(replies.into_iter().map(Ok).collect()),
    )
}

/// The program closed and opened again.
fn reopened(home: Home, replies: Vec<Reply>) -> Home {
    let Home { dir, engine, .. } = home;
    drop(engine);
    open(dir, Scripted::with(replies.into_iter().map(Ok).collect()))
}

pub(crate) fn ask(engine: &Engine, text: &str) -> i64 {
    engine
        .request_submit(NewRequest {
            text: text.to_string(),
            ..NewRequest::default()
        })
        .unwrap()
        .id
}

/// Run until nothing waits.
pub(crate) async fn run_all(engine: &Engine) {
    while engine.run_next_request().await.unwrap().is_some() {}
}

fn tools(calls: &[(&str, Value)], text: &str) -> Reply {
    Reply::Tools(
        calls
            .iter()
            .map(|(n, a)| (n.to_string(), a.clone()))
            .collect(),
        text.to_string(),
    )
}

fn state(engine: &Engine, id: i64) -> State {
    engine.request(id).unwrap().state
}

fn entries(engine: &Engine) -> Vec<end_time::Entry> {
    engine.entries(0, i64::MAX, None).unwrap()
}

fn entry(engine: &Engine, description: &str) -> i64 {
    engine
        .entry_add(
            Caller::VIEWER,
            1_700_000_000_000,
            1_700_000_600_000,
            None,
            description.into(),
            vec![],
        )
        .unwrap()
        .id
}

#[tokio::test]
async fn requests_run_in_order_and_a_review_does_not_hold_up_the_next() {
    let h = home(vec![
        tools(
            &[("project_create", json!({ "name": "First" }))],
            "Planned.",
        ),
        tools(&[("project_create", json!({ "name": "Second" }))], "Added."),
    ]);
    let first = h
        .engine
        .request_submit(NewRequest {
            text: "Add First".into(),
            options: Options {
                check_first: true,
                preset: None,
            },
            ..NewRequest::default()
        })
        .unwrap()
        .id;
    let second = ask(&h.engine, "Add Second");
    assert_eq!(state(&h.engine, second), State::Waiting);
    run_all(&h.engine).await;
    assert_eq!(h.model.asked(0).messages[0].1, "Add First");
    assert_eq!(h.model.asked(1).messages[0].1, "Add Second");
    assert_eq!(state(&h.engine, first), State::NeedsReview);
    assert_eq!(state(&h.engine, second), State::Done);
    let names: Vec<_> = h
        .engine
        .projects(true)
        .unwrap()
        .into_iter()
        .map(|p| p.name)
        .collect();
    assert_eq!(names, ["Second"], "a review changes nothing by itself");

    // The review survives closing, and applying it makes the change under the request.
    let h = reopened(h, vec![]);
    let view = h.engine.request(first).unwrap();
    assert_eq!(view.state, State::NeedsReview);
    let review = view.review.unwrap();
    assert_eq!(review.data[0]["summary"], "Add the project First");
    h.engine.request_review(first, true).unwrap();
    run_all(&h.engine).await;
    let view = h.engine.request(first).unwrap();
    assert_eq!(view.state, State::Done);
    assert_eq!(view.answer.unwrap(), "Made 1 of 1 reviewed changes.");
    assert_eq!(h.engine.projects(true).unwrap().len(), 2);
    let changes = h.engine.history_request(view.history_id.unwrap()).unwrap();
    assert_eq!(changes.len(), 1);
}

#[tokio::test]
async fn requests_a_discarded_review_changes_nothing() {
    let h = home(vec![tools(&[("timer_start", json!({}))], "Would start.")]);
    let id = h
        .engine
        .request_submit(NewRequest {
            text: "Start".into(),
            options: Options {
                check_first: true,
                preset: None,
            },
            ..NewRequest::default()
        })
        .unwrap()
        .id;
    run_all(&h.engine).await;
    let view = h.engine.request_review(id, false).unwrap();
    assert_eq!(view.state, State::Done);
    assert!(entries(&h.engine).is_empty());
    assert!(h.engine.request_review(id, true).is_err());
}

#[tokio::test]
async fn requests_a_question_is_kept_over_a_restart_and_answered() {
    let question = json!({ "question": "Which project?", "kind": "choice",
                           "options": ["A", "B"] });
    let h = home(vec![tools(&[("ask_user", question)], "ignored")]);
    let id = ask(&h.engine, "Start a timer");
    run_all(&h.engine).await;
    let h = reopened(h, vec![Reply::Text("Using A.".into())]);
    let view = h.engine.request(id).unwrap();
    assert_eq!(view.state, State::NeedsAnswer);
    let asked = view.question.unwrap();
    assert_eq!(
        (asked.text.as_str(), asked.options.len()),
        ("Which project?", 2)
    );
    assert!(h.engine.request_approve(id, &asked.id, true).is_err());
    h.engine.request_answer(id, &asked.id, "A").unwrap();
    run_all(&h.engine).await;
    assert_eq!(state(&h.engine, id), State::Done);
    let said = h.model.asked(0).messages[0].1.clone();
    assert!(said.contains("The user answered: A"), "{said}");
}

#[tokio::test]
async fn requests_working_at_close_are_stopped_and_continue_without_repeating() {
    let start = ("timer_start", json!({ "description": "Work" }));
    let play: Player = {
        let start = start.clone();
        Arc::new(move |results| match results.len() {
            0 => Turn::Call(start.0.into(), start.1.clone()),
            _ => Turn::Hang,
        })
    };
    let h = home(vec![Reply::Play(play)]);
    let id = ask(&h.engine, "Start a timer");
    let engine = h.engine.clone();
    let running = tokio::spawn(async move { engine.run_next_request().await });
    while h
        .engine
        .request(id)
        .unwrap()
        .progress
        .first()
        .is_none_or(|_| entries(&h.engine).is_empty())
    {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    tokio::time::sleep(Duration::from_millis(50)).await;
    // A request at work cannot be undone yet.
    let journal = h.engine.request(id).unwrap().history_id.unwrap();
    assert!(h.engine.history_undo_request(journal).is_err());
    running.abort();
    let _ = running.await;

    let second: Player = Arc::new(move |results| match results.len() {
        0 => Turn::Call(start.0.into(), start.1.clone()),
        _ => Turn::Say(results[0].content.clone()),
    });
    let h = reopened(h, vec![Reply::Play(second)]);
    let view = h.engine.request(id).unwrap();
    assert_eq!(view.state, State::Stopped);
    assert_eq!(view.reason.as_deref(), Some(CLOSED));
    assert_eq!(h.engine.history_request(journal).unwrap().len(), 1);
    h.engine.request_continue(id).unwrap();
    run_all(&h.engine).await;
    let view = h.engine.request(id).unwrap();
    assert_eq!(view.state, State::Done);
    assert!(
        view.answer
            .unwrap()
            .starts_with("Already done earlier in this request")
    );
    assert_eq!(entries(&h.engine).len(), 1);
    h.engine.history_undo_request(journal).unwrap();
    assert!(entries(&h.engine).is_empty());
}

#[tokio::test]
async fn requests_stop_ends_a_working_request_and_a_waiting_one() {
    let h = home(vec![Reply::Play(Arc::new(|_| Turn::Hang))]);
    let working = ask(&h.engine, "Think");
    let waiting = ask(&h.engine, "Later");
    let engine = h.engine.clone();
    let running = tokio::spawn(async move { engine.run_next_request().await });
    while state(&h.engine, working) != State::Working {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert!(h.engine.is_working());
    h.engine.request_stop(waiting).unwrap();
    h.engine.request_stop(working).unwrap();
    running.await.unwrap().unwrap();
    assert_eq!(state(&h.engine, working), State::Stopped);
    assert_eq!(state(&h.engine, waiting), State::Stopped);
    assert!(h.engine.run_next_request().await.unwrap().is_none());
    assert!(!h.engine.is_working());
    assert!(h.engine.request_stop(working).is_err());
}

#[tokio::test]
async fn requests_an_edit_made_by_the_user_while_working_is_kept() {
    let h = home(vec![]);
    let id = entry(&h.engine, "Draft");
    let user = h.engine.clone();
    let play: Player = Arc::new(move |results| {
        let update = |args: Value| Turn::Call("entry_update".into(), args);
        match results.len() {
            0 => Turn::Call(
                "entries".into(),
                json!({ "from": "2023-11-13", "to": "2023-11-16" }),
            ),
            1 => {
                let patch = EntryPatch {
                    description: Some("Edited by me".into()),
                    ..EntryPatch::default()
                };
                user.entry_update(id, &patch).unwrap();
                update(json!({ "id": id, "description": "By the model" }))
            }
            2 => {
                assert!(results[1].is_error);
                assert!(results[1].content.contains("Edited by me"));
                update(json!({ "id": id, "tags": ["Checked"] }))
            }
            _ => Turn::Say("Tagged.".into()),
        }
    });
    let h = open(h.dir, Scripted::with(vec![Ok(Reply::Play(play))]));
    let request = ask(&h.engine, "Tidy my entries");
    run_all(&h.engine).await;
    assert_eq!(state(&h.engine, request), State::Done);
    let entry = entries(&h.engine).remove(0);
    assert_eq!(entry.description, "Edited by me");
    assert_eq!(entry.tags, ["Checked"]);
}

#[tokio::test]
async fn requests_a_model_that_fails_is_said_and_can_be_tried_again() {
    let h = open(
        tempfile::tempdir().unwrap(),
        Scripted::with(vec![
            Err(agent_kit::models::Error::Provider(
                "The model is down.".into(),
            )),
            Ok(Reply::Text("Hello.".into())),
        ]),
    );
    assert!(h.engine.requests_ready().ready);
    let id = ask(&h.engine, "Hello");
    run_all(&h.engine).await;
    let view = h.engine.request(id).unwrap();
    assert_eq!(view.state, State::Failed);
    let error = view.error.unwrap();
    assert_eq!(
        (error.kind.as_str(), error.message.as_str()),
        ("provider", "The model is down.")
    );
    h.engine.request_continue(id).unwrap();
    run_all(&h.engine).await;
    assert_eq!(state(&h.engine, id), State::Done);
}

#[tokio::test]
async fn requests_without_a_model_are_refused_with_the_reason() {
    let mut model = Scripted::default();
    model.no_model = true;
    let h = open(tempfile::tempdir().unwrap(), model);
    let ready = h.engine.requests_ready();
    assert_eq!((ready.ready, ready.kind), (false, Some("no_model")));
    assert_eq!(
        ready.problem.as_deref(),
        Some("No model is chosen for endroll.assistant.")
    );
    let id = ask(&h.engine, "Hello");
    run_all(&h.engine).await;
    assert_eq!(state(&h.engine, id), State::Failed);
}

#[tokio::test]
async fn requests_the_runner_takes_up_what_is_submitted() {
    let h = home(vec![Reply::Text("Hi.".into())]);
    let runner = tokio::spawn(h.engine.clone().run_requests());
    tokio::time::sleep(Duration::from_millis(20)).await;
    let id = ask(&h.engine, "Hello");
    for _ in 0..400 {
        if state(&h.engine, id) == State::Done {
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert_eq!(state(&h.engine, id), State::Done);
    runner.abort();
}
