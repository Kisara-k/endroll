//! The real server on a free port over a temporary shared folder, called with the library's
//! client, on an engine with a temporary home, a scripted model and a recorder that is not there.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};

use agent_kit::AgentName;
use agent_kit::connect::protocol::Describe;
use agent_kit::connect::{AppClient, Registration};
use agent_kit::models::SecretStore;
use end_core::{Archive, NewShot, Settings};
use end_time::{NewSpan, TimeDb};
use serde_json::{Value, json};
use tempfile::TempDir;

use super::*;
use crate::ai::model::{Library, Model, Reply, Scripted};
use crate::engine::testutil::Events;
use crate::engine::{Caller, Pipe};

mod focus;

struct Fixture {
    dir: TempDir,
    engine: Engine,
    link: Link,
    shown: Arc<AtomicU32>,
    events: Arc<Events>,
}

impl Fixture {
    fn new(replies: Vec<Reply>) -> Fixture {
        let model = Scripted::with(replies.into_iter().map(Ok).collect());
        Fixture::with(tempfile::tempdir().unwrap(), Arc::new(model))
    }

    fn with(dir: TempDir, model: Arc<dyn Model>) -> Fixture {
        let pipe: Pipe = Arc::new(|_| Err(std::io::ErrorKind::NotFound.into()));
        Fixture::piped(dir, model, pipe)
    }

    fn piped(dir: TempDir, model: Arc<dyn Model>, pipe: Pipe) -> Fixture {
        Settings {
            archive_dir: dir.path().join("archive").to_string_lossy().into_owned(),
            ..Settings::default()
        }
        .save_to(&dir.path().join("settings.json"))
        .unwrap();
        let events = Arc::new(Events::default());
        let engine = Engine::with_model(dir.path().to_path_buf(), events.clone(), pipe, model);
        let shown = Arc::new(AtomicU32::new(0));
        let counted = shown.clone();
        let link = Link::new(
            engine.clone(),
            "endroll.dev",
            Some(dir.path().join("shared")),
            Arc::new(move || {
                counted.fetch_add(1, Ordering::SeqCst);
            }),
        );
        Fixture {
            dir,
            engine,
            link,
            shown,
            events,
        }
    }

    fn apps(&self) -> Apps {
        Apps::at(self.dir.path().join("shared"))
    }

    fn registration(&self) -> Option<Registration> {
        self.apps().find("endroll.dev").unwrap()
    }

    async fn client(&self) -> AppClient {
        self.link.sync().await;
        assert_eq!(self.link.failure(), None);
        AppClient::connect(&self.registration().unwrap(), "Helper")
            .await
            .unwrap()
    }

    /// One stored screenshot with an image file.
    fn shot(&self) -> i64 {
        let archive = Archive::open(&self.dir.path().join("archive")).unwrap();
        let ts = end_core::now_ms();
        let path = end_core::storage::image_rel_path(ts);
        end_core::storage::write_atomic(&archive.abs(&path), b"image").unwrap();
        archive
            .insert(&NewShot {
                ts,
                trigger: "click",
                app: "editor.exe",
                app_name: "Editor",
                title: "Secret plan",
                path: &path,
                width: 10,
                height: 10,
                bytes: 5,
                thumb: b"t",
                source: end_core::storage::Source::Monitor,
                window: 0,
            })
            .unwrap()
    }
}

/// The words of the two buttons under a request that waits for approval.
fn buttons(f: &Fixture, id: i64) -> Vec<String> {
    f.engine.request(id).unwrap().question.unwrap().options
}

async fn ok(client: &AppClient, function: &str, args: Value) -> Value {
    let result = client.call(function, args).await.unwrap();
    assert!(!result.is_error, "{function}: {}", result.content);
    serde_json::from_str(&result.content).unwrap()
}

async fn refused(client: &AppClient, function: &str, args: Value) -> Value {
    let result = client.call(function, args).await.unwrap();
    assert!(result.is_error, "{function}: {}", result.content);
    serde_json::from_str(&result.content).unwrap()
}

async fn action(client: &AppClient, name: &str, args: Value) -> Value {
    ok(client, "action", json!({ "name": name, "args": args })).await
}

async fn read(client: &AppClient, what: &str) -> Value {
    ok(client, "read", json!({ "what": what })).await
}

async fn progress(client: &AppClient, id: &Value) -> Value {
    ok(client, "progress", json!({ "request_id": id })).await
}

async fn set(client: &AppClient, key: &str, value: Value) -> Value {
    ok(
        client,
        "settings",
        json!({ "op": "set", "key": key, "value": value }),
    )
    .await
}

