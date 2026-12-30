//! `settings` and `history` for a connected agent. The privacy switches and its own access are refused
//! (R53), lowering how long things are kept waits for the owner, and no undo of its own writes any
//! of these.

use agent_kit::AgentName;
use agent_kit::connect::caller;
use agent_kit::connect::protocol::{HistoryArgs, SettingInfo, SettingsArgs};
use end_core::Settings;
use end_time::Actor;
use end_time::history::{Filter, Target as Record};
use serde_json::{Map, Value, json};

use super::actions::{as_caller, time_db};
use super::approval::SET_SETTING;
use super::functions::{Fail, Outcome, needs_approval, request_number, value};
use super::read::page;
use crate::ai::model::{ASSISTANT, SORT_ACTIVITY};
use crate::engine::{Engine, HistoryPage, UndoResult, owner_only};

const PRESET: &str = "preset.";
const AUTOSTART: &str = "autostart";
const ACCESS: &str = "agent_access";
/// How long things are kept: lowering one deletes, so the owner says yes first. 0 keeps.
const LIMITS: [&str; 3] = [
    "retention_days",
    "max_storage_mb",
    "activity_retention_days",
];
/// Journal target kind of a setting.
const SETTING: &str = "setting";

fn description(key: &str) -> &str {
    match key {
        "archive_dir" => "Folder of the screenshots; empty means the default.",
        "keyboard_mode" => "typing_pause, every_key or action_keys.",
        "capture_scope" => "active_window, active_monitor or all_monitors.",
        "window_method" => {
            "Picture of a window: window (drawn by itself), screen (cut out of the screen) or both."
        }
        "watched_windows" => {
            "Windows with screenshots of their own when they change: app (executable), title (text it contains, empty for all), on, size (width and height, or null)."
        }
        "watch_interval_ms" => {
            "Milliseconds between two looks at a watched window that has no time of its own."
        }
        "video" => {
            "Videos of windows: fps (30 or 60), quality (standard or high), sound, cursor, fewer_screenshots."
        }
        "window_sizes" => "Window sizes offered in the viewer: name, width, height.",
        "quality" => "Image quality, 1 to 100.",
        "retention_days" => "Screenshots older than this many days are deleted; 0 keeps them.",
        "max_storage_mb" => "Most space the screenshots take, in MB; 0 means no limit.",
        "activity_retention_days" => "Activity older than this many days is deleted; 0 keeps it.",
        "excluded_apps" => "Applications that are never captured or named.",
        "excluded_sites" => "Websites whose time is recorded without a name.",
        "excluded_titles" => "Texts; a window title that contains one is recorded without a name.",
        "record_sites" => "Whether the website of a browser period is recorded.",
        "presence" => "Whether a video or a call counts as being there without input.",
        "presence_limit_min" => "Longest time without input that counts as being there, minutes.",
        "breaks" => {
            "Suggested breaks: every_min (0 is off), length_min, always (outside sessions)."
        }
        "checkin_every_min" => "Minutes between check-ins of a new session; 0 is off.",
        "focus_notice_min" => "Minutes of notice before a planned session; 0 is off.",
        "allow_wait_s" => "Seconds before something blocked can be allowed.",
        "agent_window_titles" => {
            "Whether agents using the command-line program may read window titles."
        }
        "ai_window_titles" => "Whether Endroll's own AI may receive window titles.",
        "track_activity" => "Whether activity periods are recorded.",
        "idle_after_s" => "Seconds without input that end an activity period.",
        "timer_hotkey" => "Global shortcut of the timer.",
        "countdown" => "Countdown timers: tray indicator, presets, notification, shortcut.",
        AUTOSTART => "Whether Endroll starts with Windows.",
        ACCESS => "Whether connected agents can use Endroll.",
        other => other,
    }
}

fn kind_of(value: &Value) -> &'static str {
    match value {
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "list",
        _ => "object",
    }
}

fn info_of(key: &str, current: Value) -> SettingInfo {
    let mut description = description(key).to_string();
    if owner_only(key) {
        description.push_str(" Read only: the owner changes it in Endroll.");
    }
    SettingInfo {
        key: key.to_string(),
        kind: kind_of(&current).to_string(),
        description,
        value: Some(current),
        secret: false,
    }
}

fn fields(settings: &Settings) -> Outcome<Map<String, Value>> {
    match value(settings)? {
        Value::Object(map) => Ok(map),
        _ => Err(Fail::new("io", "The settings could not be written down.")),
    }
}

