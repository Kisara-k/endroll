//! What a connected agent does directly: what the owner can do by hand. Each change is recorded as its own.
//! Deleting a screenshot, and deleting more than [`DELETE_LIMIT`] records in one call, wait for
//! the owner (`approval`).

use std::path::{Path, PathBuf};

use agent_kit::AgentName;
use agent_kit::connect::caller;
use agent_kit::connect::protocol::{self, ActionArgs};
use end_core::ipc::CountdownAction;
use end_time::history::{Origin, RequestId, RequestState};
use end_time::{
    Actor, EntryPatch, NewAssignment, NewRule, ProjectPatch, RuleField, RulePatch, TimeDb,
};
use serde_json::{Value, json};

use super::approval::{DELETE, DELETE_SCREENSHOT};
use super::focus;
use super::functions::{Fail, Outcome, needs_approval, parse, value};
use super::read::{item, parse_day, project_names, range, shot, stamp, time_of};
use crate::engine::{Caller, DELETE_LIMIT, Engine, Guard, Target, Verdict};

/// How the time record stores what the calling agent makes.
fn maker() -> Caller {
    Caller {
        created_by: match caller().as_str() {
            "" => "agent",
            name => name,
        },
        source: "agent",
    }
}

/// Run `f` with its changes recorded as the calling agent's.
pub(super) fn as_caller<T>(engine: &Engine, f: impl FnOnce(&Engine) -> T) -> T {
    engine.acting(Actor::agent(caller().as_str()), None, f)
}

/// The history of the time record, through a connection of its own.
pub(super) fn time_db(engine: &Engine) -> Outcome<TimeDb> {
    TimeDb::open(&engine.home().join("time.db"))
        .map_err(|e| Fail::new("io", format!("The time record could not be opened: {e}")))
}

fn text<'a>(args: &'a Value, key: &str) -> Outcome<&'a str> {
    args[key]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| Fail::invalid(format!("Give \"{key}\".")))
}

fn optional<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args[key].as_str().filter(|s| !s.trim().is_empty())
}

fn number(given: &Value) -> Option<i64> {
    given
        .as_i64()
        .or_else(|| given.as_str().and_then(|s| s.trim().parse().ok()))
}

fn id(args: &Value) -> Outcome<i64> {
    number(&args["id"]).ok_or_else(|| Fail::invalid("Give \"id\", a whole number."))
}

/// `ids`, or the one `id`.
fn ids(args: &Value) -> Outcome<Vec<i64>> {
    let given = match &args["ids"] {
        Value::Array(list) => list.clone(),
        Value::Null => vec![args["id"].clone()],
        one => vec![one.clone()],
    };
    let mut out = Vec::new();
    for one in &given {
        let id = number(one).ok_or_else(|| Fail::invalid("Give \"ids\", whole numbers."))?;
        if !out.contains(&id) {
            out.push(id);
        }
    }
    Ok(out)
}

fn words(args: &Value, key: &str) -> Vec<String> {
    match &args[key] {
        Value::Array(list) => list
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect(),
        Value::String(one) => vec![one.clone()],
        _ => Vec::new(),
    }
}

/// A project given by id or name.
pub(super) fn project(engine: &Engine, given: &Value) -> Outcome<i64> {
    let projects = engine.projects(true)?;
    let wanted = given.as_str().map(|s| s.trim().to_lowercase());
    projects
        .iter()
        .find(|p| {
            given.as_i64() == Some(p.id)
                || wanted.as_deref() == Some(p.name.to_lowercase().as_str())
        })
        .map(|p| p.id)
        .ok_or_else(|| Fail::not_found(format!("There is no project {given}.")))
}

/// `project` of a call: absent leaves it, `"none"` clears it.
pub(super) fn project_field(engine: &Engine, args: &Value) -> Outcome<Option<Option<i64>>> {
    match &args["project"] {
        Value::Null => Ok(None),
        Value::String(s) if s.trim().is_empty() || s.trim().eq_ignore_ascii_case("none") => {
            Ok(Some(None))
        }
        given => Ok(Some(Some(project(engine, given)?))),
    }
}

