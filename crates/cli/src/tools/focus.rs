//! Focus session tools, and what the other tools of the focus suite share with them. The recorder
//! owns a running session, so changes to it go over the control pipe; finished ones are read and
//! corrected in the time record.

use end_core::block::{app_name, clean_item};
use end_core::focus::{
    BlockItem, CheckinAnswer, FocusAction, FocusOptions, FocusStatus, GoalChange, ItemKind,
    NewGoal, NewSession, Reference, Session, SessionEvent, SessionFilter, SessionPatch,
    SessionSummary, Subject,
};
use end_core::ipc::Request;
use end_core::settings::Settings;
use end_time::{Exclusions, TimeDb};
use serde_json::{Map, Value, json};

use super::{
    Args, Ctx, Projects, Recorder, Tool, ToolError, ToolResult, arg, bool_arg, boolean, created_by,
    fail, int_arg, integer, limit_arg, limit_prop, obj, put_duration, put_time, req_int, req_str,
    schema, str_arg, text, time, time_arg,
};

/// Said when nothing listens on the control pipe.
const NOT_RUNNING: &str = "The Endroll recorder is not running; focus sessions need it.";

const RECORDER_OLDER: &str = "The Endroll recorder is older than this program and does not know focus sessions; restart Endroll after updating it.";

// ----- shared by the focus suite ----------------------------------------------------------------

/// Whether an agent may read the name of an application or website: never an excluded one, and a
/// website only while window titles are shared.
pub(super) fn shown(settings: &Settings, kind: ItemKind, name: &str) -> bool {
    let excluded = Exclusions::from(settings);
    match kind {
        ItemKind::App => !excluded.covers(name, "", ""),
        ItemKind::Site => {
            let host = name.split('/').next().unwrap_or_default();
            settings.agent_window_titles && !excluded.covers_site(host)
        }
    }
}

/// Tell a running recorder that the time record changed.
pub(super) fn reload(ctx: &Ctx) {
    let _ = ctx.ask_recorder(Request::Reload);
}

pub(super) fn who_prop() -> (&'static str, Value) {
    ("agent", text("Your agent name, recorded with the change."))
}

/// A length in minutes (fractions are fine) as milliseconds.
pub(super) fn minutes_arg(args: &Args, key: &str) -> Result<Option<i64>, ToolError> {
    let minutes = match arg(args, key) {
        None => return Ok(None),
        Some(Value::Number(n)) => n.as_f64(),
        Some(Value::String(s)) => s.trim().parse::<f64>().ok(),
        Some(_) => None,
    };
    match minutes {
        Some(m) if m.is_finite() && m.abs() <= 1e7 => Ok(Some((m * 60_000.0).round() as i64)),
        _ => fail(format!("\"{key}\" must be a number of minutes")),
    }
}

pub(super) fn number(description: &str) -> Value {
    json!({ "type": "number", "description": description })
}

pub(super) fn choice(values: &[&str], description: &str) -> Value {
    json!({ "type": "string", "enum": values, "description": description })
}

/// A time that may be missing: both keys are then null.
pub(super) fn put_opt_time(out: &mut Map<String, Value>, key: &str, ts: Option<i64>) {
    match ts {
        Some(ts) => put_time(out, key, ts),
        None => {
            out.insert(format!("{key}_ts"), Value::Null);
            out.insert(key.to_string(), Value::Null);
        }
    }
}

pub(super) fn put_opt_duration(out: &mut Map<String, Value>, key: &str, ms: Option<i64>) {
    match ms {
        Some(ms) => put_duration(out, key, ms),
        None => {
            out.insert(format!("{key}_ms"), Value::Null);
            out.insert(key.to_string(), Value::Null);
        }
    }
}

/// An object argument with only the known keys.
pub(super) fn known_keys<'a>(
    value: &'a Value,
    what: &str,
    keys: &[&str],
) -> Result<&'a Map<String, Value>, ToolError> {
    match value.as_object() {
        Some(map) if map.keys().all(|k| keys.contains(&k.as_str())) => Ok(map),
        _ => fail(format!(
            "{what} must be an object with only: {}",
            keys.join(", ")
        )),
    }
}

/// The word that clears a field.
pub(super) fn is_none_word(value: &Value) -> bool {
    value
        .as_str()
        .is_some_and(|s| s.trim().eq_ignore_ascii_case("none"))
}

pub(super) fn reference_schema() -> Value {
    json!({
        "type": ["object", "string"],
        "properties": { "source": { "type": "string" }, "id": { "type": "string" } },
        "additionalProperties": false,
        "description": "Your own id for it, {\"source\": \"<your name>\", \"id\": \"<id>\"}; \"none\" removes it.",
    })
}

/// `None`: not given. `Some(None)`: "none".
pub(super) fn reference_arg(args: &Args) -> Result<Option<Option<Reference>>, ToolError> {
    let Some(value) = arg(args, "reference") else {
        return Ok(None);
    };
    if is_none_word(value) {
        return Ok(Some(None));
    }
    let map = known_keys(value, "\"reference\"", &["source", "id"])?;
    let part = |key: &str| match map.get(key).and_then(Value::as_str) {
        Some(s) => Ok(s.to_string()),
        None => fail(format!("\"reference\" needs the text \"{key}\"")),
    };
    Ok(Some(Some(Reference {
        source: part("source")?,
        id: part("id")?,
    })))
}

/// `None`: not given. `Some(None)`: "none".
pub(super) fn project_change(db: &TimeDb, args: &Args) -> Result<Option<Option<i64>>, ToolError> {
    match arg(args, "project") {
        None => Ok(None),
        Some(v) if is_none_word(v) => Ok(Some(None)),
        Some(v) => Ok(Some(Some(Projects::load(db)?.find(v)?.id))),
    }
}

