//! The focus suite for agents: what is read and done, described once for the connection and for
//! Endroll's Assistant. The connection gets everything; what goes to Endroll's own AI passes
//! [`Hidden`].

use std::collections::HashMap;

use agent_kit::connect::protocol::{self, ReadArgs};
use chrono::{NaiveDate, NaiveTime, Timelike};
use end_core::block::is_site;
use end_core::focus::{
    FocusAction, GoalChange, NewBlockList, NewSchedule, NewSession, NewTimeGoal, NewTodo,
    SchedulePatch, SessionFilter, SessionPatch, TimeGoalPatch, TodoFilter, TodoPatch,
};
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};

use super::actions::{project, project_field};
use super::functions::{Fail, Outcome, parse, value};
use super::read::{page, parse_day, project_names, range, stamp, time_of};
use crate::engine::Engine;

const HIDDEN: &str = "(not shared)";

/// What Endroll's own AI may not receive: application names and websites while titles are off,
/// excluded ones always (R54, R74).
pub(crate) struct Hidden {
    pub titles: bool,
    pub apps: Vec<String>,
    pub sites: Vec<String>,
}

impl Hidden {
    fn hides(&self, name: &str) -> bool {
        let name = name.to_lowercase();
        let host = name.split('/').next().unwrap_or_default();
        !self.titles
            || self.apps.iter().any(|a| a.eq_ignore_ascii_case(&name))
            || self
                .sites
                .iter()
                .any(|s| is_site(host, s.split('/').next().unwrap_or_default()))
    }

    fn redact(&self, map: &mut Map<String, Value>) {
        let hide = |map: &mut Map<String, Value>, key: &str| {
            if let Some(Value::String(s)) = map.get_mut(key)
                && !s.is_empty()
                && self.hides(s)
            {
                *s = HIDDEN.to_string();
            }
        };
        let of_program = |v: Option<&Value>| matches!(v.and_then(Value::as_str), Some("app" | "site"));
        // A session's event.
        hide(map, "subject");
        // A list's item, or something kept away.
        if of_program(map.get("kind")) {
            hide(map, "pattern");
            hide(map, "name");
        }
        // A time goal, and its progress.
        if of_program(map.get("field")) {
            hide(map, "value");
            if let Some(Value::Object(progress)) = map.get_mut("progress") {
                hide(progress, "name");
            }
        }
        if of_program(map.get("goal").and_then(|g| g.get("field"))) {
            hide(map, "name");
        }
        if !self.titles
            && let Some(Value::Array(browsers)) = map.get_mut("browsers")
        {
            browsers.clear();
        }
    }
}

/// Local times and project names beside the raw fields, and what is hidden taken out.
fn shape(of: &mut Value, names: &HashMap<i64, String>, hidden: Option<&Hidden>) {
    match of {
        Value::Array(list) => list.iter_mut().for_each(|v| shape(v, names, hidden)),
        Value::Object(map) => {
            if let Some(hidden) = hidden {
                hidden.redact(map);
            }
            let mut added = Vec::new();
            for (key, v) in map.iter_mut() {
                shape(v, names, hidden);
                let Some(n) = v.as_i64() else { continue };
                if let Some(plain) = key.strip_suffix("_ts") {
                    added.push((plain.to_string(), json!(stamp(n))));
                } else if key == "project_id" {
                    added.push(("project".to_string(), json!(names.get(&n))));
                } else if key == "start_minute" {
                    let time = format!("{:02}:{:02}", n / 60, n % 60);
                    added.push(("start".to_string(), json!(time)));
                }
            }
            for (key, v) in added {
                map.entry(key).or_insert(v);
            }
        }
        _ => {}
    }
}

// ----- arguments --------------------------------------------------------------------------------

/// The arguments as an object; a key that would be ignored is refused.
fn object(args: &Value, known: &[&str]) -> Outcome<Map<String, Value>> {
    let map = match args {
        Value::Null => Map::new(),
        Value::Object(map) => map.clone(),
        _ => return Err(Fail::invalid("Give the arguments as an object.")),
    };
    match map.keys().find(|k| !known.contains(&k.as_str())) {
        Some(key) => Err(Fail::invalid(format!(
            "There is no argument \"{key}\". The arguments are: {}.",
            known.join(", ")
        ))),
        None => Ok(map),
    }
}

