//! What a connected agent reads: everything the window shows. Each kind is an engine method; durations and
//! totals come from the counting code. Window titles are given to it whatever the two title
//! switches say: they limit other programs and Endroll's own AI, not it (R52).

use std::collections::HashMap;
use std::path::PathBuf;

use agent_kit::connect::protocol::{self, ReadArgs};
use chrono::{Local, NaiveDate, NaiveDateTime, TimeZone};
use end_core::{Shot, now_ms};
use end_time::{ActivityGroup, local_day_range};
use serde::Serialize;
use serde_json::{Value, json};

use super::OpenTarget;
use super::focus;
use super::functions::{Fail, Outcome, request_item, request_number, value};
use super::settings;
use crate::engine::Engine;

/// Items of a list when the caller names no limit, and at most.
pub(super) const PAGE: usize = 50;
pub(super) const MAX_PAGE: usize = 500;
/// A page stops growing past this many bytes; it always holds one item.
const PAGE_BYTES: usize = 200_000;
const MAX_DAYS: i64 = 400;

fn offset(cursor: Option<&str>) -> Outcome<usize> {
    cursor.map_or(Ok(0), |c| {
        c.parse()
            .map_err(|_| Fail::invalid("That cursor is not one Endroll gave."))
    })
}

/// One page of a list, starting at the cursor.
pub(super) fn page(items: Vec<Value>, limit: Option<usize>, cursor: Option<&str>) -> Outcome {
    let start = offset(cursor)?;
    let limit = limit.unwrap_or(PAGE).clamp(1, MAX_PAGE);
    let total = items.len();
    let mut bytes = 0;
    let mut out = Vec::new();
    for item in items.into_iter().skip(start).take(limit) {
        bytes += item.to_string().len();
        if bytes > PAGE_BYTES && !out.is_empty() {
            break;
        }
        out.push(item);
    }
    let next = start + out.len();
    let mut result = json!({ "items": out });
    if next < total {
        result["next_cursor"] = json!(next.to_string());
    }
    Ok(result)
}

pub(super) fn stamp(ms: i64) -> String {
    Local
        .timestamp_millis_opt(ms)
        .earliest()
        .map_or_else(String::new, |t| t.format("%Y-%m-%d %H:%M:%S").to_string())
}

/// A local time `YYYY-MM-DD HH:MM[:SS]`, or Unix milliseconds.
pub(super) fn time_of(given: &Value) -> Outcome<i64> {
    if let Some(ms) = given.as_i64() {
        return Ok(ms);
    }
    let text = given.as_str().unwrap_or_default().trim().replace('T', " ");
    ["%Y-%m-%d %H:%M", "%Y-%m-%d %H:%M:%S"]
        .iter()
        .find_map(|f| NaiveDateTime::parse_from_str(&text, f).ok())
        .and_then(|t| Local.from_local_datetime(&t).earliest())
        .map(|t| t.timestamp_millis())
        .ok_or_else(|| Fail::invalid(format!("\"{text}\" is not a time (YYYY-MM-DD HH:MM).")))
}

pub(super) fn parse_day(text: &str) -> Outcome<NaiveDate> {
    NaiveDate::parse_from_str(text.trim(), "%Y-%m-%d")
        .map_err(|_| Fail::invalid(format!("\"{}\" is not a day (YYYY-MM-DD).", text.trim())))
}

fn day_number(day: NaiveDate) -> u32 {
    day.format("%Y%m%d").to_string().parse().unwrap_or_default()
}

pub(super) struct Range {
    pub first: NaiveDate,
    pub last: NaiveDate,
    pub start: i64,
    pub end: i64,
}

/// `DAY` or `DAY..DAY`, both included; today when absent.
pub(super) fn range(query: Option<&str>) -> Outcome<Range> {
    let (first, last) = match query.map(str::trim).filter(|q| !q.is_empty()) {
        None => {
            let today = Local::now().date_naive();
            (today, today)
        }
        Some(q) => {
            let (from, to) = q.split_once("..").unwrap_or((q, q));
            (parse_day(from)?, parse_day(to)?)
        }
    };
    if last < first || (last - first).num_days() > MAX_DAYS {
        return Err(Fail::invalid("Give at most 400 days, the first one first."));
    }
    Ok(Range {
        first,
        last,
        start: local_day_range(day_number(first)).0,
        end: local_day_range(day_number(last)).1,
    })
}