fn rule_field(given: &str) -> Outcome<RuleField> {
    match given {
        "app" => Ok(RuleField::App),
        "title" => Ok(RuleField::Title),
        "site" => Ok(RuleField::Site),
        _ => Err(Fail::invalid("field is \"app\", \"title\" or \"site\".")),
    }
}

/// `"now"`, `"always"`, a day or a time.
fn rule_start(given: &Value) -> Outcome<Option<i64>> {
    match given.as_str().map(str::trim) {
        Some("now") => Ok(Some(end_core::now_ms())),
        Some("always") => Ok(None),
        Some(day) if parse_day(day).is_ok() => Ok(Some(range(Some(day))?.start)),
        _ => time_of(given).map(Some),
    }
}

/// The records of `kind` that exist among `ids`, and what goes with them.
fn targets(engine: &Engine, kind: &str, ids: &[i64]) -> Outcome<Vec<Target>> {
    let mut keys = Vec::new();
    match kind {
        "entry" => {
            for id in ids {
                if engine.entry(*id)?.is_some() {
                    keys.push(format!("entry/{id}"));
                }
            }
        }
        "project" => {
            let (rules, assignments) = (engine.rules()?, engine.assignments()?);
            for p in engine.projects(true)? {
                if !ids.contains(&p.id) {
                    continue;
                }
                keys.push(format!("project/{}", p.id));
                keys.extend(
                    rules
                        .iter()
                        .filter(|r| r.project_id == p.id)
                        .map(|r| format!("rule/{}", r.id)),
                );
                keys.extend(
                    assignments
                        .iter()
                        .filter(|a| a.project_id == p.id)
                        .map(|a| format!("assignment/{}", a.id)),
                );
            }
        }
        _ => keys.extend(ids.iter().map(|id| format!("{kind}/{id}"))),
    }
    Ok(keys
        .into_iter()
        .map(|key| Target {
            key,
            label: String::new(),
            named: false,
        })
        .collect())
}

fn plural(kind: &str, count: usize) -> String {
    match (kind, count) {
        (_, 1) => format!("1 {kind}"),
        ("entry", n) => format!("{n} entries"),
        (kind, n) => format!("{n} {kind}s"),
    }
}

/// Delete `ids` of one kind as `agent`, several as one request in the history. Returns how many went
/// and that request.
pub(super) fn delete(
    engine: &Engine,
    agent: AgentName,
    kind: &str,
    ids: &[i64],
) -> Outcome<(usize, Option<i64>)> {
    let remove = |e: &Engine, id| match kind {
        "entry" => e.entry_delete(id),
        "project" => e.project_delete(id),
        "tag" => e.tag_delete(id),
        "rule" => e.rule_delete(id),
        "assignment" => e.assignment_delete(id),
        other => Err(format!("Endroll cannot delete a {other}.")),
    };
    let group = match ids.len() {
        0 | 1 => None,
        n => {
            let title = format!("{agent}: Deleted {}", plural(kind, n));
            let db = time_db(engine)?;
            let id = db
                .journal()
                .map_err(|e| Fail::new("io", e.to_string()))?
                .begin_request(Origin::Agent(agent), &title)
                .map_err(|e| Fail::new("io", e.to_string()))?;
            Some(id.0)
        }
    };
    let actor = Actor::agent(agent.as_str());
    let done = engine.acting(actor, group.map(RequestId), |e| {
        ids.iter()
            .try_fold(0, |n, id| remove(e, *id).map(|gone| n + usize::from(gone)))
    });
    if let Some(id) = group {
        let state = match &done {
            Ok(_) => RequestState::Done,
            Err(e) => RequestState::Stopped(e.clone()),
        };
        engine.journal_state(id, state)?;
    }
    Ok((done?, group))
}