/// The block or allow list a name or id stands for.
fn list_id(db: &TimeDb, value: &Value) -> Result<i64, ToolError> {
    let lists = db.block_lists()?;
    let id = value
        .as_i64()
        .or_else(|| value.as_str().and_then(|s| s.trim().parse().ok()));
    let name = value.as_str().map(|s| s.trim().to_lowercase());
    let found = lists
        .iter()
        .find(|l| name.as_ref().is_some_and(|n| l.name.to_lowercase() == *n))
        .or_else(|| lists.iter().find(|l| Some(l.id) == id));
    match found {
        Some(l) => Ok(l.id),
        None => fail(format!(
            "no list {value}; block_lists shows the lists and their ids"
        )),
    }
}

// ----- what a session is made of ----------------------------------------------------------------

/// The arguments about the list, breaks and check-ins.
const OPTION_KEYS: [&str; 4] = [
    "list",
    "break_every_minutes",
    "break_minutes",
    "checkin_every_minutes",
];

fn option_props() -> Vec<(&'static str, Value)> {
    vec![
        (
            "list",
            json!({ "type": ["string", "integer"], "description": "Block or allow list by name or id (see block_lists); \"none\" for no list." }),
        ),
        (
            "break_every_minutes",
            number("Suggest a break after this many minutes of work; 0 for none."),
        ),
        (
            "break_minutes",
            number("Length of a break in minutes; 0 for the default."),
        ),
        (
            "checkin_every_minutes",
            number("Ask \"still on track?\" every this many minutes; 0 for none."),
        ),
    ]
}

fn options_given(args: &Args) -> bool {
    OPTION_KEYS.iter().any(|k| arg(args, k).is_some())
}

/// Put the given options over `options`.
fn apply_options(db: &TimeDb, args: &Args, options: &mut FocusOptions) -> Result<(), ToolError> {
    if let Some(v) = arg(args, "list") {
        options.list_id = if is_none_word(v) {
            None
        } else {
            Some(list_id(db, v)?)
        };
    }
    for (key, field) in [
        ("break_every_minutes", &mut options.break_every_ms),
        ("break_minutes", &mut options.break_ms),
        ("checkin_every_minutes", &mut options.checkin_every_ms),
    ] {
        if let Some(ms) = minutes_arg(args, key)? {
            *field = (ms != 0).then_some(ms);
        }
    }
    Ok(())
}

/// The arguments that describe a session to start, for `focus_start` and the schedules.
pub(super) fn session_props() -> Vec<(&'static str, Value)> {
    let mut props = vec![
        (
            "minutes",
            number("Length in minutes, 1 to 600; leave out or 0 for a session without an end."),
        ),
        (
            "intention",
            text("One line: what the session is for. May be empty."),
        ),
        (
            "goals",
            json!({
                "type": "array",
                "items": {
                    "type": ["string", "object"],
                    "properties": { "text": { "type": "string" }, "todo_id": { "type": "integer" } },
                    "additionalProperties": false,
                },
                "description": "Up to 20 short goals: texts, or {\"todo_id\": 3} to make a to-do a goal.",
            }),
        ),
        (
            "project",
            json!({ "type": ["string", "integer"], "description": "Project by name or id; \"none\" for no project." }),
        ),
        ("todo_id", integer("The to-do the session is started from.")),
    ];
    props.extend(option_props());
    props.push(("reference", reference_schema()));
    props
}

fn goal_of(value: &Value) -> Result<NewGoal, ToolError> {
    if let Some(text) = value.as_str() {
        return Ok(NewGoal {
            text: text.to_string(),
            todo_id: None,
        });
    }
    known_keys(value, "a goal", &["text", "todo_id"])?;
    serde_json::from_value(value.clone()).or_else(|_| fail("a goal is a text or {\"todo_id\": n}"))
}

/// Put the given session arguments over `session`.
pub(super) fn apply_session(
    db: &TimeDb,
    args: &Args,
    session: &mut NewSession,
) -> Result<(), ToolError> {
    if let Some(ms) = minutes_arg(args, "minutes")? {
        session.planned_ms = (ms != 0).then_some(ms);
    }
    if let Some(intention) = str_arg(args, "intention")? {
        session.intention = intention.to_string();
    }
    if let Some(goals) = arg(args, "goals") {
        let Some(goals) = goals.as_array() else {
            return fail("\"goals\" must be a list");
        };
        session.goals = goals.iter().map(goal_of).collect::<Result<_, _>>()?;
    }
    if let Some(project) = project_change(db, args)? {
        session.project_id = project;
    }
    if let Some(todo) = int_arg(args, "todo_id")? {
        session.todo_id = Some(todo);
    }
    apply_options(db, args, &mut session.options)?;
    if let Some(reference) = reference_arg(args)? {
        session.reference = reference;
    }
    Ok(())
}

// ----- results ----------------------------------------------------------------------------------

