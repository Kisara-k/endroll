//! The focus suite over the connection, with a stand-in for the recorder that carries the pipe's
//! actions out on the same temporary record.

use std::path::Path;
use std::sync::Mutex;

use end_core::focus::{CurrentSession, FocusAction, FocusStatus, PauseKind, SessionStatus};
use end_core::ipc::{Request, Response, Status};
use end_time::{Actor, Exclusions, StartedBy};

use super::*;
use crate::link::focus::{Hidden, for_assistant};

fn carry_out(
    db: &TimeDb,
    session: Option<i64>,
    change: FocusAction,
) -> end_time::Result<FocusStatus> {
    let now = end_core::now_ms();
    let current = db.session_current()?;
    if session.is_some() && session != current.as_ref().map(|s| s.id) {
        return Err(end_time::Error::Invalid("that is not the session".into()));
    }
    let id = || {
        current
            .as_ref()
            .map(|s| s.id)
            .ok_or(end_time::Error::NotFound)
    };
    match change {
        FocusAction::Start { new } => drop(db.session_start(&new, StartedBy::default(), now)?),
        FocusAction::Pause => drop(db.session_pause(id()?, PauseKind::User, now, None)?),
        FocusAction::Resume => drop(db.session_resume(id()?, now)?),
        FocusAction::AddTime { ms } => {
            let end = current.as_ref().and_then(|s| s.ends_ts).map(|end| end + ms);
            drop(db.session_set_end(id()?, end, now)?);
        }
        FocusAction::SetEnd { ends_ts } => drop(db.session_set_end(id()?, ends_ts, now)?),
        FocusAction::End => drop(db.session_finish(id()?, SessionStatus::EndedEarly, now)?),
        FocusAction::Edit { patch } => drop(db.session_edit(id()?, &patch, now)?),
        FocusAction::Goal { change } => drop(db.session_goal(id()?, &change, now)?),
        _ => return Err(end_time::Error::Invalid("not in this stand-in".into())),
    }
    Ok(FocusStatus {
        current: db.session_current()?.map(|session| CurrentSession {
            left_ms: session.left_at(now),
            focused_ms: session.focused_at(now),
            session,
            project: None,
            list: None,
            break_due_ts: None,
        }),
        ..FocusStatus::default()
    })
}

fn recorder(home: &Path) -> Pipe {
    let db = Mutex::new(home.join("time.db"));
    Arc::new(move |request| {
        let path = db.lock().unwrap();
        let mut status: Status = serde_json::from_value(json!({
            "pid": 1, "version": "0", "paused": false, "suspended": false, "started_ts": 0,
            "archive_dir": "", "counters": { "captured": 0, "stored": 0, "duplicates": 0,
            "dropped": 0, "excluded": 0, "errors": 0, "clicks": 0, "drags": 0, "wheel": 0,
            "touchpad_scrolls": 0, "touchpad_reports": 0, "typing_keys": 0, "action_keys": 0,
            "shortcuts": 0, "window_changes": 0 },
        }))
        .unwrap();
        if let Request::Focus {
            session,
            by,
            change,
        } = request
        {
            let db = TimeDb::open(&path).unwrap();
            if let Some(by) = by {
                db.set_actor(Actor::agent(&by));
            }
            match carry_out(&db, session, change) {
                Ok(focus) => status.focus = focus,
                Err(e) => {
                    return Ok(Response::Error {
                        message: e.to_string(),
                    });
                }
            }
        }
        Ok(Response::Ok { status })
    })
}

fn fixture(dir: TempDir) -> Fixture {
    let pipe = recorder(dir.path());
    Fixture::piped(dir, Arc::new(Scripted::with(Vec::new())), pipe)
}

async fn query(client: &AppClient, what: &str, query: &str) -> Value {
    ok(client, "read", json!({ "what": what, "query": query })).await["items"].clone()
}