fn take_id(map: &mut Map<String, Value>, key: &str) -> Outcome<Option<i64>> {
    match map.remove(key) {
        None | Some(Value::Null) => Ok(None),
        Some(given) => given
            .as_i64()
            .or_else(|| given.as_str().and_then(|s| s.trim().parse().ok()))
            .map(Some)
            .ok_or_else(|| Fail::invalid(format!("\"{key}\" is a whole number."))),
    }
}

fn need_id(map: &mut Map<String, Value>) -> Outcome<i64> {
    take_id(map, "id")?.ok_or_else(|| Fail::invalid("Give \"id\", a whole number."))
}

fn read_as<T: DeserializeOwned>(map: Map<String, Value>) -> Outcome<T> {
    parse(Value::Object(map))
}

/// `project` (a name, an id or "none") as `project_id`.
fn named_project(engine: &Engine, map: &mut Map<String, Value>) -> Outcome<()> {
    if map.contains_key("project") {
        let found = project_field(engine, &Value::Object(map.clone()))?;
        map.remove("project");
        if let Some(id) = found {
            map.insert("project_id".into(), json!(id));
        }
    }
    Ok(())
}

const SESSION: [&str; 8] = [
    "planned_ms",
    "intention",
    "goals",
    "project",
    "project_id",
    "todo_id",
    "options",
    "reference",
];

fn new_session(engine: &Engine, args: &Value) -> Outcome<NewSession> {
    let mut map = object(args, &SESSION)?;
    named_project(engine, &mut map)?;
    if let Some(Value::Array(goals)) = map.get_mut("goals") {
        for goal in goals {
            if goal.is_string() {
                *goal = json!({ "text": goal });
            }
        }
    }
    read_as(map)
}

/// `"YYYY-MM-DD"`, or the number YYYYMMDD.
fn day_of(given: &Value) -> Outcome<u32> {
    if let Some(n) = given.as_u64().and_then(|n| u32::try_from(n).ok()) {
        return Ok(n);
    }
    Ok(day_number(parse_day(given.as_str().unwrap_or_default())?))
}

fn day_number(day: NaiveDate) -> u32 {
    day.format("%Y%m%d").to_string().parse().unwrap_or_default()
}

const WEEKDAYS: [&str; 7] = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];

/// `day`, `weekdays` and `start` of a schedule as the record takes them.
fn schedule_times(map: &mut Map<String, Value>) -> Outcome<()> {
    if let Some(day) = map.get("day").filter(|d| !d.is_null()) {
        let day = day_of(day)?;
        map.insert("day".into(), json!(day));
    }
    if let Some(Value::Array(names)) = map.get("weekdays") {
        let mut bits = 0u8;
        for name in names {
            let at = WEEKDAYS
                .iter()
                .position(|d| name.as_str().is_some_and(|n| n.eq_ignore_ascii_case(d)))
                .ok_or_else(|| Fail::invalid("weekdays are mon, tue, wed, thu, fri, sat, sun."))?;
            bits |= 1 << at;
        }
        map.insert("weekdays".into(), json!(bits));
    }
    if let Some(start) = map.remove("start") {
        let time = start
            .as_str()
            .and_then(|s| NaiveTime::parse_from_str(s.trim(), "%H:%M").ok())
            .ok_or_else(|| Fail::invalid("start is a local time HH:MM."))?;
        map.insert(
            "start_minute".into(),
            json!(time.hour() * 60 + time.minute()),
        );
    }
    Ok(())
}

// ----- reads ------------------------------------------------------------------------------------

fn after(query: &str) -> Outcome<Option<i64>> {
    query
        .strip_prefix("after:")
        .map(|n| {
            n.trim()
                .parse()
                .map_err(|_| Fail::invalid("Give after:N with a whole number."))
        })
        .transpose()
}

/// `outer` with the fields of `inner` beside its own.
fn flat(inner: Value, outer: Value) -> Value {
    match (inner, outer) {
        (Value::Object(mut inner), Value::Object(outer)) => {
            inner.extend(outer);
            Value::Object(inner)
        }
        (inner, _) => inner,
    }
}