/// Every key of the settings file, then the two that live elsewhere.
pub(super) fn current(engine: &Engine) -> Outcome<Vec<SettingInfo>> {
    let mut out: Vec<SettingInfo> = fields(&engine.settings()?)?
        .into_iter()
        .map(|(key, current)| info_of(&key, current))
        .collect();
    out.push(info_of(AUTOSTART, json!(engine.autostart())));
    out.push(info_of(ACCESS, json!(engine.agent_access()?)));
    Ok(out)
}

/// [`current`] and the preset each of Endroll's AI tasks uses.
pub(super) async fn info(engine: &Engine) -> Outcome<Vec<SettingInfo>> {
    let mut out = current(engine)?;
    // Without the shared models file there are no presets to show; the rest still is.
    let Ok(models) = engine.model().ui("get", json!({})).await else {
        return Ok(out);
    };
    let ids: Vec<&str> = models["presets"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|p| p["id"].as_str())
        .collect();
    for task in [ASSISTANT, SORT_ACTIVITY] {
        out.push(SettingInfo {
            key: format!("{PRESET}{task}"),
            kind: "string".to_string(),
            description: format!(
                "Model preset of {}: one of {}.",
                models["tasks"][task]["name"].as_str().unwrap_or(task),
                ids.join(", ")
            ),
            value: Some(models["tasks"][task]["preset"].clone()),
            secret: false,
        });
    }
    Ok(out)
}

/// The newest history change of one setting.
fn newest_change(engine: &Engine, key: &str) -> Outcome<Option<String>> {
    let db = time_db(engine)?;
    let journal = db.journal().map_err(|e| Fail::new("io", e.to_string()))?;
    let versions = journal
        .versions(&Record::new(SETTING, key))
        .map_err(|e| Fail::new("io", e.to_string()))?;
    Ok(versions.first().map(|v| v.change.0.to_string()))
}

/// Every field of `wanted` is in `got`, so that reading it dropped nothing.
fn kept(wanted: &Value, got: &Value) -> bool {
    match (wanted, got) {
        (Value::Object(w), Value::Object(g)) => w
            .iter()
            .all(|(k, v)| g.get(k).is_some_and(|other| kept(v, other))),
        (Value::Number(w), Value::Number(g)) => w.as_f64() == g.as_f64(),
        _ => wanted == got,
    }
}

/// `given` laid over `base`, object by object.
fn overlay(base: &mut Value, given: Value) {
    match (base, given) {
        (Value::Object(base), Value::Object(given)) => {
            for (key, value) in given {
                overlay(base.entry(key).or_insert(Value::Null), value);
            }
        }
        (base, given) => *base = given,
    }
}

/// The settings with `key` set to `given`. A value the settings would silently replace by a
/// default is refused.
fn changed(engine: &Engine, key: &str, given: Value) -> Outcome<Settings> {
    let mut map = fields(&engine.settings()?)?;
    let slot = map
        .get_mut(key)
        .ok_or_else(|| Fail::not_found(format!("There is no setting {key}.")))?;
    overlay(slot, given);
    let wanted = slot.clone();
    let unfit = || Fail::invalid(format!("That value does not fit {key}."));
    let settings: Settings = serde_json::from_value(Value::Object(map)).map_err(|_| unfit())?;
    let read = fields(&settings)?;
    if !read.get(key).is_some_and(|got| kept(&wanted, got)) {
        return Err(unfit());
    }
    Ok(settings.normalized())
}

fn lowers(before: &Value, after: &Value) -> bool {
    let (before, after) = (before.as_u64().unwrap_or(0), after.as_u64().unwrap_or(0));
    after != 0 && (before == 0 || after < before)
}

/// Apply one key of the settings file as `agent`. Also what an approved lowering does.
pub(super) fn apply(engine: &Engine, agent: AgentName, key: &str, given: Value) -> Outcome {
    let before = fields(&engine.settings()?)?.get(key).cloned();
    let settings = changed(engine, key, given)?;
    let saved = engine.acting(Actor::agent(agent.as_str()), None, |e| {
        e.save_settings(settings)
    })?;
    let after = fields(&saved)?.get(key).cloned();
    let change_id = if before == after {
        None
    } else {
        newest_change(engine, key)?
    };
    Ok(json!({ "before": before, "after": after, "change_id": change_id }))
}