fn session_json(s: &Session, projects: &Projects, now: i64) -> Map<String, Value> {
    let mut out = obj(json!({
        "id": s.id,
        "status": s.status,
        "pause_kind": s.pause_kind,
        "finish_no": s.finish_no,
        "intention": s.intention,
        "project": projects.name(s.project_id),
        "project_id": s.project_id,
        "todo_id": s.todo_id,
        "continues_id": s.continues_id,
        "schedule_id": s.schedule_id,
        "list_id": s.options.list_id,
        "reference": s.reference,
        "created_by": s.created_by,
    }));
    let goals: Vec<Value> = s
        .goals
        .iter()
        .map(|g| {
            let mut goal = obj(json!({
                "id": g.id,
                "text": g.text,
                "done": g.done_ts.is_some(),
                "todo_id": g.todo_id,
            }));
            put_opt_time(&mut goal, "done_at", g.done_ts);
            Value::Object(goal)
        })
        .collect();
    out.insert("goals".into(), json!(goals));
    put_time(&mut out, "started", s.started_ts);
    put_opt_time(&mut out, "ends", s.ends_ts);
    put_opt_time(&mut out, "paused", s.paused_ts);
    put_opt_time(&mut out, "pause_until", s.pause_until);
    put_opt_time(&mut out, "ended", s.ended_ts);
    put_opt_duration(&mut out, "planned", s.planned_ms);
    put_duration(&mut out, "focused", s.focused_at(now));
    put_opt_duration(&mut out, "left", s.left_at(now));
    put_opt_duration(&mut out, "break_every", s.options.break_every_ms);
    put_opt_duration(&mut out, "break_length", s.options.break_ms);
    put_opt_duration(&mut out, "checkin_every", s.options.checkin_every_ms);
    out
}

pub(super) fn summary_json(s: &SessionSummary) -> Value {
    let mut out = obj(json!({
        "goals_done": s.goals_done,
        "goals_total": s.goals_total,
        "switches": s.switches,
        "blocked": s.blocked,
        "allowed": s.allowed,
        "breaks": s.breaks,
        "on_track": s.on_track,
        "sidetracked": s.sidetracked,
    }));
    put_opt_duration(&mut out, "planned", s.planned_ms);
    put_duration(&mut out, "elapsed", s.elapsed_ms);
    put_duration(&mut out, "focused", s.focused_ms);
    put_duration(&mut out, "in_project", s.in_project_ms);
    put_duration(&mut out, "elsewhere", s.elsewhere_ms);
    put_duration(&mut out, "away", s.away_ms);
    put_duration(&mut out, "break", s.break_ms);
    Value::Object(out)
}

/// An event; a subject the agent may not read is null.
fn event_json(e: &SessionEvent, settings: &Settings) -> Value {
    let kind = if e.subject.ends_with(".exe") {
        ItemKind::App
    } else {
        ItemKind::Site
    };
    // An excluded application is unnamed whatever its extension.
    let named = !e.subject.is_empty()
        && shown(settings, ItemKind::App, &e.subject)
        && shown(settings, kind, &e.subject);
    let mut out = obj(json!({
        "kind": e.kind,
        "subject": named.then_some(&e.subject),
        "note": e.note,
    }));
    put_time(&mut out, "at", e.ts);
    put_opt_time(&mut out, "until", e.until_ts);
    Value::Object(out)
}

/// A session with its summary and events.
pub(super) fn report_json(
    session: &Session,
    events: &[SessionEvent],
    summary: &SessionSummary,
    projects: &Projects,
    settings: &Settings,
    now: i64,
) -> Value {
    let mut out = session_json(session, projects, now);
    out.insert("summary".into(), summary_json(summary));
    let events: Vec<Value> = events.iter().map(|e| event_json(e, settings)).collect();
    out.insert("events".into(), json!(events));
    Value::Object(out)
}

fn subjects_json(subjects: &[Subject], settings: &Settings) -> Value {
    json!(
        subjects
            .iter()
            .filter(|s| shown(settings, s.kind, &s.name))
            .collect::<Vec<_>>()
    )
}

fn status_json(ctx: &Ctx, status: &FocusStatus) -> ToolResult {
    let projects = Projects::load(&ctx.db()?)?;
    let settings = ctx.settings();
    let current = status.current.as_ref().map(|c| {
        let mut out = session_json(&c.session, &projects, ctx.now);
        out.insert("list".into(), json!(c.list));
        put_duration(&mut out, "focused", c.focused_ms);
        put_opt_duration(&mut out, "left", c.left_ms);
        put_opt_time(&mut out, "break_due", c.break_due_ts);
        Value::Object(out)
    });
    let finished = status
        .finished
        .as_ref()
        .map(|s| Value::Object(session_json(s, &projects, ctx.now)));
    let missed: Vec<Value> = status
        .missed
        .iter()
        .map(|m| {
            let mut out = obj(json!({
                "schedule_id": m.schedule_id,
                "day": crate::timefmt::day_text(m.day),
                "name": m.name,
            }));
            put_time(&mut out, "start", m.start_ts);
            put_time(&mut out, "offered_until", m.until_ts);
            Value::Object(out)
        })
        .collect();
    let next = status.next.as_ref().map(|n| {
        let mut out = obj(json!({
            "schedule_id": n.schedule_id,
            "day": crate::timefmt::day_text(n.day),
            "name": n.name,
        }));
        put_time(&mut out, "start", n.start_ts);
        Value::Object(out)
    });
    Ok(json!({
        "recorder_running": true,
        "current": current,
        "finished": finished,
        "missed": missed,
        "next": next,
        "limited": subjects_json(&status.limited, &settings),
    }))
}

// ----- the recorder -----------------------------------------------------------------------------

/// The focus part of the recorder's status; `None` when it is not running.
fn ask(ctx: &Ctx, request: Request) -> Result<Option<FocusStatus>, ToolError> {
    match ctx.ask_recorder(request) {
        Recorder::Up(status) => Ok(Some(status.focus)),
        Recorder::Down => Ok(None),
        Recorder::Refused(message) if message == "unknown request" => fail(RECORDER_OLDER),
        Recorder::Refused(message) | Recorder::Failed(message) => fail(message),
    }
}