fn read_raw(engine: &Engine, what: &str, query: &str, id: Option<i64>) -> Outcome {
    let day = || range(Some(query).filter(|q| !q.is_empty()));
    match what {
        "focus" => Ok(match engine.recorder_status() {
            Some(status) => flat(value(status.focus)?, json!({ "recorder_running": true })),
            None => json!({
                "recorder_running": false,
                "current": engine.focus_current()?.map(|session| json!({ "session": session })),
            }),
        }),
        "focus_sessions" => {
            let mut filter = SessionFilter {
                after_no: after(query)?,
                ..SessionFilter::default()
            };
            if let Some(id) = id {
                let found = engine
                    .focus_session(id)?
                    .ok_or_else(|| Fail::not_found(format!("There is no session {id}.")))?;
                filter.from = Some(found.started_ts);
                filter.to = Some(found.started_ts + 1);
            } else if filter.after_no.is_none() {
                let days = day()?;
                (filter.from, filter.to) = (Some(days.start), Some(days.end));
            }
            let mut out = Vec::new();
            for r in engine.focus_sessions(&filter)? {
                out.push(flat(
                    value(&r.session)?,
                    json!({ "events": r.events, "summary": r.summary }),
                ));
            }
            Ok(Value::Array(out))
        }
        "focus_schedules" => {
            let mut out = Vec::new();
            for p in engine.focus_schedules()? {
                out.push(flat(
                    value(&p.schedule)?,
                    json!({ "next_ts": p.next_ts, "skipped_day": p.skipped_day }),
                ));
            }
            Ok(Value::Array(out))
        }
        "block_lists" => value(engine.block_lists()?),
        "todos" => match id {
            Some(id) => Ok(json!([
                engine
                    .todo(id)?
                    .ok_or_else(|| Fail::not_found(format!("There is no to-do {id}.")))?
            ])),
            None => value(engine.todos(&TodoFilter {
                after_no: after(query)?,
                open: query == "open",
                limit: None,
            })?),
        },
        "time_goals" => {
            let progress = engine.time_goal_progress()?;
            let mut out = Vec::new();
            for goal in engine.time_goals()? {
                let now = progress.iter().find(|p| p.goal.id == goal.id).map(|p| {
                    json!({ "name": p.name, "used_ms": p.used_ms, "from_ts": p.from_ts,
                            "to_ts": p.to_ts, "reached": p.reached })
                });
                out.push(flat(value(&goal)?, json!({ "progress": now })));
            }
            Ok(Value::Array(out))
        }
        "day_review" => value(engine.day_review(day_number(day()?.first))?),
        "figures" => {
            let days = day()?;
            value(engine.day_figures(days.start, days.end)?)
        }
        other => Err(Fail::not_found(format!(
            "There is nothing called {other} to read."
        ))),
    }
}

/// A read with its local times; a list is not paged yet.
fn fetch(engine: &Engine, args: &ReadArgs, hidden: Option<&Hidden>) -> Outcome {
    let id = args
        .id
        .as_deref()
        .map(|id| {
            id.trim()
                .parse()
                .map_err(|_| Fail::not_found(format!("There is no item {id}.")))
        })
        .transpose()?;
    let query = args.query.as_deref().unwrap_or_default().trim();
    let mut out = read_raw(engine, &args.what, query, id)?;
    shape(&mut out, &project_names(engine)?, hidden);
    // The one item of an id.
    if let (Some(id), Value::Array(list)) = (id, &out) {
        return list
            .iter()
            .find(|i| i["id"].as_i64() == Some(id))
            .cloned()
            .ok_or_else(|| Fail::not_found(format!("There is no item {id}.")));
    }
    Ok(out)
}

/// `read` of the connection.
pub(super) fn read(engine: &Engine, args: &ReadArgs) -> Outcome {
    match fetch(engine, args, None)? {
        Value::Array(list) => page(list, args.limit, args.cursor.as_deref()),
        one => Ok(one),
    }
}

// ----- actions ----------------------------------------------------------------------------------

const CONTROL: [&str; 11] = [
    "pause",
    "resume",
    "add_time",
    "set_end",
    "end",
    "continue",
    "take_break",
    "postpone_break",
    "start_missed",
    "allow",
    "checkin",
];

/// The current session, or the finished one `id` names, which is corrected in the record.
fn of_record(engine: &Engine, id: Option<i64>) -> Outcome<Option<i64>> {
    let Some(id) = id else { return Ok(None) };
    let found = engine
        .focus_session(id)?
        .ok_or_else(|| Fail::not_found(format!("There is no session {id}.")))?;
    Ok((!found.status.is_active()).then_some(id))
}