async fn setting(client: &AppClient, key: &str) -> Value {
    ok(client, "settings", json!({ "op": "get", "key": key })).await
}

#[test]
fn connect_a_development_home_has_its_own_name_and_shared_folder() {
    let os = |text| Some(OsStr::new(text));
    assert_eq!(profile(None, None, os("app"), false), ("endroll", None));
    assert_eq!(profile(os(""), None, os("app"), false), ("endroll", None));
    assert_eq!(
        profile(os("home"), None, os("app"), true),
        ("endroll.dev", Some(PathBuf::from("home").join("shared")))
    );
    // A debug build without a home is never the real Endroll.
    assert_eq!(
        profile(None, None, os("app"), true),
        (
            "endroll.dev",
            Some(PathBuf::from("app").join("Agentic.dev"))
        )
    );
    assert_eq!(
        profile(None, os("set"), os("app"), true),
        ("endroll.dev", None)
    );
    assert_eq!(
        profile(os("home"), os("set"), os("app"), false),
        ("endroll.dev", None)
    );
}

#[tokio::test]
async fn connect_registers_needs_the_token_and_describes_and_the_switch_removes_it() {
    let f = Fixture::new(vec![]);
    let client = f.client().await;
    let registration = f.registration().unwrap();
    assert!(f.apps().is_running(&registration).await);
    assert_eq!(client.tools().await.unwrap().len(), 9);
    let described: Describe =
        serde_json::from_value(ok(&client, "describe", json!({})).await).unwrap();
    assert!(described.app.starts_with("Endroll: "), "{}", described.app);
    assert!(described.app.contains("request"));
    for name in ["entries", "activity", "screenshots", "history", "settings"] {
        assert!(described.read.iter().any(|r| r.name == name), "{name}");
    }
    assert!(described.actions.iter().any(|a| a.name == "timer_start"));
    assert!(described.settings.iter().any(|s| s.key == "excluded_apps"));
    assert!(
        !serde_json::to_string(&described)
            .unwrap()
            .contains('\u{2014}')
    );

    let mut stranger = registration.clone();
    stranger.token = Some("wrong".into());
    assert!(AppClient::connect(&stranger, "Helper").await.is_err());

    // The owner says no: nothing is served and nothing is left to start.
    f.engine.set_agent_access(false).unwrap();
    f.link.sync().await;
    assert_eq!(f.registration(), None);
    f.engine.set_agent_access(true).unwrap();
    f.link.sync().await;
    assert!(f.registration().unwrap().token.is_some());
    // A closed program stays registered, so that an agent can start it.
    f.link.close().await;
    assert_eq!(f.registration().unwrap().pid, None);
    f.link.sync().await;
    assert_eq!(f.registration().unwrap().pid, None);
}