/// Have the recorder carry out a change, under the agent's name.
fn change(ctx: &Ctx, args: &Args, session: Option<i64>, change: FocusAction) -> ToolResult {
    let request = Request::Focus {
        session,
        by: Some(created_by(ctx, args)?),
        change,
    };
    match ask(ctx, request)? {
        Some(status) => status_json(ctx, &status),
        None => fail(NOT_RUNNING),
    }
}

/// The session `session` names, when it has finished: that one is corrected in the record.
fn finished(db: &TimeDb, session: Option<i64>) -> Result<Option<Session>, ToolError> {
    let Some(id) = session else {
        return Ok(None);
    };
    match db.session(id)? {
        Some(s) => Ok((!s.status.is_active()).then_some(s)),
        None => fail(format!("no focus session with id {id}")),
    }
}

fn corrected(ctx: &Ctx, db: &TimeDb, session: &Session) -> ToolResult {
    reload(ctx);
    let projects = Projects::load(db)?;
    Ok(json!({ "session": session_json(session, &projects, ctx.now) }))
}

// ----- tools ------------------------------------------------------------------------------------

pub(super) const FOCUS: Tool = Tool {
    name: "focus",
    description: "The focus session now: the current one (status running or paused, time left and time without pauses, intention, goals, list), the one that just finished and can be continued, planned sessions that were missed today, the next planned one, and applications or websites kept away because a time limit is used up. Without the recorder, only the current session as last recorded. Example: {}",
    read_only: true,
    schema: || schema(vec![], &[]),
    run: focus,
};

fn focus(ctx: &Ctx, _args: &Args) -> ToolResult {
    if let Some(status) = ask(ctx, Request::Status)? {
        return status_json(ctx, &status);
    }
    let db = ctx.db()?;
    let projects = Projects::load(&db)?;
    let current = db
        .session_current()?
        .map(|s| Value::Object(session_json(&s, &projects, ctx.now)));
    Ok(json!({
        "recorder_running": false,
        "current": current,
        "note": "The Endroll recorder is not running, so no session can be started or changed.",
    }))
}

pub(super) const FOCUS_SESSIONS: Tool = Tool {
    name: "focus_sessions",
    description: "List focus sessions with their goals, events and summary. Either by start time (from, to; newest first) or, to see each finished session once, after a number: after_no returns finished sessions with a higher finish_no, lowest first; pass the returned last_no next time. Example: {\"after_no\": 0}",
    read_only: true,
    schema: || {
        schema(
            vec![
                ("from", time("Only sessions started at or after this.")),
                ("to", time("Only sessions started before this.")),
                (
                    "after_no",
                    integer("Only finished sessions with a finish_no above this; 0 for all."),
                ),
                limit_prop("sessions"),
            ],
            &[],
        )
    },
    run: focus_sessions,
};

fn focus_sessions(ctx: &Ctx, args: &Args) -> ToolResult {
    let limit = limit_arg(args)?;
    let after_no = int_arg(args, "after_no")?;
    let filter = SessionFilter {
        from: time_arg(ctx, args, "from")?,
        to: time_arg(ctx, args, "to")?,
        after_no,
        limit: Some(limit as u32 + 1),
    };
    let db = ctx.db()?;
    let projects = Projects::load(&db)?;
    let settings = ctx.settings();
    let mut sessions = db.sessions(&filter)?;
    let truncated = sessions.len() > limit;
    sessions.truncate(limit);
    let last_no = sessions.iter().filter_map(|s| s.finish_no).max();
    let mut list = Vec::new();
    for s in sessions {
        if let Some(r) = db.session_report(s.id, ctx.now)? {
            list.push(report_json(
                &r.session, &r.events, &r.summary, &projects, &settings, ctx.now,
            ));
        }
    }
    Ok(json!({
        "count": list.len(),
        "truncated": truncated,
        "last_no": last_no.or(after_no),
        "sessions": list,
    }))
}

pub(super) const FOCUS_START: Tool = Tool {
    name: "focus_start",
    description: "Start a focus session, which also starts the user's timer with the project and intention. Refused while one is running or paused. Start one only when the user asks. It needs the Endroll recorder. Example: {\"minutes\": 50, \"intention\": \"Write the report\", \"goals\": [\"Outline\"]}",
    read_only: false,
    schema: || {
        let mut props = session_props();
        props.push(who_prop());
        schema(props, &[])
    },
    run: focus_start,
};

fn focus_start(ctx: &Ctx, args: &Args) -> ToolResult {
    let mut new = NewSession::default();
    apply_session(&ctx.db()?, args, &mut new)?;
    change(ctx, args, None, FocusAction::Start { new })
}

const CONTROLS: [(&str, &[&str]); 11] = [
    ("pause", &[]),
    ("resume", &[]),
    ("add_time", &["minutes"]),
    ("set_end", &["end"]),
    ("end", &[]),
    ("continue", &[]),
    ("take_break", &["minutes"]),
    ("postpone_break", &["skip"]),
    ("start_missed", &["schedule_id", "day"]),
    ("allow", &["app", "site", "minutes"]),
    ("checkin", &["answer"]),
];