fn control(engine: &Engine, args: &Value) -> Outcome {
    let mut map = object(
        args,
        &[
            "do", "session", "ms", "ends_ts", "subject", "minutes", "answer", "schedule_id", "day",
            "skip",
        ],
    )?;
    let session = take_id(&mut map, "session")?;
    let verb = map
        .remove("do")
        .and_then(|v| v.as_str().map(str::to_string))
        .filter(|v| CONTROL.contains(&v.as_str()))
        .ok_or_else(|| Fail::invalid(format!("do is one of {}.", CONTROL.join(", "))))?;
    if verb == "set_end" {
        let end = map
            .get("ends_ts")
            .ok_or_else(|| Fail::invalid("Give \"ends_ts\", a time or \"none\"."))?;
        let end = match end {
            Value::Null => Value::Null,
            Value::String(s) if s == "none" => Value::Null,
            given => json!(time_of(given)?),
        };
        map.insert("ends_ts".into(), end);
    }
    if let Some(day) = map.get("day") {
        let day = day_of(day)?;
        map.insert("day".into(), json!(day));
    }
    if verb == "postpone_break" {
        map.entry("skip").or_insert(json!(false));
    }
    map.insert("action".into(), json!(verb));
    let change: FocusAction = read_as(map)?;
    value(engine.focus_action(change, session)?)
}

fn edit(engine: &Engine, args: &Value) -> Outcome {
    let mut map = object(
        args,
        &[
            "id",
            "intention",
            "project",
            "project_id",
            "options",
            "reference",
        ],
    )?;
    let id = take_id(&mut map, "id")?;
    named_project(engine, &mut map)?;
    let patch: SessionPatch = read_as(map)?;
    match of_record(engine, id)? {
        Some(finished) => value(engine.focus_session_edit(finished, &patch)?),
        None => value(engine.focus_action(FocusAction::Edit { patch }, id)?),
    }
}

fn goal(engine: &Engine, args: &Value) -> Outcome {
    let mut map = object(args, &["do", "session", "id", "text", "todo_id", "done"])?;
    let session = take_id(&mut map, "session")?;
    let verb = map
        .remove("do")
        .ok_or_else(|| Fail::invalid("do is one of add, edit, done, remove."))?;
    map.insert("goal".into(), verb);
    let change: GoalChange = read_as(map)?;
    match of_record(engine, session)? {
        Some(finished) => value(engine.focus_session_goal(finished, &change)?),
        None => value(engine.focus_action(FocusAction::Goal { change }, session)?),
    }
}

fn skip(engine: &Engine, args: &Value) -> Outcome {
    let mut map = object(args, &["id", "day", "undo"])?;
    let id = need_id(&mut map)?;
    let undo = map.get("undo").and_then(Value::as_bool).unwrap_or(false);
    let day = match map.get("day") {
        Some(day) => day_of(day)?,
        None => {
            let planned = engine.focus_schedules()?;
            let found = planned
                .iter()
                .find(|p| p.schedule.id == id)
                .ok_or_else(|| Fail::not_found(format!("There is no planned session {id}.")))?;
            let next = if undo {
                found.skipped_day
            } else {
                found.next_ts.map(end_core::storage::day_of)
            };
            next.ok_or_else(|| Fail::invalid("There is no such day. Give \"day\"."))?
        }
    };
    let change = FocusAction::Skip {
        schedule_id: id,
        day,
        undo,
    };
    value(engine.focus_action(change, None)?)
}

fn deleted(gone: bool, what: &str) -> Outcome {
    if gone {
        Ok(json!({ "deleted": true }))
    } else {
        Err(Fail::not_found(format!("There is no such {what}.")))
    }
}

/// A time goal's project may be given by name.
fn goal_value(engine: &Engine, map: &mut Map<String, Value>) -> Outcome<()> {
    if map.get("field").and_then(Value::as_str) == Some("project")
        && let Some(given) = map.get("value")
    {
        let id = match given.as_str().and_then(|s| s.parse::<i64>().ok()) {
            Some(id) => project(engine, &json!(id))?,
            None => project(engine, given)?,
        };
        map.insert("value".into(), json!(id.to_string()));
    }
    Ok(())
}