pub(super) fn project_names(engine: &Engine) -> Outcome<HashMap<i64, String>> {
    Ok(engine
        .projects(true)?
        .into_iter()
        .map(|p| (p.id, p.name))
        .collect())
}

/// A record as the engine gives it, with local times and the project's name beside the raw
/// fields.
pub(super) fn item(of: impl Serialize, names: &HashMap<i64, String>) -> Outcome {
    let mut out = value(of)?;
    if let Some(map) = out.as_object_mut() {
        for (raw, plain) in [
            ("start_ts", "start"),
            ("end_ts", "end"),
            ("ts", "time"),
            ("from_ts", "from"),
        ] {
            if let Some(ms) = map.get(raw).and_then(Value::as_i64) {
                map.insert(plain.to_string(), json!(stamp(ms)));
            }
        }
        if let Some(id) = map.get("project_id").and_then(Value::as_i64) {
            map.insert("project".to_string(), json!(names.get(&id)));
        }
    }
    Ok(out)
}

fn items<T: Serialize>(
    list: impl IntoIterator<Item = T>,
    names: &HashMap<i64, String>,
) -> Outcome<Vec<Value>> {
    list.into_iter().map(|i| item(i, names)).collect()
}

/// The one item with this id, or the page when no id is given.
fn one_or_page(list: Vec<Value>, args: &ReadArgs) -> Outcome {
    match args.id.as_deref() {
        Some(id) => list
            .into_iter()
            .find(|i| i["id"].to_string().trim_matches('"') == id)
            .ok_or_else(|| Fail::not_found(format!("There is no item {id}."))),
        None => page(list, args.limit, args.cursor.as_deref()),
    }
}

/// The path of a screenshot's image on this computer.
fn image_file(engine: &Engine, shot: &Shot) -> Outcome<PathBuf> {
    let mut file = engine.settings()?.archive_path();
    file.extend(shot.path.split('/'));
    Ok(file)
}

fn shot_item(engine: &Engine, shot: &Shot) -> Outcome {
    Ok(json!({
        "id": shot.id,
        "time": stamp(shot.ts),
        "ts": shot.ts,
        "app": shot.app,
        "app_name": shot.app_name,
        "title": shot.title,
        "trigger": shot.trigger,
        "width": shot.width,
        "height": shot.height,
        "file": image_file(engine, shot)?,
    }))
}

/// The screenshot with this id, newest days searched first.
pub(super) fn shot(engine: &Engine, id: &str) -> Outcome<Shot> {
    let missing = || Fail::not_found(format!("There is no screenshot {id}."));
    let wanted: i64 = id.parse().map_err(|_| missing())?;
    for day in engine.list_days()? {
        let found = engine
            .list_shots(day.day)?
            .into_iter()
            .find(|s| s.id == wanted);
        if let Some(shot) = found {
            return Ok(shot);
        }
    }
    Err(missing())
}

/// Where `open` leads for an item: a day or a screenshot among the screenshots, an entry on the
/// Time view.
pub(super) fn locate(engine: &Engine, id: &str) -> Outcome<OpenTarget> {
    let screenshots = |ts| OpenTarget {
        view: "screenshots",
        ts: Some(ts),
    };
    if let Some(shot_id) = id.strip_prefix("screenshot:") {
        return Ok(screenshots(shot(engine, shot_id)?.ts));
    }
    if let Some(entry) = id.strip_prefix("entry:") {
        let found = match entry.parse() {
            Ok(number) => engine.entry(number)?,
            Err(_) => None,
        };
        let entry = found.ok_or_else(|| Fail::not_found(format!("There is no entry {entry}.")))?;
        return Ok(OpenTarget {
            view: "time",
            ts: Some(entry.start_ts),
        });
    }
    let day = parse_day(id.strip_prefix("day:").unwrap_or(id))?;
    Ok(screenshots(local_day_range(day_number(day)).0))
}