pub(super) const FOCUS_CONTROL: Tool = Tool {
    name: "focus_control",
    description: "Control the focus session, chosen with \"do\": pause; resume (also ends a break); add_time (minutes, negative takes time away); set_end (end: a time, or \"none\" for no end); end; continue (go on after a session that finished less than 15 minutes ago); take_break (minutes optional); postpone_break (10 more minutes; skip: true leaves the break out); start_missed (schedule_id, day); allow (app or site, minutes optional, else for the rest of the session); checkin (answer). Pass session to be refused when another one is current. Do it only when the user asks. It needs the Endroll recorder. Example: {\"do\": \"add_time\", \"minutes\": 10}",
    read_only: false,
    schema: || {
        schema(
            vec![
                ("do", choice(&CONTROLS.map(|c| c.0), "What to do.")),
                (
                    "session",
                    integer("Id of the session meant; default the current one."),
                ),
                (
                    "minutes",
                    number("Minutes, for add_time, take_break and allow."),
                ),
                (
                    "end",
                    time("New end, for set_end; \"none\" removes the end."),
                ),
                ("app", text("Executable name to allow, like steam.exe.")),
                ("site", text("Website to allow, like youtube.com.")),
                (
                    "answer",
                    choice(
                        &["on_track", "sidetracked", "not_now"],
                        "Answer to a check-in.",
                    ),
                ),
                (
                    "skip",
                    boolean("postpone_break: leave this break out. Default false."),
                ),
                ("schedule_id", integer("Planned session, for start_missed.")),
                ("day", text("Day it was missed, YYYY-MM-DD; default today.")),
                who_prop(),
            ],
            &["do"],
        )
    },
    run: focus_control,
};

fn focus_control(ctx: &Ctx, args: &Args) -> ToolResult {
    let what = req_str(args, "do")?;
    let Some((_, takes)) = CONTROLS.iter().find(|c| c.0 == what) else {
        return fail(format!(
            "unknown \"do\" \"{what}\"; one of: {}",
            CONTROLS.map(|c| c.0).join(", ")
        ));
    };
    let extra = args.keys().find(|k| {
        !["do", "session", "agent"].contains(&k.as_str()) && !takes.contains(&k.as_str())
    });
    if let Some(extra) = extra {
        return fail(format!("\"{extra}\" does not go with {what}"));
    }
    let minutes = minutes_arg(args, "minutes")?;
    let action = match what {
        "pause" => FocusAction::Pause,
        "resume" => FocusAction::Resume,
        "end" => FocusAction::End,
        "continue" => FocusAction::Continue,
        "add_time" => match minutes {
            Some(ms) => FocusAction::AddTime { ms },
            None => return fail("add_time needs \"minutes\""),
        },
        "set_end" => match arg(args, "end") {
            Some(v) if is_none_word(v) => FocusAction::SetEnd { ends_ts: None },
            Some(_) => FocusAction::SetEnd {
                ends_ts: time_arg(ctx, args, "end")?,
            },
            None => return fail("set_end needs \"end\""),
        },
        "take_break" => FocusAction::TakeBreak { ms: minutes },
        "postpone_break" => FocusAction::PostponeBreak {
            skip: bool_arg(args, "skip")?.unwrap_or(false),
        },
        "start_missed" => FocusAction::StartMissed {
            schedule_id: req_int(args, "schedule_id")?,
            day: super::schedules::day_arg(ctx, args, "day")?,
        },
        "allow" => FocusAction::Allow {
            subject: subject_arg(args)?,
            minutes: match minutes {
                Some(ms) if ms < 60_000 => return fail("allow at least one minute"),
                ms => ms.map(|ms| (ms / 60_000) as u32),
            },
        },
        _ => FocusAction::Checkin {
            answer: match req_str(args, "answer")? {
                "on_track" => CheckinAnswer::OnTrack,
                "sidetracked" => CheckinAnswer::Sidetracked,
                "not_now" => CheckinAnswer::NotNow,
                _ => return fail("\"answer\" must be on_track, sidetracked or not_now"),
            },
        },
    };
    change(ctx, args, int_arg(args, "session")?, action)
}

fn subject_arg(args: &Args) -> Result<Subject, ToolError> {
    let (kind, name) = match (str_arg(args, "app")?, str_arg(args, "site")?) {
        (Some(app), None) => (ItemKind::App, app_name(app)?),
        (None, Some(site)) => {
            let item = BlockItem {
                kind: ItemKind::Site,
                pattern: site.to_string(),
                action: Default::default(),
            };
            (ItemKind::Site, clean_item(&item)?.pattern)
        }
        _ => return fail("give \"app\" or \"site\", one of them"),
    };
    Ok(Subject { kind, name })
}

pub(super) const FOCUS_EDIT: Tool = Tool {
    name: "focus_edit",
    description: "Change the intention, project, list, breaks, check-ins or your reference of the current focus session (needs the recorder), or correct a finished one named by session. Only the given fields change. Example: {\"session\": 12, \"project\": \"Endroll\"}",
    read_only: false,
    schema: || {
        let mut props = vec![
            (
                "session",
                integer("Id of the session; default the current one."),
            ),
            ("intention", text("One line.")),
            (
                "project",
                json!({ "type": ["string", "integer"], "description": "Project by name or id; \"none\" for no project." }),
            ),
        ];
        props.extend(option_props());
        props.push(("reference", reference_schema()));
        props.push(who_prop());
        schema(props, &[])
    },
    run: focus_edit,
};

fn focus_edit(ctx: &Ctx, args: &Args) -> ToolResult {
    let db = ctx.db_for(args)?;
    let session = int_arg(args, "session")?;
    let done = finished(&db, session)?;
    let mut patch = SessionPatch {
        intention: str_arg(args, "intention")?.map(str::to_string),
        project_id: project_change(&db, args)?,
        options: None,
        reference: reference_arg(args)?,
    };
    if options_given(args) {
        // The patch replaces all options, so start from what the session has.
        let base = match &done {
            Some(s) => Some(s.options.clone()),
            None => db.session_current()?.map(|s| s.options),
        };
        let mut options = base.unwrap_or_default();
        apply_options(&db, args, &mut options)?;
        patch.options = Some(options);
    }
    if patch == SessionPatch::default() {
        return fail("give something to change");
    }
    match done {
        Some(s) => {
            let changed = db.session_edit(s.id, &patch, ctx.now)?;
            corrected(ctx, &db, &changed)
        }
        None => change(ctx, args, session, FocusAction::Edit { patch }),
    }
}