async fn set(engine: &Engine, key: &str, given: Value) -> Outcome {
    if owner_only(key) {
        return Err(Fail::invalid(format!(
            "{key} can only be changed by the owner, in Endroll."
        )));
    }
    if let Some(task) = key.strip_prefix(PRESET) {
        if ![ASSISTANT, SORT_ACTIVITY].contains(&task) {
            return Err(Fail::not_found(format!("There is no setting {key}.")));
        }
        let failed = |e: agent_kit::models::Error| Fail::new(e.kind(), e.to_string());
        let models = engine.model();
        let before =
            models.ui("get", json!({})).await.map_err(failed)?["tasks"][task]["preset"].clone();
        let done = models
            .ui("set_task", json!({ "task": task, "preset": given }))
            .await
            .map_err(failed)?;
        let change = done["change_id"].as_str().map(|id| format!("models:{id}"));
        return Ok(json!({ "before": before, "after": given, "change_id": change }));
    }
    if key == AUTOSTART {
        let on = given
            .as_bool()
            .ok_or_else(|| Fail::invalid("Give true or false."))?;
        let before = engine.autostart();
        as_caller(engine, |e| e.set_autostart(on))?;
        let change_id = if before == on {
            None
        } else {
            newest_change(engine, key)?
        };
        return Ok(json!({ "before": before, "after": on, "change_id": change_id }));
    }
    if LIMITS.contains(&key) {
        let before = fields(&engine.settings()?)?[key].clone();
        let after = fields(&changed(engine, key, given.clone())?)?[key].clone();
        if lowers(&before, &after) {
            let question = format!(
                "{} asks to change {} from {before} to {after} (0 keeps everything). \
                 What is older or larger is deleted and cannot be brought back.",
                caller(),
                key.replace('_', " ")
            );
            let request = engine.hold_for_approval(
                format!("{}: change {}", caller(), key.replace('_', " ")),
                SET_SETTING,
                json!({ "key": key, "value": after }),
                question,
                ["Keep the current limit", "Lower the limit"],
            )?;
            return Ok(needs_approval(request));
        }
    }
    apply(engine, caller(), key, given)
}

pub(super) async fn settings(engine: &Engine, args: SettingsArgs) -> Outcome {
    let all = info(engine).await?;
    let known = |key: &str| {
        all.iter()
            .find(|s| s.key == key)
            .ok_or_else(|| Fail::not_found(format!("There is no setting {key}.")))
    };
    let key = || {
        args.key
            .as_deref()
            .ok_or_else(|| Fail::invalid("Give \"key\"."))
    };
    match args.op.as_str() {
        "list" => value(&all),
        "get" => match args.key.as_deref() {
            Some(key) => Ok(known(key)?.value.clone().unwrap_or(Value::Null)),
            None => Ok(Value::Object(
                all.iter()
                    .map(|s| (s.key.clone(), s.value.clone().unwrap_or(Value::Null)))
                    .collect(),
            )),
        },
        "set" => {
            let key = key()?;
            known(key)?;
            let given = args
                .value
                .clone()
                .ok_or_else(|| Fail::invalid("Give \"value\"."))?;
            set(engine, key, given).await
        }
        other => Err(Fail::invalid(format!("settings has no operation {other}."))),
    }
}

/// The history request an id means: `h5` is one of the history itself, `5` a request to
/// Endroll's AI.
fn journal_request(engine: &Engine, id: &str) -> Outcome<i64> {
    let missing = || Fail::not_found(format!("There is no request {id}."));
    match id.strip_prefix('h') {
        Some(number) => number.parse().map_err(|_| missing()),
        None => engine
            .request(request_number(id)?)?
            .history_id
            .ok_or_else(|| Fail::not_found("That request changed nothing.")),
    }
}