fn screenshots(engine: &Engine, args: &ReadArgs) -> Outcome {
    if let Some(id) = args.id.as_deref() {
        return shot_item(engine, &shot(engine, id)?);
    }
    let days = engine.list_days()?;
    let day = match args.query.as_deref() {
        Some(day) => Some(day_number(parse_day(day)?)),
        None => days.first().map(|d| d.day),
    };
    let shots = match day {
        Some(day) => engine.list_shots(day)?,
        None => Vec::new(),
    };
    let list = shots
        .iter()
        .map(|s| shot_item(engine, s))
        .collect::<Outcome<Vec<_>>>()?;
    let mut out = page(list, args.limit, args.cursor.as_deref())?;
    out["day"] = json!(day);
    out["days_with_screenshots"] = days
        .iter()
        .map(|d| json!({ "day": d.day, "count": d.count }))
        .collect();
    Ok(out)
}

fn report(engine: &Engine, args: &ReadArgs) -> Outcome {
    let days = range(args.query.as_deref())?;
    let names = project_names(engine)?;
    let tag = args.id.clone();
    let per_project = engine.entry_summary(days.start, days.end, tag.clone())?;
    let activity = engine.activity_summary(days.start, days.end, ActivityGroup::Project)?;
    Ok(json!({
        "from": days.first.to_string(),
        "to": days.last.to_string(),
        "totals_ms": value(engine.range_totals(days.start, days.end, tag)?)?,
        "entries_per_project": items(per_project, &names)?,
        "activity_per_project": value(activity)?,
    }))
}

pub(super) fn read(engine: &Engine, args: ReadArgs) -> Outcome {
    let query = args.query.as_deref();
    match args.what.as_str() {
        "status" => {
            let names = project_names(engine)?;
            let recorder = engine.recorder_status();
            Ok(json!({
                "now": stamp(now_ms()),
                "recorder_running": recorder.is_some(),
                "recorder": value(recorder)?,
                "running_timers": items(engine.running()?, &names)?,
            }))
        }
        "entries" => {
            let names = project_names(engine)?;
            if let Some(id) = args.id.as_deref() {
                let found = match id.parse() {
                    Ok(number) => engine.entry(number)?,
                    Err(_) => None,
                };
                return item(
                    found.ok_or_else(|| Fail::not_found(format!("There is no entry {id}.")))?,
                    &names,
                );
            }
            let days = range(query)?;
            let entries = engine.entries(days.start, days.end, None)?;
            let mut out = page(items(entries, &names)?, args.limit, args.cursor.as_deref())?;
            out["totals_ms"] = value(engine.range_totals(days.start, days.end, None)?)?;
            Ok(out)
        }
        "projects" => {
            let names = HashMap::new();
            one_or_page(items(engine.projects(true)?, &names)?, &args)
        }
        "tags" => one_or_page(items(engine.tags()?, &HashMap::new())?, &args),
        "rules" => one_or_page(items(engine.rules()?, &project_names(engine)?)?, &args),
        "assignments" => {
            let names = project_names(engine)?;
            let mut all = engine.assignments()?;
            if query.is_some() {
                let days = range(query)?;
                all.retain(|a| a.start_ts < days.end && a.end_ts > days.start);
            }
            one_or_page(items(all, &names)?, &args)
        }
        "activity" => {
            let days = range(query)?;
            let names = project_names(engine)?;
            let spans = engine.spans(days.start, days.end)?;
            page(items(spans, &names)?, args.limit, args.cursor.as_deref())
        }
        "activity_summary" => {
            let days = range(query)?;
            let by = match args.id.as_deref() {
                None | Some("app") => ActivityGroup::App,
                Some("title") => ActivityGroup::Title,
                Some("project") => ActivityGroup::Project,
                Some("site") => ActivityGroup::Site,
                Some(other) => {
                    return Err(Fail::invalid(format!(
                        "id is app, title, project or site, not {other}."
                    )));
                }
            };
            let totals = engine.activity_summary(days.start, days.end, by)?;
            page(
                items(totals, &HashMap::new())?,
                args.limit,
                args.cursor.as_deref(),
            )
        }
        "report" => report(engine, &args),
        "daily_totals" => {
            let days = range(query)?;
            let totals = engine.daily_totals(days.start, days.end, None)?;
            page(
                items(totals, &HashMap::new())?,
                args.limit,
                args.cursor.as_deref(),
            )
        }
        "suggestions" => {
            let days = range(query)?;
            let names = project_names(engine)?;
            let suggested = engine.suggestions(days.start, days.end)?;
            page(
                items(suggested, &names)?,
                args.limit,
                args.cursor.as_deref(),
            )
        }
        "countdowns" => {
            let status = engine.recorder_status().ok_or_else(|| {
                Fail::new(
                    "unavailable",
                    "The recorder, which holds the countdowns, is not running.",
                )
            })?;
            one_or_page(items(status.countdowns, &HashMap::new())?, &args)
        }
        "screenshots" => screenshots(engine, &args),
        "settings" => Ok(json!({ "items": value(settings::current(engine)?)? })),
        "requests" => match args.id.as_deref() {
            Some(id) => request_item(&engine.request(request_number(id)?)?),
            None => {
                let views = engine.requests(usize::MAX)?;
                let list = views.iter().map(request_item).collect::<Outcome<_>>()?;
                page(list, args.limit, args.cursor.as_deref())
            }
        },
        "history" => settings::history_list(
            engine,
            args.id.as_deref(),
            args.limit,
            args.cursor.as_deref(),
        ),
        what if focus::is_read(what) => focus::read(engine, &args),
        other => Err(Fail::not_found(format!(
            "There is nothing called {other} to read."
        ))),
    }
}