pub(super) const FOCUS_GOAL: Tool = Tool {
    name: "focus_goal",
    description: "Add, edit, tick or remove a goal of the current focus session (needs the recorder), or of a finished one named by session. add takes text or todo_id; edit takes id and text; done takes id (done: false reopens); remove takes id. Ticking a goal made from a to-do ticks the to-do. Example: {\"do\": \"done\", \"id\": 4}",
    read_only: false,
    schema: || {
        schema(
            vec![
                (
                    "do",
                    choice(&["add", "edit", "done", "remove"], "What to do."),
                ),
                (
                    "session",
                    integer("Id of the session; default the current one."),
                ),
                (
                    "id",
                    integer("Id of the goal (see focus), for edit, done and remove."),
                ),
                ("text", text("The goal, one line.")),
                ("todo_id", integer("add: make this to-do a goal.")),
                ("done", boolean("done: false reopens. Default true.")),
                who_prop(),
            ],
            &["do"],
        )
    },
    run: focus_goal,
};

fn focus_goal(ctx: &Ctx, args: &Args) -> ToolResult {
    let goal = match req_str(args, "do")? {
        "add" => {
            let new = NewGoal {
                text: str_arg(args, "text")?.unwrap_or_default().to_string(),
                todo_id: int_arg(args, "todo_id")?,
            };
            if new.text.trim().is_empty() && new.todo_id.is_none() {
                return fail("add needs \"text\" or \"todo_id\"");
            }
            GoalChange::Add { new }
        }
        "edit" => GoalChange::Edit {
            id: req_int(args, "id")?,
            text: req_str(args, "text")?.to_string(),
        },
        "done" => GoalChange::Done {
            id: req_int(args, "id")?,
            done: bool_arg(args, "done")?.unwrap_or(true),
        },
        "remove" => GoalChange::Remove {
            id: req_int(args, "id")?,
        },
        other => {
            return fail(format!(
                "unknown \"do\" \"{other}\"; one of: add, edit, done, remove"
            ));
        }
    };
    let db = ctx.db_for(args)?;
    let session = int_arg(args, "session")?;
    match finished(&db, session)? {
        Some(s) => {
            let changed = db.session_goal(s.id, &goal, ctx.now)?;
            corrected(ctx, &db, &changed)
        }
        None => change(ctx, args, session, FocusAction::Goal { change: goal }),
    }
}