#[tokio::test]
async fn connect_open_keeps_the_target_until_the_window_takes_it() {
    let f = Fixture::new(vec![]);
    let client = f.client().await;
    ok(&client, "open", json!({ "what": "history" })).await;
    assert_eq!(f.shown.load(Ordering::SeqCst), 1);
    assert!(f.events.take().iter().any(|e| e.0 == "open-view"));
    let taken = lock(&f.link.pending).take().unwrap();
    assert_eq!(taken.view, "history");

    ok(
        &client,
        "open",
        json!({ "what": "item", "id": "day:2026-12-14" }),
    )
    .await;
    let taken = lock(&f.link.pending).take().unwrap();
    assert_eq!(taken.view, "screenshots");
    assert!(taken.ts.is_some());

    refused(&client, "open", json!({ "what": "item", "id": "entry:99" })).await;
    refused(&client, "open", json!({ "what": "request", "id": "99" })).await;
    assert_eq!(f.shown.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn connect_reads_what_the_window_shows() {
    let f = Fixture::new(vec![]);
    let now = end_core::now_ms();
    let db = TimeDb::open(&f.dir.path().join("time.db")).unwrap();
    let span = db
        .span_open(&NewSpan {
            start_ts: now - 60_000,
            app: "editor.exe".into(),
            app_name: "Editor".into(),
            title: "Secret plan".into(),
            ..Default::default()
        })
        .unwrap();
    db.span_touch(span, now).unwrap();
    f.engine
        .entry_add(
            Caller::VIEWER,
            now - 60_000,
            now,
            None,
            "Planning".into(),
            vec![],
        )
        .unwrap();
    let mut settings = f.engine.settings().unwrap();
    settings.excluded_apps = vec!["keepass.exe".into()];
    f.engine.save_settings(settings).unwrap();
    let shot = f.shot();
    let client = f.client().await;

    // The range starts yesterday, in case the test runs just after midnight.
    let day = |ms| read::stamp(ms)[..10].to_string();
    let range = format!("{}..{}", day(now - 60_000), day(now));
    let ranged = |what: &str| json!({ "what": what, "query": range });
    let entries = ok(&client, "read", ranged("entries")).await;
    assert_eq!(entries["items"][0]["description"], "Planning");
    assert_eq!(entries["totals_ms"]["user_ms"], 60_000);
    let activity = ok(&client, "read", ranged("activity")).await;
    assert_eq!(activity["items"][0]["title"], "Secret plan");
    let report = ok(&client, "read", ranged("report")).await;
    assert_eq!(report["totals_ms"]["active_ms"], 60_000);

    let shots = read(&client, "screenshots").await;
    assert_eq!(shots["items"][0]["id"], shot);
    assert_eq!(shots["items"][0]["title"], "Secret plan");
    let file = shots["items"][0]["file"].as_str().unwrap();
    assert_eq!(std::fs::read(file).unwrap(), b"image");

    assert_eq!(
        setting(&client, "excluded_apps").await,
        json!(["keepass.exe"])
    );
    for what in [
        "status",
        "projects",
        "tags",
        "rules",
        "assignments",
        "activity_summary",
        "daily_totals",
        "suggestions",
        "settings",
        "requests",
        "history",
    ] {
        read(&client, what).await;
    }
    let gone = refused(&client, "read", json!({ "what": "countdowns" })).await;
    assert_eq!(gone["kind"], "unavailable");
}

#[tokio::test]
async fn connect_a_timer_is_recorded_as_hers_and_can_be_undone() {
    let f = Fixture::new(vec![]);
    let client = f.client().await;
    let started = action(&client, "timer_start", json!({ "description": "Review" })).await;
    assert_eq!(started["created_by"], "Helper");
    let stopped = action(&client, "timer_stop", json!({})).await;
    assert!(stopped["end"].is_string(), "{stopped}");

    let history = ok(&client, "history", json!({ "op": "list" })).await;
    let newest = &history["items"][0];
    assert_eq!(newest["who"]["name"], "Helper", "{history}");
    ok(
        &client,
        "history",
        json!({ "op": "undo_change", "id": newest["change_id"] }),
    )
    .await;
    assert_eq!(f.engine.running().unwrap().len(), 1);
}

#[tokio::test]
async fn connect_the_sort_workflow_queues_sort_activity_as_hers() {
    let unsure = json!({ "groups": [{ "id": 1, "project_id": null, "sure": false }] });
    let f = Fixture::new(vec![Reply::Structured(unsure)]);
    f.engine.project_create("Endroll", None).unwrap();
    let db = TimeDb::open(&f.dir.path().join("time.db")).unwrap();
    let start = chrono::NaiveDateTime::parse_from_str("2026-12-14 09:00", "%Y-%m-%d %H:%M")
        .unwrap()
        .and_local_timezone(chrono::Local)
        .unwrap()
        .timestamp_millis();
    let span = db
        .span_open(&NewSpan {
            start_ts: start,
            app: "editor.exe".into(),
            app_name: "Editor".into(),
            title: "plan.txt".into(),
            ..Default::default()
        })
        .unwrap();
    db.span_touch(span, start + 600_000).unwrap();
    let client = f.client().await;
    let described: Describe =
        serde_json::from_value(ok(&client, "describe", json!({})).await).unwrap();
    assert_eq!(described.workflows[0].name, "sort_activity");
    let input = json!({ "from": "2026-12-14", "to": "2026-12-15" });
    let call = json!({ "name": "sort_activity", "input": input });

    // Titles are off until the owner allows them.
    let refusal = refused(&client, "workflow", call.clone()).await;
    assert_eq!(refusal["kind"], "invalid");
    assert!(f.engine.requests(10).unwrap().is_empty());
    let other = json!({ "name": "tidy", "input": {} });
    assert_eq!(
        refused(&client, "workflow", other).await["kind"],
        "not_found"
    );

    let mut settings = f.engine.settings().unwrap();
    settings.ai_window_titles = Some(true);
    f.engine.save_settings(settings).unwrap();
    let accepted = ok(&client, "workflow", call).await;
    let id = accepted["request_id"].as_str().unwrap().parse().unwrap();
    let saved = f.engine.request(id).unwrap();
    assert_eq!(
        saved.origin,
        crate::requests::Requester::Agent(AgentName::new("Helper"))
    );
    assert!(saved.text.starts_with("Sort activity, "), "{}", saved.text);

    // What it was not sure about waits, and the summary says what Sort activity said.
    f.engine.run_next_request().await.unwrap();
    let now = progress(&client, &accepted["request_id"]).await;
    assert_eq!(now["state"], "review_ready", "{now}");
    assert_eq!(now["summary"], now["result"]);
}

#[tokio::test]
async fn connect_a_handed_over_request_is_followed_to_done() {
    let add = json!({ "start": "2026-12-14 09:00", "end": "2026-12-14 10:00",
                      "description": "Meeting" });
    let f = Fixture::new(vec![Reply::Tools(
        vec![("entry_add".to_string(), add)],
        "Added the meeting.".to_string(),
    )]);
    tokio::spawn(f.engine.clone().run_requests());
    let client = f.client().await;
    let accepted = ok(
        &client,
        "request",
        json!({ "text": "Fix last week's timesheet", "user_words": "fix my timesheet" }),
    )
    .await;
    let id = accepted["request_id"].clone();
    let mut now = progress(&client, &id).await;
    for _ in 0..20 {
        if now["state"] == "done" {
            break;
        }
        now = ok(
            &client,
            "progress",
            json!({ "request_id": id, "wait_ms": 500 }),
        )
        .await;
    }
    assert_eq!(now["state"], "done", "{now}");
    assert_eq!(now["result"], "Added the meeting.");
    assert_eq!(now["changes"], 1);
    let saved = f
        .engine
        .request(id.as_str().unwrap().parse().unwrap())
        .unwrap();
    assert_eq!(
        saved.origin,
        crate::requests::Requester::Agent(AgentName::new("Helper"))
    );
    let listed = ok(
        &client,
        "history",
        json!({ "op": "list", "request_id": id }),
    )
    .await;
    assert_eq!(listed["items"].as_array().unwrap().len(), 1);
    ok(
        &client,
        "history",
        json!({ "op": "undo_request", "request_id": id }),
    )
    .await;
    assert!(f.engine.entries(0, i64::MAX, None).unwrap().is_empty());
}

#[tokio::test]
async fn connect_a_setting_is_changed_and_undone_and_the_switches_are_refused() {
    let f = Fixture::new(vec![]);
    let client = f.client().await;
    let changed = set(&client, "quality", json!(55)).await;
    assert_eq!(
        (&changed["before"], &changed["after"]),
        (&json!(80), &json!(55))
    );
    ok(
        &client,
        "history",
        json!({ "op": "undo_change", "id": changed["change_id"] }),
    )
    .await;
    assert_eq!(f.engine.settings().unwrap().quality, 80);

    let before = f.engine.settings().unwrap();
    for (key, value) in [
        ("excluded_apps", json!([])),
        ("agent_window_titles", json!(true)),
        ("ai_window_titles", json!(true)),
        ("agent_access", json!(false)),
    ] {
        let refusal = refused(
            &client,
            "settings",
            json!({ "op": "set", "key": key, "value": value }),
        )
        .await;
        assert_eq!(refusal["kind"], "invalid", "{key}");
    }
    for (key, value) in [
        ("keyboard_mode", json!("telepathy")),
        ("countdown", json!({ "left_click": "explode" })),
        ("quality", json!("high")),
    ] {
        refused(
            &client,
            "settings",
            json!({ "op": "set", "key": key, "value": value }),
        )
        .await;
    }
    assert_eq!(f.engine.settings().unwrap(), before);
    assert_eq!(f.engine.agent_access(), Ok(true));

    // Nor does an undo of its own put a privacy switch back.
    let mut settings = before;
    settings.agent_window_titles = true;
    f.engine.save_settings(settings).unwrap();
    let history = ok(&client, "history", json!({ "op": "list" })).await;
    let id = history["items"][0]["change_id"].clone();
    refused(&client, "history", json!({ "op": "undo_change", "id": id })).await;
    assert!(f.engine.settings().unwrap().agent_window_titles);
}

#[tokio::test]
async fn connect_lowering_how_long_things_are_kept_waits_for_the_owner() {
    let f = Fixture::new(vec![]);
    let client = f.client().await;
    let waits = set(&client, "retention_days", json!(30)).await;
    assert_eq!(waits["state"], "needs_approval");
    assert_eq!(f.engine.settings().unwrap().retention_days, 0);
    let id = waits["request_id"].as_str().unwrap().parse().unwrap();
    assert_eq!(
        buttons(&f, id),
        ["Keep the current limit", "Lower the limit"]
    );
    f.engine.request_approve(id, "q1", true).unwrap();
    assert_eq!(f.engine.settings().unwrap().retention_days, 30);
    // Keeping longer deletes nothing.
    assert_eq!(set(&client, "retention_days", json!(60)).await["after"], 60);
}

#[tokio::test]
async fn connect_a_screenshot_deletion_waits_for_the_owner() {
    let f = Fixture::new(vec![]);
    let shot = f.shot();
    let client = f.client().await;
    let waits = action(&client, "delete_screenshot", json!({ "id": shot })).await;
    assert_eq!(waits["state"], "needs_approval");
    let id = waits["request_id"].clone();
    assert_eq!(progress(&client, &id).await["state"], "needs_approval");
    let refusal = refused(
        &client,
        "progress",
        json!({ "request_id": id, "answer": { "question_id": "q1", "text": "yes" } }),
    )
    .await;
    assert_eq!(refusal["kind"], "needs_approval");
    assert_eq!(read(&client, "screenshots").await["items"][0]["id"], shot);

    // The owner's yes in the window.
    let number = id.as_str().unwrap().parse().unwrap();
    assert_eq!(buttons(&f, number), ["Keep it", "Delete it"]);
    f.engine.request_approve(number, "q1", true).unwrap();
    assert_eq!(progress(&client, &id).await["state"], "done");
    assert!(
        read(&client, "screenshots").await["items"]
            .as_array()
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn connect_more_than_five_deletions_wait_and_a_no_keeps_everything() {
    let f = Fixture::new(vec![]);
    let client = f.client().await;
    let ids: Vec<i64> = (0..12)
        .map(|i| {
            let start = i * 1_000_000;
            f.engine
                .entry_add(
                    Caller::VIEWER,
                    start,
                    start + 60_000,
                    None,
                    String::new(),
                    vec![],
                )
                .unwrap()
                .id
        })
        .collect();
    let count = || f.engine.entries(0, i64::MAX, None).unwrap().len();
    assert_eq!(
        action(&client, "entry_delete", json!({ "ids": ids[..5] })).await["deleted"],
        5
    );
    let waits = action(&client, "entry_delete", json!({ "ids": ids[5..] })).await;
    assert_eq!(waits["state"], "needs_approval");
    assert_eq!(count(), 7);
    let id = waits["request_id"].as_str().unwrap().parse().unwrap();
    f.engine.request_approve(id, "q1", false).unwrap();
    assert_eq!(count(), 7);
    // Nothing of it can be handed to the Assistant afterwards.
    f.engine.request_stop(id).unwrap_err();
    f.engine.request_continue(id).unwrap_err();

    let waits = action(&client, "entry_delete", json!({ "ids": ids[5..] })).await;
    let id = waits["request_id"].as_str().unwrap().parse().unwrap();
    f.engine.request_approve(id, "q1", true).unwrap();
    assert_eq!(count(), 0);
    let done = f.engine.request(id).unwrap();
    assert_eq!(done.answer.as_deref(), Some("Deleted 7."));
    f.engine
        .history_undo_request(done.history_id.unwrap())
        .unwrap();
    assert_eq!(count(), 7);
}

#[derive(Default)]
struct Memory(Mutex<HashMap<String, String>>);

impl SecretStore for Memory {
    fn get(&self, account: &str) -> agent_kit::models::Result<Option<String>> {
        Ok(self.0.lock().unwrap().get(account).cloned())
    }
    fn set(&self, account: &str, value: &str) -> agent_kit::models::Result<()> {
        self.0.lock().unwrap().insert(account.into(), value.into());
        Ok(())
    }
    fn delete(&self, account: &str) -> agent_kit::models::Result<()> {
        self.0.lock().unwrap().remove(account);
        Ok(())
    }
}

#[tokio::test]
async fn connect_the_preset_of_a_task_is_a_setting() {
    let dir = tempfile::tempdir().unwrap();
    let model = Library::with(dir.path().join("models"), Arc::new(Memory::default()));
    let f = Fixture::with(dir, Arc::new(model));
    let client = f.client().await;
    let key = "preset.endroll.assistant";
    assert_eq!(setting(&client, key).await, "standard");
    let changed = set(&client, key, json!("deep")).await;
    assert_eq!(setting(&client, key).await, "deep");
    ok(
        &client,
        "history",
        json!({ "op": "undo_change", "id": changed["change_id"] }),
    )
    .await;
    assert_eq!(setting(&client, key).await, "standard");
}