/// A delete action: at once, or held for the owner when it is more than a few things.
fn delete_action(engine: &Engine, kind: &str, args: &Value) -> Outcome {
    let ids = ids(args)?;
    let targets = targets(engine, kind, &ids)?;
    if targets.is_empty() {
        return Err(Fail::not_found(format!("There is no such {kind}.")));
    }
    if Guard::default().check(&targets) != Verdict::Allow {
        let what = match targets.len() {
            n if n == ids.len() => plural(kind, n),
            n => format!(
                "{} with what belongs to them, {n} things",
                plural(kind, ids.len())
            ),
        };
        let question = format!(
            "{} asks to delete {what}. That is more than {DELETE_LIMIT} things at once. \
             You can undo it afterwards.",
            caller()
        );
        let request = engine.hold_for_approval(
            format!("{}: delete {what}", caller()),
            DELETE,
            json!({ "kind": kind, "ids": ids }),
            question,
            ["Keep them", "Delete them"],
        )?;
        return Ok(needs_approval(request));
    }
    let (deleted, _) = delete(engine, caller(), kind, &ids)?;
    Ok(json!({ "deleted": deleted }))
}

fn delete_screenshot(engine: &Engine, args: &Value) -> Outcome {
    let found = shot(engine, &id(args)?.to_string())?;
    let question = format!(
        "{} asks to delete the screenshot of {} ({}). This cannot be undone.",
        caller(),
        stamp(found.ts),
        found.app_name
    );
    let request = engine.hold_for_approval(
        format!("{}: delete a screenshot", caller()),
        DELETE_SCREENSHOT,
        json!({ "id": found.id }),
        question,
        ["Keep it", "Delete it"],
    )?;
    Ok(needs_approval(request))
}

fn absolute(args: &Value) -> Outcome<PathBuf> {
    let path = Path::new(text(args, "path")?);
    if !path.is_absolute() {
        return Err(Fail::invalid("Give the full path of the file."));
    }
    Ok(path.to_path_buf())
}

fn timer(engine: &Engine, name: &str, args: &Value) -> Outcome {
    let names = |engine| project_names(engine);
    match name {
        "timer_start" => {
            let project = project_field(engine, args)?.flatten();
            let description = args["description"].as_str().unwrap_or_default().to_string();
            let entry = as_caller(engine, |e| {
                e.timer_start(maker(), project, description, words(args, "tags"))
            })?;
            item(entry, &names(engine)?)
        }
        "timer_stop" => match as_caller(engine, |e| e.timer_stop())? {
            Some(entry) => item(entry, &names(engine)?),
            None => Ok(json!({ "stopped": null })),
        },
        _ => {
            let id = id(args)?;
            let entry = as_caller(engine, |e| e.entry_continue(maker(), id))?;
            item(entry, &names(engine)?)
        }
    }
}

fn entry(engine: &Engine, name: &str, args: &Value) -> Outcome {
    let entry = match name {
        "entry_add" => {
            let start = time_of(&args["start"])?;
            let end = time_of(&args["end"])?;
            let project = project_field(engine, args)?.flatten();
            let description = args["description"].as_str().unwrap_or_default().to_string();
            as_caller(engine, |e| {
                e.entry_add(
                    maker(),
                    start,
                    end,
                    project,
                    description,
                    words(args, "tags"),
                )
            })?
        }
        "entry_update" => {
            let id = id(args)?;
            let time = |key: &str| {
                (!args[key].is_null())
                    .then(|| time_of(&args[key]))
                    .transpose()
            };
            let patch = EntryPatch {
                start_ts: time("start")?,
                end_ts: time("end")?,
                description: args["description"].as_str().map(str::to_string),
                project_id: project_field(engine, args)?,
                tags: args["tags"].is_array().then(|| words(args, "tags")),
            };
            as_caller(engine, |e| e.entry_update(id, &patch))?
        }
        _ => {
            let start = time_of(&args["start"])?;
            let end = time_of(&args["end"])?;
            let day = range(Some(&stamp(start)[..10]))?;
            // Times are given to the minute.
            let same = |a: i64, b: i64| a / 60_000 == b / 60_000;
            let found = engine
                .suggestions(day.start, day.end)?
                .into_iter()
                .find(|s| same(s.start_ts, start) && same(s.end_ts, end))
                .ok_or_else(|| {
                    Fail::not_found("There is no such suggestion. Read suggestions again.")
                })?;
            let description = args["description"].as_str().unwrap_or_default().to_string();
            as_caller(engine, |e| {
                e.entry_add(
                    maker(),
                    found.start_ts,
                    found.end_ts,
                    Some(found.project_id),
                    description,
                    Vec::new(),
                )
            })?
        }
    };
    item(entry, &project_names(engine)?)
}