fn act_raw(engine: &Engine, name: &str, args: &Value, hidden: Option<&Hidden>) -> Outcome {
    match name {
        "focus_start" => {
            let new = new_session(engine, args)?;
            value(engine.focus_action(FocusAction::Start { new }, None)?)
        }
        "focus_control" => control(engine, args),
        "focus_edit" => edit(engine, args),
        "focus_goal" => goal(engine, args),
        "schedule_create" | "schedule_update" => {
            let mut map = object(
                args,
                &[
                    "id", "name", "enabled", "day", "weekdays", "start", "start_minute", "session",
                ],
            )?;
            schedule_times(&mut map)?;
            if let Some(session) = map.get("session") {
                let session = value(new_session(engine, session)?)?;
                map.insert("session".into(), session);
            }
            if name == "schedule_create" {
                if map.contains_key("id") || map.contains_key("enabled") {
                    return Err(Fail::invalid("A new planned session takes no id or enabled."));
                }
                let new: NewSchedule = read_as(map)?;
                value(engine.focus_schedule_create(&new)?)
            } else {
                let id = need_id(&mut map)?;
                let patch: SchedulePatch = read_as(map)?;
                value(engine.focus_schedule_update(id, &patch)?)
            }
        }
        "schedule_delete" => {
            let id = need_id(&mut object(args, &["id"])?)?;
            deleted(engine.focus_schedule_delete(id)?, "planned session")
        }
        "schedule_skip" => skip(engine, args),
        "block_list_create" => {
            let new: NewBlockList = read_as(object(args, &["name", "mode", "items"])?)?;
            value(engine.block_list_create(&new)?)
        }
        "block_list_update" => {
            let mut map = object(args, &["id", "name", "mode", "items"])?;
            let id = need_id(&mut map)?;
            // New items replace all, so whoever cannot read them does not write them.
            if map.contains_key("items") && hidden.is_some_and(|h| !h.titles) {
                return Err(Fail::invalid(
                    "Changing a list's items needs window titles to be allowed for Endroll's AI.",
                ));
            }
            value(engine.block_list_update(id, &read_as(map)?)?)
        }
        "block_list_delete" => {
            let id = need_id(&mut object(args, &["id"])?)?;
            deleted(engine.block_list_delete(id)?, "list")
        }
        "todo_create" => {
            let mut map = object(
                args,
                &["title", "note", "project", "project_id", "reference"],
            )?;
            named_project(engine, &mut map)?;
            let new: NewTodo = read_as(map)?;
            value(engine.todo_add(&new)?)
        }
        "todo_update" => {
            let mut map = object(
                args,
                &[
                    "id", "title", "note", "project", "project_id", "done", "before", "reference",
                ],
            )?;
            let id = need_id(&mut map)?;
            named_project(engine, &mut map)?;
            let patch: TodoPatch = read_as(map)?;
            value(engine.todo_update(id, &patch)?)
        }
        "todo_delete" => {
            let id = need_id(&mut object(args, &["id"])?)?;
            deleted(engine.todo_delete(id)?, "to-do")
        }
        "time_goal_create" => {
            let mut map = object(args, &["direction", "ms", "per", "field", "value", "block"])?;
            goal_value(engine, &mut map)?;
            let new: NewTimeGoal = read_as(map)?;
            value(engine.time_goal_create(&new)?)
        }
        "time_goal_update" => {
            let mut map = object(args, &["id", "direction", "ms", "per", "block", "enabled"])?;
            let id = need_id(&mut map)?;
            let patch: TimeGoalPatch = read_as(map)?;
            value(engine.time_goal_update(id, &patch)?)
        }
        "time_goal_delete" => {
            let id = need_id(&mut object(args, &["id"])?)?;
            deleted(engine.time_goal_delete(id)?, "time goal")
        }
        other => Err(Fail::not_found(format!("There is no action {other}."))),
    }
}

/// An action; the caller has said who is acting.
pub(super) fn act(engine: &Engine, name: &str, args: &Value) -> Outcome {
    shaped_act(engine, name, args, None)
}

fn shaped_act(engine: &Engine, name: &str, args: &Value, hidden: Option<&Hidden>) -> Outcome {
    let mut out = act_raw(engine, name, args, hidden)?;
    shape(&mut out, &project_names(engine)?, hidden);
    Ok(out)
}

/// A read or an action for Endroll's Assistant.
pub(crate) fn for_assistant(
    engine: &Engine,
    name: &str,
    args: &Value,
    hidden: &Hidden,
) -> Result<Value, String> {
    let out = if is_read(name) {
        let text = |key: &str| args[key].as_str().map(str::to_string);
        let read = ReadArgs {
            what: name.to_string(),
            id: args["id"]
                .as_i64()
                .map(|n| n.to_string())
                .or_else(|| text("id")),
            query: text("query"),
            limit: None,
            cursor: None,
        };
        fetch(engine, &read, Some(hidden))
    } else {
        shaped_act(engine, name, args, Some(hidden))
    };
    out.map_err(|fail| fail.message)
}