#[tokio::test]
async fn connect_focus_a_session_is_planned_run_and_read_once_by_number() {
    let f = fixture(tempfile::tempdir().unwrap());
    let client = f.client().await;
    let described: Describe =
        serde_json::from_value(ok(&client, "describe", json!({})).await).unwrap();
    assert!(described.read.iter().any(|r| r.name == "focus_sessions"));
    assert!(described.actions.iter().any(|a| a.name == "schedule_skip"));
    let words = serde_json::to_string(&(described.read, described.actions)).unwrap();
    assert!(!words.contains('\u{2014}'));

    let planned = action(
        &client,
        "schedule_create",
        json!({ "name": "Morning", "weekdays": ["mon", "tue", "wed", "thu", "fri", "sat", "sun"],
                "start": "08:30", "planned_ms": 1_500_000, "intention": "Write",
                "reference": { "source": "franziska", "id": "p1" } }),
    )
    .await;
    assert_eq!(planned["start"], "08:30");
    assert_eq!(planned["created_by"], "Helper");
    let plan_id = planned["id"].clone();
    let renamed = action(
        &client,
        "schedule_update",
        json!({ "id": plan_id, "name": "Early", "checkin_every_ms": 600_000 }),
    )
    .await;
    assert_eq!(renamed["name"], "Early");
    assert_eq!(renamed["session"]["intention"], "Write");
    assert_eq!(renamed["weekdays"][0], "mon");
    let next = read(&client, "focus_schedules").await["items"][0]["next"].clone();
    let day = &next.as_str().unwrap()[..10];
    action(
        &client,
        "schedule_skip",
        json!({ "id": plan_id, "day": day }),
    )
    .await;
    let plans = read(&client, "focus_schedules").await;
    assert!(plans["items"][0]["skipped_day"].is_number(), "{plans}");

    let started = action(
        &client,
        "focus_start",
        json!({ "planned_ms": 1_500_000, "intention": "Draft", "goals": ["Outline"],
                "reference": { "source": "franziska", "id": "s1" } }),
    )
    .await;
    let session = &started["current"]["session"];
    assert_eq!(session["reference"]["id"], "s1");
    assert_eq!(session["created_by"], "Helper");
    let id = session["id"].clone();
    action(
        &client,
        "focus_edit",
        json!({ "intention": "Draft the text" }),
    )
    .await;
    action(
        &client,
        "focus_control",
        json!({ "do": "add_time", "ms": 60_000 }),
    )
    .await;
    let endless = action(
        &client,
        "focus_control",
        json!({ "do": "set_end", "end": "none" }),
    )
    .await;
    assert!(endless.is_object());
    action(
        &client,
        "focus_goal",
        json!({ "do": "add", "text": "Send it" }),
    )
    .await;
    let goal = session["goals"][0]["id"].clone();
    action(
        &client,
        "focus_goal",
        json!({ "do": "done", "id": goal, "done": true }),
    )
    .await;
    action(&client, "focus_control", json!({ "do": "pause" })).await;
    let paused = read(&client, "focus").await;
    assert_eq!(paused["recorder_running"], true);
    action(
        &client,
        "focus_control",
        json!({ "do": "resume", "session": id }),
    )
    .await;
    action(&client, "focus_control", json!({ "do": "end" })).await;

    let all = read(&client, "focus_sessions").await;
    assert_eq!(all["last_no"], all["items"][0]["finish_no"], "{all}");
    let first = query(&client, "focus_sessions", "after:0").await;
    assert_eq!(first.as_array().unwrap().len(), 1, "{first}");
    assert_eq!(first[0]["intention"], "Draft the text");
    assert_eq!(first[0]["goals"].as_array().unwrap().len(), 2);
    assert_eq!(first[0]["summary"]["goals_done"], 1);
    assert_eq!(first[0]["reference"]["source"], "franziska");
    let number = first[0]["finish_no"].as_i64().unwrap();

    // A finished session is corrected in the record.
    let corrected = action(
        &client,
        "focus_edit",
        json!({ "session": id, "intention": "Text", "break_ms": 300_000 }),
    )
    .await;
    assert_eq!(corrected["intention"], "Text");

    f.link.close().await;
    let f = fixture(f.dir);
    let client = f.client().await;
    let none = query(&client, "focus_sessions", &format!("after:{number}")).await;
    assert!(none.as_array().unwrap().is_empty(), "{none}");
    action(&client, "focus_start", json!({ "intention": "Next" })).await;
    action(&client, "focus_control", json!({ "do": "end" })).await;
    let next = query(&client, "focus_sessions", &format!("after:{number}")).await;
    assert_eq!(next.as_array().unwrap().len(), 1, "{next}");
    assert_eq!(next[0]["intention"], "Next");

    action(&client, "schedule_delete", json!({ "id": plan_id })).await;
    let wrong = refused(
        &client,
        "action",
        json!({ "name": "focus_start", "args": { "minutes": 25 } }),
    )
    .await;
    assert_eq!(wrong["kind"], "invalid", "{wrong}");
}