fn organise(engine: &Engine, name: &str, args: &Value) -> Outcome {
    match name {
        "project_create" => {
            let title = text(args, "name")?;
            value(as_caller(engine, |e| {
                e.project_create(title, optional(args, "color"))
            })?)
        }
        "project_update" => {
            let id = id(args)?;
            let patch = ProjectPatch {
                name: optional(args, "name").map(str::to_string),
                color: optional(args, "color").map(str::to_string),
                archived: args["archived"].as_bool(),
                ..Default::default()
            };
            value(as_caller(engine, |e| e.project_update(id, &patch))?)
        }
        "tag_rename" => {
            let id = id(args)?;
            let title = text(args, "name")?;
            value(as_caller(engine, |e| e.tag_rename(id, title))?)
        }
        "rule_create" => {
            let project_id = project(engine, &args["project"])?;
            let field = rule_field(text(args, "field")?)?;
            let from_ts = match &args["from"] {
                Value::Null => None,
                given => rule_start(given)?,
            };
            // Before every other rule unless a place is given, as the Assistant does.
            let first = engine.rules()?.iter().map(|r| r.priority).min();
            let rule = NewRule {
                project_id,
                field,
                pattern: text(args, "pattern")?.to_string(),
                priority: args["priority"]
                    .as_i64()
                    .unwrap_or_else(|| first.map_or(0, |p| p.saturating_sub(1))),
                enabled: args["enabled"].as_bool().unwrap_or(true),
            };
            value(as_caller(engine, |e| {
                e.rule_create(maker(), &rule, from_ts)
            })?)
        }
        "rule_update" => {
            let id = id(args)?;
            let patch = RulePatch {
                project_id: project_field(engine, args)?.flatten(),
                field: optional(args, "field").map(rule_field).transpose()?,
                pattern: optional(args, "pattern").map(str::to_string),
                priority: args["priority"].as_i64(),
                enabled: args["enabled"].as_bool(),
                from_ts: (!args["from"].is_null())
                    .then(|| rule_start(&args["from"]))
                    .transpose()?,
            };
            value(as_caller(engine, |e| e.rule_update(id, &patch))?)
        }
        _ => {
            let assignment = NewAssignment {
                start_ts: time_of(&args["start"])?,
                end_ts: time_of(&args["end"])?,
                app: text(args, "app")?.to_string(),
                title: optional(args, "title").map(str::to_string),
                site: optional(args, "site").map(str::to_string),
                project_id: project(engine, &args["project"])?,
                source: String::new(),
            };
            value(as_caller(engine, |e| {
                e.assignment_create(maker(), assignment)
            })?)
        }
    }
}

fn recorder(engine: &Engine, args: &Value) -> Outcome {
    let command = text(args, "command")?;
    // Ending the recorder stops all recording: the tray and the window do that.
    const ALLOWED: [&str; 6] = [
        "pause",
        "resume",
        "pause_screenshots",
        "resume_screenshots",
        "pause_tracking",
        "resume_tracking",
    ];
    if !ALLOWED.contains(&command) {
        return Err(Fail::invalid(format!(
            "command is one of {}.",
            ALLOWED.join(", ")
        )));
    }
    let status = engine
        .recorder_command(command)?
        .ok_or_else(|| Fail::new("unavailable", "The recorder is not running."))?;
    value(status)
}