// ----- descriptions -----------------------------------------------------------------------------

pub(crate) fn is_read(name: &str) -> bool {
    reads().iter().any(|e| e.name == name)
}

pub(crate) fn is_action(name: &str) -> bool {
    actions().iter().any(|e| e.name == name)
}

fn entry(name: &str, description: &str, properties: Value, required: &[&str]) -> protocol::Entry {
    protocol::Entry {
        name: name.into(),
        description: description.into(),
        args: json!({ "type": "object", "properties": properties, "required": required }),
    }
}

pub(crate) fn reads() -> Vec<protocol::Entry> {
    let text = |d: &str| json!({ "type": "string", "description": d });
    let one = || text("One id.");
    let days = "One day YYYY-MM-DD or a range YYYY-MM-DD..YYYY-MM-DD; today when left out.";
    let kind = |name: &str, description: &str, properties: Value| {
        entry(name, description, properties, &[])
    };
    vec![
        kind(
            "focus",
            "The current focus session with goals and time left, the one that can be continued, \
             missed and next planned ones. Durations in ms.",
            json!({}),
        ),
        kind(
            "focus_sessions",
            "Focus sessions with events and summary. query is days, or after:N for the sessions \
             finished with finish_no above N, in that order, each once.",
            json!({ "query": text(&format!("{days} Or after:N.")), "id": one() }),
        ),
        kind(
            "focus_schedules",
            "Planned sessions with their next start.",
            json!({ "id": one() }),
        ),
        kind(
            "block_lists",
            "Lists of applications and websites that sessions keep away (block) or only allow \
             (allow).",
            json!({ "id": one() }),
        ),
        kind(
            "todos",
            "To-dos by position. query is open for those not done, or after:N for everything \
             changed with change_no above N, deleted ones too.",
            json!({ "query": text("open or after:N."), "id": one() }),
        ),
        kind(
            "time_goals",
            "Time goals with the time used in the present day or week. ms is milliseconds.",
            json!({ "id": one() }),
        ),
        kind(
            "day_review",
            "Everything about one day: time per project, sessions, figures, time goals, to-dos \
             done. Quote these; never add up times.",
            json!({ "query": text("YYYY-MM-DD; today when left out.") }),
        ),
        kind(
            "figures",
            "Longest stretch, switches per hour, sessions and focus by hour of days.",
            json!({ "query": text(days) }),
        ),
    ]
}