#[tokio::test]
async fn connect_todo_changes_are_read_once_by_number_with_time_and_deletions() {
    let f = fixture(tempfile::tempdir().unwrap());
    let client = f.client().await;
    let first = action(
        &client,
        "todo_create",
        json!({ "title": "Taxes", "reference": { "source": "franziska", "id": "t1" } }),
    )
    .await;
    let second = action(&client, "todo_create", json!({ "title": "Mail" })).await;
    let after = second["change_no"].as_i64().unwrap();
    let changes = |n: i64| format!("after:{n}");

    f.engine
        .todo_timer_start(Caller::VIEWER, first["id"].as_i64().unwrap())
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(5));
    f.engine.timer_stop().unwrap();
    action(
        &client,
        "todo_update",
        json!({ "id": first["id"], "done": true }),
    )
    .await;
    action(&client, "todo_delete", json!({ "id": second["id"] })).await;
    let changed = query(&client, "todos", &changes(after)).await;
    let brief: Vec<_> = changed
        .as_array()
        .unwrap()
        .iter()
        .map(|t| (t["title"].clone(), t["deleted_ts"].is_null()))
        .collect();
    assert_eq!(brief, [(json!("Taxes"), true), (json!("Mail"), false)]);
    assert!(changed[0]["tracked_ms"].as_i64().unwrap() > 0);
    let listed = read(&client, "todos").await;
    assert_eq!(listed["items"].as_array().unwrap().len(), 1);
    let gone = refused(
        &client,
        "action",
        json!({ "name": "todo_delete", "args": { "id": second["id"] } }),
    )
    .await;
    assert_eq!(gone["kind"], "not_found");

    let seen = changed[1]["change_no"].as_i64().unwrap();
    let history = read(&client, "history").await;
    ok(
        &client,
        "history",
        json!({ "op": "undo_change", "id": history["items"][0]["change_id"] }),
    )
    .await;
    let back = query(&client, "todos", &changes(seen)).await;
    assert_eq!(back[0]["title"], "Mail");
    assert!(back[0]["deleted_ts"].is_null());
}

#[tokio::test]
async fn connect_focus_names_are_hidden_from_endrolls_ai_only() {
    let f = fixture(tempfile::tempdir().unwrap());
    let client = f.client().await;
    action(
        &client,
        "block_list_create",
        json!({ "name": "Play", "items": [{ "kind": "app", "pattern": "game.exe" },
                { "kind": "site", "pattern": "video.example/shorts" }] }),
    )
    .await;
    action(
        &client,
        "time_goal_create",
        json!({ "direction": "at_most", "ms": 60_000, "per": "day", "field": "site",
                "value": "secret.example" }),
    )
    .await;

    // Titles pass the connection whatever the switches say.
    let lists = read(&client, "block_lists").await.to_string();
    assert!(lists.contains("game.exe") && lists.contains("video.example"));
    let goals = read(&client, "time_goals").await.to_string();
    assert!(goals.contains("secret.example"));

    let mut hidden = Hidden {
        titles: false,
        excluded: Exclusions {
            sites: vec!["secret.example".into()],
            ..Exclusions::default()
        },
    };
    let ai = |hidden: &Hidden, what: &str| {
        for_assistant(&f.engine, what, &json!({}), hidden)
            .unwrap()
            .to_string()
    };
    let text = ai(&hidden, "block_lists") + &ai(&hidden, "time_goals");
    for name in ["game.exe", "video.example", "secret.example"] {
        assert!(!text.contains(name), "{name}: {text}");
    }
    // New items do not throw out the ones it cannot read.
    let id = f.engine.block_lists().unwrap();
    let id = id.iter().find(|l| l.name == "Play").unwrap().id;
    let changed = for_assistant(
        &f.engine,
        "block_list_update",
        &json!({ "id": id, "items": [] }),
        &hidden,
    )
    .unwrap();
    assert_eq!(changed["hidden"], 2, "{changed}");

    hidden.titles = true;
    let text = ai(&hidden, "block_lists") + &ai(&hidden, "time_goals");
    assert!(text.contains("game.exe") && text.contains("video.example"));
    assert!(!text.contains("secret.example"), "excluded: {text}");
}