pub(super) fn run(engine: &Engine, call: ActionArgs) -> Outcome {
    let args = call.args;
    match call.name.as_str() {
        name @ ("timer_start" | "timer_stop" | "entry_continue") => timer(engine, name, &args),
        name @ ("entry_add" | "entry_update" | "suggestion_accept") => entry(engine, name, &args),
        name @ ("project_create" | "project_update" | "tag_rename" | "rule_create"
        | "rule_update" | "assignment_create") => organise(engine, name, &args),
        "entry_delete" => delete_action(engine, "entry", &args),
        "project_delete" => delete_action(engine, "project", &args),
        "tag_delete" => delete_action(engine, "tag", &args),
        "rule_delete" => delete_action(engine, "rule", &args),
        "assignment_delete" => delete_action(engine, "assignment", &args),
        "delete_screenshot" => delete_screenshot(engine, &args),
        name if focus::is_action(name) => as_caller(engine, |e| focus::act(e, name, &args)),
        "countdown" => {
            let action: CountdownAction = parse(args)?;
            let status = as_caller(engine, |e| e.countdown_action(action))?;
            Ok(json!({ "countdowns": value(status.countdowns)? }))
        }
        "recorder" => recorder(engine, &args),
        "export_csv" => {
            let days = range(Some(text(&args, "range")?))?;
            let path = absolute(&args)?;
            if path.exists() {
                return Err(Fail::invalid(
                    "That file exists. Name a new one; Endroll overwrites nothing for you.",
                ));
            }
            let rows = engine.export_csv(days.start, days.end, None, &path)?;
            Ok(json!({ "rows": rows, "path": path }))
        }
        "import_csv" => {
            let path = absolute(&args)?;
            value(as_caller(engine, |e| e.import_csv(maker(), &path))?)
        }
        "resolve_away" => {
            let discard = args["discard"]
                .as_bool()
                .ok_or_else(|| Fail::invalid("Give \"discard\", true or false."))?;
            let status = value(engine.recorder_status())?;
            let from_ts = status["away"]["from_ts"]
                .as_i64()
                .ok_or_else(|| Fail::not_found("No time away waits for an answer."))?;
            value(as_caller(engine, |e| e.resolve_away(from_ts, discard))?)
        }
        other => Err(Fail::not_found(format!("There is no action {other}."))),
    }
}