pub(crate) fn actions() -> Vec<protocol::Entry> {
    let s = || json!({ "type": "string" });
    let n = || json!({ "type": "integer" });
    let b = || json!({ "type": "boolean" });
    let d = |d: &str| json!({ "type": "string", "description": d });
    let ms = |d: &str| json!({ "type": "integer", "description": d });
    let one = |v: &[&str]| json!({ "type": "string", "enum": v });
    let project = || d("A project's name; \"none\" for no project.");
    let options = || {
        json!({ "type": "object", "description":
            "list_id, break_every_ms, break_ms, checkin_every_ms; durations in ms." })
    };
    let reference = || {
        json!({ "type": "object", "description": "Your own name for it.",
                "properties": { "source": { "type": "string" }, "id": { "type": "string" } } })
    };
    let session = json!({
        "planned_ms": ms("Length in ms, 1 minute to 10 hours; left out: no end."),
        "intention": s(),
        "goals": { "type": "array", "description": "Texts, or {text, todo_id}.", "items": {} },
        "project": project(),
        "todo_id": n(),
        "options": options(),
        "reference": reference(),
    });
    let items = json!({ "type": "array", "description":
        "{kind: app|site, pattern: exe name or host[/path], action: close|minimize}.",
        "items": { "type": "object" } });
    let mode = || one(&["block", "allow"]);
    let weekdays = json!({ "type": "array", "items": one(&WEEKDAYS) });
    let planned = json!({
        "name": s(),
        "day": d("YYYY-MM-DD, for once. Give day or weekdays."),
        "weekdays": weekdays,
        "start": d("Local time HH:MM."),
        "session": { "type": "object", "description": "As the arguments of focus_start.",
                     "properties": session.clone() },
    });
    let with = |base: &Value, more: Value| flat(base.clone(), more);
    let id = json!({ "id": n() });
    let goal_times = json!({
        "direction": one(&["at_least", "at_most"]),
        "ms": ms("Amount of time in ms."),
        "per": one(&["day", "week"]),
        "block": b(),
    });
    vec![
        entry(
            "focus_start",
            "Starts a focus session and the owner's timer. Refused while one runs or is paused.",
            session,
            &[],
        ),
        entry(
            "focus_control",
            "Controls the current session. do: pause, resume, add_time (ms, may be negative), \
             set_end (ends_ts, a local time or none), end, continue, take_break (ms), \
             postpone_break (skip), start_missed (schedule_id, day), allow (subject, minutes), \
             checkin (answer).",
            json!({
                "do": one(&CONTROL),
                "session": ms("Refuse unless this is the current session's id."),
                "ms": ms("Milliseconds."),
                "ends_ts": d("Local time YYYY-MM-DD HH:MM, or none."),
                "skip": b(),
                "schedule_id": n(),
                "day": d("YYYY-MM-DD"),
                "subject": { "type": "object", "description": "{kind: app|site, name}." },
                "minutes": ms("Minutes; left out: the rest of the session."),
                "answer": one(&["on_track", "sidetracked", "not_now"]),
            }),
            &["do"],
        ),
        entry(
            "focus_edit",
            "Changes the given fields of the current session, or of the finished one id names.",
            json!({ "id": n(), "intention": s(), "project": project(), "options": options(),
                    "reference": reference() }),
            &[],
        ),
        entry(
            "focus_goal",
            "Changes goals. do: add (text or todo_id), edit (id, text), done (id, done), remove \
             (id). id is the goal's; session defaults to the current one.",
            json!({ "do": one(&["add", "edit", "done", "remove"]), "session": n(), "id": n(),
                    "text": s(), "todo_id": n(), "done": b() }),
            &["do"],
        ),
        entry(
            "schedule_create",
            "Plans a session once (day) or on weekdays.",
            planned.clone(),
            &["start"],
        ),
        entry(
            "schedule_update",
            "Changes the given fields of a planned session; session replaces all of it.",
            with(&planned, json!({ "id": n(), "enabled": b() })),
            &["id"],
        ),
        entry("schedule_delete", "Deletes a planned session.", id.clone(), &["id"]),
        entry(
            "schedule_skip",
            "Leaves out one day of a planned session, by default the next; undo takes it back.",
            json!({ "id": n(), "day": d("YYYY-MM-DD"), "undo": b() }),
            &["id"],
        ),
        entry(
            "block_list_create",
            "Adds a list of applications and websites.",
            json!({ "name": s(), "mode": mode(), "items": items.clone() }),
            &["name"],
        ),
        entry(
            "block_list_update",
            "Changes a list; items replaces all items. Applies to a running session at once.",
            json!({ "id": n(), "name": s(), "mode": mode(), "items": items }),
            &["id"],
        ),
        entry("block_list_delete", "Deletes a list.", id.clone(), &["id"]),
        entry(
            "todo_create",
            "Adds a to-do at the end.",
            json!({ "title": s(), "note": s(), "project": project(), "reference": reference() }),
            &["title"],
        ),
        entry(
            "todo_update",
            "Changes the given fields of a to-do; done ticks or reopens, before moves it (null: \
             last).",
            json!({ "id": n(), "title": s(), "note": s(), "project": project(), "done": b(),
                    "before": n(), "reference": reference() }),
            &["id"],
        ),
        entry(
            "todo_delete",
            "Deletes a to-do; it stays readable as deleted.",
            id.clone(),
            &["id"],
        ),
        entry(
            "time_goal_create",
            "Adds a time goal. value is a project name, exe name or host, as field says. block \
             keeps the application or site away at an at_most limit.",
            with(
                &goal_times,
                json!({ "field": one(&["project", "app", "site"]), "value": s() }),
            ),
            &["direction", "ms", "per", "field", "value"],
        ),
        entry(
            "time_goal_update",
            "Changes the given fields of a time goal.",
            with(&goal_times, json!({ "id": n(), "enabled": b() })),
            &["id"],
        ),
        entry("time_goal_delete", "Deletes a time goal.", id, &["id"]),
    ]
}