pub(super) fn history_list(
    engine: &Engine,
    id: Option<&str>,
    limit: Option<usize>,
    cursor: Option<&str>,
) -> Outcome {
    if let Some(id) = id {
        let request = journal_request(engine, id)?;
        let changes = engine
            .history_request(request)?
            .iter()
            .map(|c| {
                let mut out = value(c)?;
                out["id"] = json!(c.id.to_string());
                out["request_id"] = json!(format!("h{request}"));
                Ok(out)
            })
            .collect::<Outcome<Vec<_>>>()?;
        return page(changes, limit, cursor);
    }
    let asked = limit.unwrap_or(50).clamp(1, 500);
    let start: usize = cursor.and_then(|c| c.parse().ok()).unwrap_or(0);
    let HistoryPage { items, more } = engine.history(start + asked)?;
    let longer = items.len() > start + asked;
    let items = items
        .iter()
        .skip(start)
        .take(asked)
        .map(|item| {
            let mut out = value(item)?;
            let Some(map) = out.as_object_mut() else {
                return Ok(out);
            };
            let id = map.remove("id").and_then(|v| v.as_i64()).unwrap_or(0);
            if map.get("type").and_then(Value::as_str) == Some("request") {
                map.insert("request_id".into(), json!(format!("h{id}")));
            } else {
                map.remove("request");
                map.insert("change_id".into(), json!(id.to_string()));
            }
            Ok(out)
        })
        .collect::<Outcome<Vec<_>>>()?;
    let next = start + items.len();
    let mut out = json!({ "items": items });
    if more || longer {
        out["next_cursor"] = json!(next.to_string());
    }
    Ok(out)
}

/// Refused when an undo of these changes would write a setting that is not its own to write.
fn guard_undo(engine: &Engine, changes: &[i64], request: Option<i64>) -> Outcome<()> {
    let db = time_db(engine)?;
    let rows = db
        .journal()
        .map_err(|e| Fail::new("io", e.to_string()))?
        .list(Filter::default())
        .map_err(|e| Fail::new("io", e.to_string()))?;
    let guarded = rows.iter().any(|row| {
        let touched = changes.contains(&row.id.0)
            || (request.is_some() && row.request.map(|r| r.0) == request);
        touched
            && row.target.kind == SETTING
            && (owner_only(&row.target.id) || LIMITS.contains(&row.target.id.as_str()))
    });
    if guarded {
        return Err(Fail::invalid(
            "That would change a privacy switch, your access or how long things are kept. The \
             owner undoes it in Endroll; a limit can also be set with settings.",
        ));
    }
    Ok(())
}

fn outcome(done: UndoResult) -> Outcome {
    let mut out = json!({
        "undone": done.undone.iter().map(i64::to_string).collect::<Vec<_>>(),
        "conflicts": done.conflicts.iter().map(|c| json!({
            "text": c.text,
            "fields": c.fields,
        })).collect::<Vec<_>>(),
    });
    if !done.conflicts.is_empty() {
        out["note"] = json!(
            "Some were changed again later and were left as they are. The owner settles them in \
             Endroll's History."
        );
    }
    Ok(out)
}

pub(super) async fn history(engine: &Engine, args: HistoryArgs) -> Outcome {
    let change = |id: &str| {
        id.parse::<i64>()
            .map_err(|_| Fail::not_found(format!("There is no change {id}.")))
    };
    let needed = |given: Option<&str>, what: &str| {
        given
            .map(str::to_string)
            .ok_or_else(|| Fail::invalid(format!("Give \"{what}\".")))
    };
    let ids = match args.op.as_str() {
        "list" => {
            return history_list(
                engine,
                args.request_id.as_deref(),
                args.limit,
                args.cursor.as_deref(),
            );
        }
        "undo_change" => {
            let id = needed(args.id.as_deref(), "id")?;
            // A preset is kept in the history of the models file.
            if let Some(id) = id.strip_prefix("models:") {
                let done = engine
                    .model()
                    .ui("undo", json!({ "id": id }))
                    .await
                    .map_err(|e| Fail::new(e.kind(), e.to_string()))?;
                return Ok(done);
            }
            vec![change(&id)?]
        }
        "undo_some" => args
            .ids
            .iter()
            .map(|id| change(id))
            .collect::<Outcome<Vec<_>>>()?,
        "undo_request" => {
            let id = needed(args.request_id.as_deref(), "request_id")?;
            let request = journal_request(engine, &id)?;
            guard_undo(engine, &[], Some(request))?;
            return outcome(as_caller(engine, |e| e.history_undo_request(request))?);
        }
        other => {
            return Err(Fail::invalid(format!("history has no operation {other}.")));
        }
    };
    if ids.is_empty() {
        return Err(Fail::invalid("Give the changes in \"ids\"."));
    }
    guard_undo(engine, &ids, None)?;
    outcome(as_caller(engine, |e| e.history_undo(&ids))?)
}