/// The actions `describe` lists.
pub(super) fn offered() -> Vec<protocol::Entry> {
    let s = || json!({ "type": "string" });
    let n = || json!({ "type": "integer" });
    let ids = || json!({ "type": "array", "items": { "type": "integer" } });
    let tags = || json!({ "type": "array", "items": { "type": "string" } });
    let flag = || json!({ "type": "boolean" });
    let at = || json!({ "type": "string", "description": "Local time YYYY-MM-DD HH:MM." });
    let project =
        || json!({ "type": "string", "description": "A project's name; \"none\" for no project." });
    let offer =
        |name: &str, description: &str, properties: Value, required: &[&str]| protocol::Entry {
            name: name.into(),
            description: description.into(),
            args: json!({ "type": "object", "properties": properties, "required": required }),
        };
    vec![
        offer(
            "timer_start",
            "Starts the owner's timer; a running one stops first.",
            json!({ "project": project(), "description": s(), "tags": tags() }),
            &[],
        ),
        offer("timer_stop", "Stops the owner's timer.", json!({}), &[]),
        offer(
            "entry_continue",
            "Starts a timer like a finished entry of the owner.",
            json!({ "id": n() }),
            &["id"],
        ),
        offer(
            "entry_add",
            "Adds a finished entry.",
            json!({ "start": at(), "end": at(), "project": project(), "description": s(),
                    "tags": tags() }),
            &["start", "end"],
        ),
        offer(
            "entry_update",
            "Changes the given fields of an entry.",
            json!({ "id": n(), "start": at(), "end": at(), "project": project(),
                    "description": s(), "tags": tags() }),
            &["id"],
        ),
        offer(
            "entry_delete",
            "Deletes entries. More than five at once waits for the owner's yes.",
            json!({ "ids": ids() }),
            &["ids"],
        ),
        offer(
            "suggestion_accept",
            "Adds the suggested entry with this start and end.",
            json!({ "start": at(), "end": at(), "description": s() }),
            &["start", "end"],
        ),
        offer(
            "project_create",
            "Adds a project.",
            json!({ "name": s(), "color": s() }),
            &["name"],
        ),
        offer(
            "project_update",
            "Renames, recolours (#rrggbb) or archives a project.",
            json!({ "id": n(), "name": s(), "color": s(), "archived": flag() }),
            &["id"],
        ),
        offer(
            "project_delete",
            "Deletes projects with their rules and assignments; entries stay.",
            json!({ "ids": ids() }),
            &["ids"],
        ),
        offer(
            "tag_rename",
            "Renames a tag; onto an existing name the two merge.",
            json!({ "id": n(), "name": s() }),
            &["id", "name"],
        ),
        offer(
            "tag_delete",
            "Removes tags from every entry and forgets them.",
            json!({ "ids": ids() }),
            &["ids"],
        ),
        offer(
            "rule_create",
            "Adds a rule. from is now, always (the default) or a day.",
            json!({ "project": project(), "field": { "type": "string", "enum": ["app", "title", "site"] },
                    "pattern": s(), "from": s(), "priority": n(), "enabled": flag() }),
            &["project", "field", "pattern"],
        ),
        offer(
            "rule_update",
            "Changes the given fields of a rule.",
            json!({ "id": n(), "project": project(), "field": s(), "pattern": s(),
                    "priority": n(), "enabled": flag(), "from": s() }),
            &["id"],
        ),
        offer(
            "rule_delete",
            "Deletes rules.",
            json!({ "ids": ids() }),
            &["ids"],
        ),
        offer(
            "assignment_create",
            "Assigns the activity of one application in a time range to a project, optionally only \
             of one website.",
            json!({ "start": at(), "end": at(), "app": s(), "title": s(), "site": s(),
                    "project": project() }),
            &["start", "end", "app", "project"],
        ),
        offer(
            "assignment_delete",
            "Removes assignments.",
            json!({ "ids": ids() }),
            &["ids"],
        ),
        offer(
            "countdown",
            "Adds, changes, removes or controls a countdown. action is add (name, duration_ms, \
             start), update (id, name, duration_ms, repeat, overtime), remove (id), command (id, \
             command: start, pause, resume, reset, restart, stop or {\"add_time\": ms}) or show \
             (id).",
            json!({ "action": s(), "id": n(), "name": s(), "duration_ms": n(), "start": flag(),
                    "repeat": flag(), "overtime": flag(), "command": {} }),
            &["action"],
        ),
        offer(
            "recorder",
            "Pauses or resumes recording: pause, resume, pause_screenshots, resume_screenshots, \
             pause_tracking or resume_tracking. Screenshots are off at every start of the \
             recorder: resume_screenshots turns them on, and resume alone does not.",
            json!({ "command": s() }),
            &["command"],
        ),
        offer(
            "export_csv",
            "Writes the owner's entries of a range to a new CSV file.",
            json!({ "range": { "type": "string", "description": "YYYY-MM-DD..YYYY-MM-DD" },
                    "path": s() }),
            &["range", "path"],
        ),
        offer(
            "import_csv",
            "Adds the entries of a CSV file.",
            json!({ "path": s() }),
            &["path"],
        ),
        offer(
            "resolve_away",
            "Answers the time away that waits: discard it or keep it.",
            json!({ "discard": flag() }),
            &["discard"],
        ),
        offer(
            "delete_screenshot",
            "Asks the owner to delete a screenshot; always waits for their yes.",
            json!({ "id": n() }),
            &["id"],
        ),
    ]
    .into_iter()
    .chain(focus::actions())
    .collect()
}