#[cfg(test)]
pub(super) mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicI64, Ordering};

    use end_core::focus::{CurrentSession, PauseKind, SessionStatus};
    use end_core::ipc::Response;
    use end_time::{Actor, Error, NewEvent, StartedBy};

    use super::super::testkit::{FakeRecorder, Home, MIN, status_with};
    use super::*;

    /// What a recorder does with these requests, on the temporary record.
    fn apply(db: &TimeDb, request: &Request, now: i64) -> Result<FocusStatus, Error> {
        if let Request::Focus {
            session,
            by,
            change,
        } = request
        {
            db.set_actor(Actor::agent(by.as_deref().unwrap_or("agent")));
            let current = db.session_current()?;
            if session.is_some() && *session != current.as_ref().map(|s| s.id) {
                return Err(Error::Invalid("that is not the current session".into()));
            }
            let id = || current.as_ref().map(|s| s.id).ok_or(Error::NotFound);
            match change {
                FocusAction::Start { new } => {
                    db.session_start(new, StartedBy::default(), now)?;
                }
                FocusAction::Pause => {
                    db.session_pause(id()?, PauseKind::User, now, None)?;
                }
                FocusAction::Resume => {
                    db.session_resume(id()?, now)?;
                }
                FocusAction::AddTime { ms } => {
                    let end = current.as_ref().and_then(|s| s.ends_ts);
                    db.session_set_end(id()?, end.map(|end| end + ms), now)?;
                }
                FocusAction::End => {
                    db.session_finish(id()?, SessionStatus::EndedEarly, now)?;
                }
                FocusAction::Edit { patch } => {
                    db.session_edit(id()?, patch, now)?;
                }
                FocusAction::Goal { change } => {
                    db.session_goal(id()?, change, now)?;
                }
                _ => return Err(Error::Invalid("not in this stand-in".into())),
            }
        }
        let current = db.session_current()?.map(|s| CurrentSession {
            left_ms: s.left_at(now),
            focused_ms: s.focused_at(now),
            project: None,
            list: None,
            break_due_ts: None,
            session: s,
        });
        let filter = SessionFilter {
            after_no: Some(0),
            ..SessionFilter::default()
        };
        Ok(FocusStatus {
            current,
            finished: db.sessions(&filter)?.pop(),
            ..FocusStatus::default()
        })
    }

    /// A home with a stand-in recorder and a clock that the test moves.
    pub struct Recording {
        pub home: Home,
        clock: Arc<AtomicI64>,
        pub fake: FakeRecorder,
    }

    impl Recording {
        pub fn new() -> Self {
            let home = Home::new();
            let clock = Arc::new(AtomicI64::new(home.now));
            let fake = Self::recorder(&home, &clock);
            Self { home, clock, fake }
        }

        fn recorder(home: &Home, clock: &Arc<AtomicI64>) -> FakeRecorder {
            let (path, clock) = (home.ctx().db_path, clock.clone());
            // Never joined: it serves as long as the test runs.
            FakeRecorder::start(usize::MAX, move |request| {
                let db = TimeDb::open(&path).unwrap();
                let now = clock.load(Ordering::SeqCst);
                match apply(&db, request, now) {
                    Ok(focus) => {
                        let mut response = status_with(Vec::new(), None);
                        if let Response::Ok { status } = &mut response {
                            status.focus = focus;
                        }
                        response
                    }
                    Err(e) => Response::Error {
                        message: e.to_string(),
                    },
                }
            })
        }

        /// The recorder is stopped and started again.
        pub fn restart(&mut self) {
            self.fake = Self::recorder(&self.home, &self.clock);
        }

        pub fn pass(&self, ms: i64) {
            self.clock.fetch_add(ms, Ordering::SeqCst);
        }

        pub fn call(&self, tool: &str, args: Value) -> ToolResult {
            let ctx = Ctx {
                pipe: self.fake.pipe.clone(),
                now: self.clock.load(Ordering::SeqCst),
                ..self.home.ctx()
            };
            super::super::call(&ctx, tool, &args)
        }

        pub fn ok(&self, tool: &str, args: Value) -> Value {
            self.call(tool, args)
                .unwrap_or_else(|e| panic!("{tool}: {e}"))
        }
    }

    #[test]
    fn focus_is_planned_started_changed_paused_and_ended_by_an_agent() {
        let at = Recording::new();
        let planned = at.ok(
            "schedule_create",
            json!({ "day": "tomorrow", "start": "09:00", "minutes": 90, "intention": "Plan",
                    "goals": ["Outline"], "reference": { "source": "franziska", "id": "s1" } }),
        );
        let plan = &planned["schedule"];
        assert_eq!(plan["planned_ms"], 90 * MIN);
        assert_eq!(plan["start"], "09:00");
        assert_eq!(plan["day"], "2026-06-18");
        let id = plan["id"].as_i64().unwrap();
        let changed = at.ok(
            "schedule_update",
            json!({ "id": id, "minutes": 30, "weekdays": ["fri", "mon"] }),
        );
        assert_eq!(changed["schedule"]["weekdays"], json!(["mon", "fri"]));
        assert_eq!(changed["schedule"]["day"], Value::Null);
        assert_eq!(changed["schedule"]["intention"], "Plan");
        assert_eq!(changed["schedule"]["goals"][0]["text"], "Outline");
        at.ok("schedule_skip", json!({ "id": id, "day": "2026-06-19" }));
        assert_eq!(at.ok("focus_schedules", json!({}))["count"], 1);
        at.ok("schedule_delete", json!({ "id": id }));
        assert_eq!(at.ok("focus_schedules", json!({}))["count"], 0);

        let started = at.ok(
            "focus_start",
            json!({ "minutes": 50, "intention": "Report", "goals": ["Outline"],
                    "reference": { "source": "franziska", "id": "42" }, "agent": "franziska" }),
        );
        let current = &started["current"];
        assert_eq!(current["status"], "running");
        assert_eq!(current["left_ms"], 50 * MIN);
        assert_eq!(current["reference"]["id"], "42");
        assert_eq!(current["created_by"], "franziska");
        let session = current["id"].as_i64().unwrap();
        let goal = current["goals"][0]["id"].as_i64().unwrap();

        at.pass(10 * MIN);
        let paused = at.ok("focus_control", json!({ "do": "pause" }));
        assert_eq!(paused["current"]["status"], "paused");
        assert_eq!(paused["current"]["left_ms"], 40 * MIN);
        at.pass(5 * MIN);
        at.ok(
            "focus_control",
            json!({ "do": "resume", "session": session }),
        );
        let more = at.ok("focus_control", json!({ "do": "add_time", "minutes": 10 }));
        assert_eq!(more["current"]["left_ms"], 50 * MIN);
        at.ok("focus_goal", json!({ "do": "add", "text": "Send" }));
        at.ok("focus_goal", json!({ "do": "done", "id": goal }));
        let edited = at.ok("focus_edit", json!({ "intention": "Report v2" }));
        assert_eq!(edited["current"]["intention"], "Report v2");
        let err = at
            .call("focus_control", json!({ "do": "end", "session": 999 }))
            .unwrap_err();
        assert!(err.0.contains("current"), "{err}");

        at.pass(5 * MIN);
        let ended = at.ok("focus_control", json!({ "do": "end" }));
        assert_eq!(ended["current"], Value::Null);
        assert_eq!(ended["finished"]["status"], "ended_early");
        assert_eq!(ended["finished"]["focused_ms"], 15 * MIN);

        // Corrected afterwards, in the record.
        let fixed = at.ok(
            "focus_edit",
            json!({ "session": session, "intention": "Report done", "checkin_every_minutes": 30 }),
        );
        assert_eq!(fixed["session"]["intention"], "Report done");
        assert_eq!(fixed["session"]["checkin_every_ms"], 30 * MIN);
        let fixed = at.ok(
            "focus_goal",
            json!({ "session": session, "do": "remove", "id": goal }),
        );
        assert_eq!(fixed["session"]["goals"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn focus_finished_sessions_come_by_number_once_across_a_restart() {
        let mut at = Recording::new();
        let run = |at: &Recording, name: &str| {
            at.ok("focus_start", json!({ "intention": name }));
            at.pass(MIN);
            at.ok("focus_control", json!({ "do": "end" }));
            at.pass(MIN);
        };
        run(&at, "a");
        run(&at, "b");
        let first = at.ok("focus_sessions", json!({ "after_no": 0, "limit": 1 }));
        assert_eq!(first["truncated"], true);
        assert_eq!(first["sessions"][0]["intention"], "a");
        at.restart();
        run(&at, "c");
        let rest = at.ok("focus_sessions", json!({ "after_no": first["last_no"] }));
        let names: Vec<&Value> = rest["sessions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| &s["intention"])
            .collect();
        assert_eq!(names, ["b", "c"]);
        let none = at.ok("focus_sessions", json!({ "after_no": rest["last_no"] }));
        assert_eq!(none["count"], 0);
        assert_eq!(none["last_no"], rest["last_no"]);
    }

    #[test]
    fn focus_without_a_recorder_reads_the_record_and_refuses_changes() {
        let home = Home::new();
        let out = home.call("focus", json!({})).unwrap();
        assert_eq!(out["recorder_running"], false);
        assert_eq!(out["current"], Value::Null);
        for (tool, args) in [
            ("focus_start", json!({ "minutes": 25 })),
            ("focus_control", json!({ "do": "pause" })),
            ("focus_edit", json!({ "intention": "x" })),
            ("focus_goal", json!({ "do": "add", "text": "x" })),
        ] {
            assert_eq!(home.call(tool, args).unwrap_err().0, NOT_RUNNING, "{tool}");
        }
        let err = home
            .call("focus_control", json!({ "do": "pause", "minutes": 1 }))
            .unwrap_err();
        assert!(err.0.contains("minutes"), "{err}");
    }

    #[test]
    fn focus_events_name_only_what_the_agent_may_read() {
        let at = Recording::new();
        let started = at.ok("focus_start", json!({}));
        let id = started["current"]["id"].as_i64().unwrap();
        let blocked = |subject: &str| NewEvent {
            ts: at.home.now,
            kind: end_core::focus::SessionEventKind::Blocked,
            subject: subject.into(),
            note: String::new(),
            until_ts: None,
        };
        at.home
            .db()
            .session_events_add(id, &[blocked("secret.exe"), blocked("steam.exe")])
            .unwrap();
        at.home
            .settings(|s| s.excluded_apps = vec!["secret.exe".into()]);
        let out = at.ok("focus_sessions", json!({}));
        let events = out["sessions"][0]["events"].as_array().unwrap();
        assert_eq!(events[0]["subject"], Value::Null);
        assert_eq!(events[1]["subject"], "steam.exe");
    }

    #[test]
    fn focus_suite_names_no_website_while_titles_are_not_shared() {
        const SITE: &str = "hidden.example";
        let at = Recording::new();
        let home = &at.home;
        home.settings(|s| s.agent_window_titles = true);
        let db = home.db();
        let span = db
            .span_open(&end_time::NewSpan {
                start_ts: home.now - 30 * MIN,
                app: "chrome.exe".into(),
                app_name: "Chrome".into(),
                site: SITE.into(),
                passive: true,
                ..Default::default()
            })
            .unwrap();
        db.span_touch(span, home.now - 10 * MIN).unwrap();
        at.ok("project_create", json!({ "name": "Reading" }));
        at.ok(
            "rule_create",
            json!({ "project": "Reading", "field": "site", "pattern": SITE }),
        );
        at.ok(
            "block_list_create",
            json!({ "name": "Sites", "items": [{ "kind": "site", "pattern": SITE }] }),
        );
        at.ok(
            "time_goal_create",
            json!({ "direction": "at_most", "minutes": 60, "per": "day",
                    "field": "site", "value": SITE }),
        );
        let started = at.ok("focus_start", json!({}));
        let id = started["current"]["id"].as_i64().unwrap();
        db.session_events_add(
            id,
            &[NewEvent {
                ts: home.now,
                kind: end_core::focus::SessionEventKind::Blocked,
                subject: SITE.into(),
                note: String::new(),
                until_ts: None,
            }],
        )
        .unwrap();

        let calls = [
            ("activity_timeline", json!({})),
            ("activity_summary", json!({ "group_by": "site" })),
            ("rules_list", json!({})),
            ("focus_sessions", json!({})),
            ("block_lists", json!({})),
            ("time_goals", json!({})),
            ("day_review", json!({})),
        ];
        for (tool, args) in &calls {
            let out = at.ok(tool, args.clone()).to_string();
            assert!(out.contains(SITE), "{tool} with titles: {out}");
        }
        let summary = at.ok("activity_summary", json!({ "group_by": "site" }));
        assert_eq!(summary["passive_ms"], 20 * MIN);
        assert_eq!(summary["break_ms"], 0);

        home.settings(|s| s.agent_window_titles = false);
        for (tool, args) in &calls {
            let out = at.ok(tool, args.clone()).to_string();
            assert!(!out.contains(SITE), "{tool}: {out}");
        }
        // Replacing the items keeps the one the agent cannot see.
        let list = at.ok("block_lists", json!({}))["lists"]
            .as_array()
            .unwrap()
            .iter()
            .find(|l| l["name"] == "Sites")
            .cloned()
            .unwrap();
        assert_eq!(list["hidden"], 1);
        let updated = at.ok(
            "block_list_update",
            json!({ "id": list["id"], "items": [{ "kind": "app", "pattern": "steam" }] }),
        );
        assert_eq!(updated["list"]["hidden"], 1);
        assert_eq!(updated["list"]["items"][0]["pattern"], "steam.exe");
        let err = at
            .call(
                "rule_create",
                json!({ "project": "Reading", "field": "site", "pattern": SITE }),
            )
            .unwrap_err();
        assert!(err.0.contains("not shared"), "{err}");
    }
}