/// The names of `read`, as `describe` lists them.
pub(super) fn kinds() -> Vec<protocol::Entry> {
    let id = |text: &str| json!({ "type": "string", "description": text });
    let days = || id("One day YYYY-MM-DD or a range YYYY-MM-DD..YYYY-MM-DD; today when left out.");
    let kind = |name: &str, description: &str, properties: Value| {
        let mut properties = properties;
        properties["limit"] = json!({ "type": "integer" });
        properties["cursor"] = id("next_cursor of the page before.");
        protocol::Entry {
            name: name.into(),
            description: description.into(),
            args: json!({ "type": "object", "properties": properties }),
        }
    };
    vec![
        kind(
            "status",
            "Now, the recorder, running timers and time away that waits for an answer.",
            json!({}),
        ),
        kind(
            "entries",
            "Time entries of every owner with their totals.",
            json!({ "query": days(), "id": id("One entry.") }),
        ),
        kind("projects", "Projects.", json!({ "id": id("One project.") })),
        kind(
            "tags",
            "Tags and how many entries carry them.",
            json!({ "id": id("One tag.") }),
        ),
        kind(
            "rules",
            "Rules that sort activity into projects, in matching order.",
            json!({ "id": id("One rule.") }),
        ),
        kind(
            "assignments",
            "One-off assignments of activity to projects.",
            json!({ "query": days(), "id": id("One assignment.") }),
        ),
        kind(
            "activity",
            "Activity periods: which application and window title was in front, and when.",
            json!({ "query": days() }),
        ),
        kind(
            "activity_summary",
            "Activity time per application, window title, project or website.",
            json!({ "query": days(), "id": id("app (default), title, project or site.") }),
        ),
        kind(
            "report",
            "Totals of a range, per project and owner. Quote these; never add up times.",
            json!({ "query": days(), "id": id("Only entries with this tag.") }),
        ),
        kind(
            "daily_totals",
            "Active, own and agent time per day.",
            json!({ "query": days() }),
        ),
        kind(
            "suggestions",
            "Entries the recorded activity suggests.",
            json!({ "query": days() }),
        ),
        kind(
            "countdowns",
            "Countdown timers.",
            json!({ "id": id("One countdown.") }),
        ),
        kind(
            "screenshots",
            "Screenshots of one day (the newest day when none is given), with time, application, \
             title and the path of each image file on this computer.",
            json!({ "query": id("YYYY-MM-DD"), "id": id("One screenshot.") }),
        ),
        kind(
            "settings",
            "Every setting, the excluded applications included.",
            json!({}),
        ),
        kind(
            "requests",
            "Requests to Endroll's AI, newest first, waiting questions and reviews included.",
            json!({ "id": id("One request_id.") }),
        ),
        kind(
            "history",
            "What was changed, newest first.",
            json!({ "id": id("A request_id, to list its changes.") }),
        ),
    ]
    .into_iter()
    .chain(focus::reads().into_iter().map(|mut entry| {
        entry.args["properties"]["limit"] = json!({ "type": "integer" });
        entry.args["properties"]["cursor"] = id("next_cursor of the page before.");
        entry
    }))
    .collect()
}
