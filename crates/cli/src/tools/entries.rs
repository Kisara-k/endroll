//! Status, timers, entries and the entry report.

use std::collections::BTreeMap;

use end_core::ipc;
use end_time::{EntryFilter, EntryPatch, NewEntry, NewTimer, OwnerFilter, USER};
use serde_json::{Map, Value, json};

use super::countdown::countdown_json;
use super::{
    Args, Ctx, Projects, Recorder, Tool, ToolError, ToolResult, agent_prop, boolean, created_by,
    entry_json, explicit_agent, fail, integer, keep_last, limit_arg, limit_prop, obj, owner_arg,
    owner_filter, project, project_arg, put_duration, put_time, range_arg, range_json, range_props,
    req_int, schema, str_arg, tags_arg, tags_prop, text, time, time_arg,
};
use crate::timefmt;

// ---------------------------------------------------------------------------------------------

pub(super) const STATUS: Tool = Tool {
    name: "status",
    description: "Show what is going on right now in Endroll, the user's time record: the running timers (the user's and any agent's), today's totals (active time at the computer, time the user logged, time agents logged), whether the recorder is running and tracking activity, the countdowns (null when the recorder is not running, since it owns them) and the time away the user has not yet answered (\"away\", usually null). Use it first to orient yourself, and before starting or stopping a timer. Takes no arguments besides an optional agent name. Example: {}",
    read_only: true,
    schema: || schema(vec![agent_prop()], &[]),
    run: status,
};

/// The countdowns of a running recorder; null when it is not running or does not answer.
fn countdowns_json(recorder: &Recorder) -> Value {
    match recorder {
        Recorder::Up(status) => {
            json!(
                status
                    .countdowns
                    .iter()
                    .map(countdown_json)
                    .collect::<Vec<_>>()
            )
        }
        _ => Value::Null,
    }
}

/// The time away that waits for the user's answer, or null.
fn away_json(recorder: &Recorder) -> Value {
    let Recorder::Up(status) = recorder else {
        return Value::Null;
    };
    let Some(away) = status.away else {
        return Value::Null;
    };
    let mut out = obj(json!({ "entry_id": away.entry_id }));
    put_time(&mut out, "from", away.from_ts);
    put_time(&mut out, "to", away.to_ts);
    put_duration(&mut out, "away", away.to_ts - away.from_ts);
    out.insert(
        "note".into(),
        json!("The user was away while their timer ran and has not yet chosen to keep or discard that time. Do not change the entry; leave the choice to the user."),
    );
    Value::Object(out)
}

fn status(ctx: &Ctx, args: &Args) -> ToolResult {
    let settings = ctx.settings();
    let db = ctx.db()?;
    let projects = Projects::load(&db)?;
    let timers: Vec<Value> = db
        .running()?
        .iter()
        .map(|e| entry_json(e, &projects, ctx.now))
        .collect();

    let day = timefmt::today(ctx.now);
    let (mut active, mut user, mut agents) = (0, 0, 0);
    let (mut in_breaks, mut passive) = (0, 0);
    for d in db.daily_totals(day.from, day.to, ctx.now)? {
        active += d.active_ms;
        in_breaks += d.break_ms;
        passive += d.passive_ms;
        user += d.user_ms;
        agents += d.agent_ms;
    }
    let mut today = range_json(day);
    put_duration(&mut today, "active", active);
    put_duration(&mut today, "break", in_breaks);
    put_duration(&mut today, "passive", passive);
    put_duration(&mut today, "user", user);
    put_duration(&mut today, "agents", agents);

    let mut out = Map::new();
    put_time(&mut out, "now", ctx.now);
    let recorder = ctx.ask_recorder(ipc::Request::Status);
    out.insert("recorder".into(), recorder.json());
    out.insert("countdowns".into(), countdowns_json(&recorder));
    out.insert("away".into(), away_json(&recorder));
    out.insert("timers".into(), json!(timers));
    out.insert("today".into(), Value::Object(today));
    out.insert(
        "agent".into(),
        json!({
            "name": explicit_agent(ctx, args)?,
            "created_by": created_by(ctx, args)?,
        }),
    );
    out.insert(
        "window_titles_shared".into(),
        json!(settings.agent_window_titles),
    );
    Ok(Value::Object(out))
}

// ---------------------------------------------------------------------------------------------

pub(super) const TIMER_START: Tool = Tool {
    name: "timer_start",
    description: "Start a timer: a running time entry. By default it is the USER's timer; use it only when the user asks you to start tracking their time (\"start a timer for the website work\"). It stops the same owner's running timer first, since each owner has at most one. To record your own work as an agent, prefer entry_add with owner \"self\" once the work is done; a timer with owner \"self\" is only for long work you will surely stop. Arguments: project (name or id; an unknown name is an error that lists the existing projects, unless create_project is true), description, tags, start (when the work began, default now). Example: {\"project\": \"Website\", \"description\": \"Landing page\", \"start\": \"09:00\"}",
    read_only: false,
    schema: || {
        schema(
            vec![
                (
                    "project",
                    project("Project by name or id. Optional: a timer can run without a project."),
                ),
                (
                    "create_project",
                    boolean("Create the project when no project has this name. Default false."),
                ),
                ("description", text("What the time is spent on.")),
                ("tags", tags_prop("Tags of the entry.")),
                ("start", time("When the work began; default now.")),
                (
                    "owner",
                    text(
                        "Whose timer: \"user\" (default, the person's own time) or \"self\" (your own work as an agent).",
                    ),
                ),
                agent_prop(),
            ],
            &[],
        )
    },
    run: timer_start,
};

fn timer_start(ctx: &Ctx, args: &Args) -> ToolResult {
    let owner = owner_arg(ctx, args, Some(USER))?;
    let created_by = created_by(ctx, args)?;
    let start_ts = time_arg(ctx, args, "start")?;
    let description = str_arg(args, "description")?.unwrap_or("").to_string();
    let tags = tags_arg(args, "tags")?.unwrap_or_default();
    let db = ctx.db_for(args)?;
    let before = db.running()?.into_iter().find(|e| e.owner == owner);
    // One request: a project made for the timer and the timer itself.
    let entry = db.in_request("Started timer", |db| {
        let project_id = project_arg(ctx, db, args, true)?;
        Ok::<_, ToolError>(db.timer_start(
            &NewTimer {
                start_ts,
                project_id,
                description,
                owner,
                created_by,
                tags,
                ..Default::default()
            },
            ctx.now,
        )?)
    })?;
    let projects = Projects::load(&db)?;
    let stopped = match before {
        Some(e) => db.entry(e.id)?,
        None => None,
    };
    Ok(json!({
        "timer": entry_json(&entry, &projects, ctx.now),
        "stopped": stopped.map(|e| entry_json(&e, &projects, ctx.now)),
    }))
}

pub(super) const TIMER_STOP: Tool = Tool {
    name: "timer_stop",
    description: "Stop the running timer of one owner and return the finished entry. By default the USER's timer; use it when the user asks you to stop tracking. With owner \"self\" it stops your own timer. Nothing running is not an error: \"stopped\" is then null. Example: {}",
    read_only: false,
    schema: || {
        schema(
            vec![
                (
                    "owner",
                    text("Whose timer: \"user\" (default) or \"self\" (your own)."),
                ),
                agent_prop(),
            ],
            &[],
        )
    },
    run: timer_stop,
};

fn timer_stop(ctx: &Ctx, args: &Args) -> ToolResult {
    let owner = owner_arg(ctx, args, Some(USER))?;
    let db = ctx.db_for(args)?;
    match db.timer_stop(&owner, ctx.now)? {
        Some(e) => {
            let projects = Projects::load(&db)?;
            Ok(json!({ "stopped": entry_json(&e, &projects, ctx.now) }))
        }
        None => Ok(json!({
            "stopped": null,
            "note": format!("No timer was running for {owner}."),
        })),
    }
}

// ---------------------------------------------------------------------------------------------

pub(super) const ENTRIES_LIST: Tool = Tool {
    name: "entries_list",
    description: "List time entries that touch a range, oldest first, with project names, owners and durations; running timers are included. Use it to see what was logged, or to find the id of an entry before entry_update or entry_delete. Arguments: range or from/to (default today), owner (\"all\" by default; \"user\", \"agents\", \"self\" or an agent's name), project (only entries of this project), tag (only entries with this tag), limit. Example: {\"range\": \"this_week\", \"owner\": \"user\", \"tag\": \"deep work\"}",
    read_only: true,
    schema: || {
        let mut props = range_props();
        props.push((
            "owner",
            text("Whose entries: \"all\" (default), \"user\", \"agents\" (every agent), \"self\" (yours) or an agent's name."),
        ));
        props.push((
            "project",
            project("Only entries of this project (name or id)."),
        ));
        props.push((
            "tag",
            text("Only entries with this tag (case does not matter)."),
        ));
        props.push(limit_prop("entries (the most recent are kept)"));
        props.push(agent_prop());
        schema(props, &[])
    },
    run: entries_list,
};

fn entries_list(ctx: &Ctx, args: &Args) -> ToolResult {
    let range = range_arg(ctx, args)?;
    let owner = owner_filter(ctx, args)?;
    let limit = limit_arg(args)?;
    let db = ctx.db()?;
    let project_id = project_arg(ctx, &db, args, false)?;
    let projects = Projects::load(&db)?;
    let tag = str_arg(args, "tag")?.map(|t| t.trim().to_string());
    let filter = EntryFilter { owner, tag };
    let mut entries = db.entries_filtered(range.from, range.to, &filter)?;
    if project_id.is_some() {
        entries.retain(|e| e.project_id == project_id);
    }
    let total = entries.len();
    let (entries, truncated) = keep_last(entries, limit);
    let entries: Vec<Value> = entries
        .iter()
        .map(|e| entry_json(e, &projects, ctx.now))
        .collect();
    let mut out = range_json(range);
    out.insert("count".into(), json!(total));
    out.insert("truncated".into(), json!(truncated));
    out.insert("entries".into(), json!(entries));
    Ok(Value::Object(out))
}

pub(super) const ENTRY_ADD: Tool = Tool {
    name: "entry_add",
    description: "Add a finished time entry with a start and an end. This is the way to log your own work as an agent: when you finish a piece of work, call it with owner \"self\", the project, a short description and when you started and ended. Use owner \"user\" only when the user asks you to log their time (\"log two hours on the website this morning\"). Agent time and the user's time are always reported apart, and the entry records who created it. An unknown project name is an error that lists the existing projects, unless create_project is true. Optional tags label the entry. Example: {\"owner\": \"self\", \"project\": \"Endroll\", \"description\": \"Implemented the CSV export\", \"tags\": [\"coding\"], \"start\": \"2026-12-10T14:05\", \"end\": \"now\"}",
    read_only: false,
    schema: || {
        schema(
            vec![
                (
                    "owner",
                    text(
                        "Whose time: \"self\" (your own work as an agent) or \"user\" (the person's time, only when they ask).",
                    ),
                ),
                ("start", time("When the work began.")),
                ("end", time("When the work ended; not before the start.")),
                ("project", project("Project by name or id. Optional.")),
                (
                    "create_project",
                    boolean("Create the project when no project has this name. Default false."),
                ),
                ("description", text("What was done.")),
                ("tags", tags_prop("Tags of the entry.")),
                agent_prop(),
            ],
            &["owner", "start", "end"],
        )
    },
    run: entry_add,
};

fn entry_add(ctx: &Ctx, args: &Args) -> ToolResult {
    let owner = owner_arg(ctx, args, None)?;
    let created_by = created_by(ctx, args)?;
    let Some(start_ts) = time_arg(ctx, args, "start")? else {
        return fail("\"start\" is required");
    };
    let Some(end_ts) = time_arg(ctx, args, "end")? else {
        return fail("\"end\" is required; for work that is still going on use timer_start");
    };
    let description = str_arg(args, "description")?.unwrap_or("").to_string();
    let tags = tags_arg(args, "tags")?.unwrap_or_default();
    let db = ctx.db_for(args)?;
    let entry = db.in_request("Added entry", |db| {
        let project_id = project_arg(ctx, db, args, true)?;
        Ok::<_, ToolError>(db.entry_add(
            &NewEntry {
                start_ts,
                end_ts: Some(end_ts),
                project_id,
                description,
                owner,
                created_by,
                tags,
            },
            ctx.now,
        )?)
    })?;
    let projects = Projects::load(&db)?;
    Ok(json!({ "entry": entry_json(&entry, &projects, ctx.now) }))
}

pub(super) const ENTRY_UPDATE: Tool = Tool {
    name: "entry_update",
    description: "Change an entry: its start, end, description, project or tags. Only the arguments you give change; tags replaces the whole list (an empty list removes all tags). Setting the end of a running timer stops it; an end cannot be removed. Give project as a name or id, or null to remove the project. Find the id with entries_list. Example: {\"id\": 42, \"end\": \"2026-12-10T17:30\", \"description\": \"Review and fixes\"}",
    read_only: false,
    schema: || {
        schema(
            vec![
                ("id", integer("Id of the entry, from entries_list.")),
                ("start", time("New start.")),
                ("end", time("New end; not before the start.")),
                ("description", text("New description.")),
                (
                    "tags",
                    tags_prop(
                        "New tags; they replace the entry's tags, an empty list removes them.",
                    ),
                ),
                (
                    "project",
                    json!({
                        "type": ["string", "integer", "null"],
                        "description": "New project by name or id; null removes the project.",
                    }),
                ),
            ],
            &["id"],
        )
    },
    run: entry_update,
};

fn entry_update(ctx: &Ctx, args: &Args) -> ToolResult {
    let id = req_int(args, "id")?;
    let db = ctx.db()?;
    let patch = EntryPatch {
        start_ts: time_arg(ctx, args, "start")?,
        end_ts: time_arg(ctx, args, "end")?,
        description: str_arg(args, "description")?.map(str::to_string),
        project_id: match args.get("project") {
            None => None,
            Some(Value::Null) => Some(None),
            Some(_) => Some(project_arg(ctx, &db, args, false)?),
        },
        tags: tags_arg(args, "tags")?,
    };
    if patch == EntryPatch::default() {
        return fail("nothing to change: give start, end, description, project or tags");
    }
    let entry = match db.entry_update(id, &patch, ctx.now) {
        Err(end_time::Error::NotFound) => return fail(format!("no entry with id {id}")),
        other => other?,
    };
    let projects = Projects::load(&db)?;
    Ok(json!({ "entry": entry_json(&entry, &projects, ctx.now) }))
}

pub(super) const ENTRY_DELETE: Tool = Tool {
    name: "entry_delete",
    description: "Delete one entry for good. Use it for an entry made by mistake; to correct an entry use entry_update instead. Delete the user's entries only when they ask. Find the id with entries_list. Example: {\"id\": 42}",
    read_only: false,
    schema: || {
        schema(
            vec![("id", integer("Id of the entry, from entries_list."))],
            &["id"],
        )
    },
    run: entry_delete,
};

fn entry_delete(ctx: &Ctx, args: &Args) -> ToolResult {
    let id = req_int(args, "id")?;
    let db = ctx.db()?;
    let Some(entry) = db.entry(id)? else {
        return fail(format!("no entry with id {id}"));
    };
    let projects = Projects::load(&db)?;
    db.entry_delete(id)?;
    Ok(json!({ "deleted": entry_json(&entry, &projects, ctx.now) }))
}

pub(super) const ENTRY_CONTINUE: Tool = Tool {
    name: "entry_continue",
    description: "Continue an earlier entry: start a new timer from now with the same owner, project, description and tags as that entry, and stop that owner's running timer first. The entry itself is not changed. A finished entry can be continued; find its id with entries_list. The timer belongs to the entry's owner, so continuing one of the USER's entries starts the user's timer: do that only when the user asks (\"carry on with the website work\"). Example: {\"id\": 42}",
    read_only: false,
    schema: || {
        schema(
            vec![
                (
                    "id",
                    integer("Id of the finished entry to continue, from entries_list."),
                ),
                agent_prop(),
            ],
            &["id"],
        )
    },
    run: entry_continue,
};

fn entry_continue(ctx: &Ctx, args: &Args) -> ToolResult {
    let id = req_int(args, "id")?;
    let created_by = created_by(ctx, args)?;
    let db = ctx.db_for(args)?;
    let Some(source) = db.entry(id)? else {
        return fail(format!("no entry with id {id}"));
    };
    let before = db.running()?.into_iter().find(|e| e.owner == source.owner);
    let timer = db.entry_continue(id, &created_by, ctx.now)?;
    let projects = Projects::load(&db)?;
    let stopped = match before {
        Some(e) => db.entry(e.id)?,
        None => None,
    };
    Ok(json!({
        "timer": entry_json(&timer, &projects, ctx.now),
        "continued": id,
        "stopped": stopped.map(|e| entry_json(&e, &projects, ctx.now)),
    }))
}

// ---------------------------------------------------------------------------------------------

pub(super) const REPORT: Tool = Tool {
    name: "report",
    description: "Report logged time (time entries) for a range: totals per project and per local day, with the user's time and agents' own time always apart. Use it for questions like \"how much did I work on X this week\" or for a timesheet. It counts entries, not raw computer activity; for that use activity_summary. Per-project sums count each entry in full; day totals count overlapping entries of one owner once. Arguments: range or from/to (default today), tag (count only entries with this tag), limit (days). Example: {\"range\": \"this_week\", \"tag\": \"billable\"}",
    read_only: true,
    schema: || {
        let mut props = range_props();
        props.push((
            "tag",
            text("Count only entries with this tag (case does not matter)."),
        ));
        props.push(limit_prop("days (the most recent are kept)"));
        schema(props, &[])
    },
    run: report,
};

/// One line of a per-project list. Agents' lines name the owner.
fn project_line(
    projects: &Projects,
    owner: &str,
    project_id: Option<i64>,
    ms: i64,
) -> Map<String, Value> {
    let mut line = Map::new();
    if owner != USER {
        line.insert("owner".into(), json!(owner));
    }
    line.insert("project".into(), projects.name(project_id));
    line.insert("project_id".into(), json!(project_id));
    put_duration(&mut line, "duration", ms);
    line
}

fn report(ctx: &Ctx, args: &Args) -> ToolResult {
    let range = range_arg(ctx, args)?;
    let limit = limit_arg(args)?;
    let tag = str_arg(args, "tag")?
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty());
    let filter = EntryFilter {
        owner: OwnerFilter::All,
        tag: tag.clone(),
    };
    let db = ctx.db()?;
    let projects = Projects::load(&db)?;

    let (mut user_projects, mut agent_projects) = (Vec::new(), Vec::new());
    for t in db.entry_summary_filtered(range.from, range.to, &filter, ctx.now)? {
        let mut line = project_line(&projects, &t.owner, t.project_id, t.ms);
        line.insert("entries".into(), json!(t.count));
        if t.owner == USER {
            user_projects.push(Value::Object(line));
        } else {
            agent_projects.push(Value::Object(line));
        }
    }

    // Per day: the projects of that day, the user's and the agents' apart.
    let mut day_projects: BTreeMap<u32, (Vec<Value>, Vec<Value>)> = BTreeMap::new();
    for t in db.entry_summary_by_day_filtered(range.from, range.to, &filter, ctx.now)? {
        let line = Value::Object(project_line(&projects, &t.owner, t.project_id, t.ms));
        let lists = day_projects.entry(t.day).or_default();
        if t.owner == USER {
            lists.0.push(line);
        } else {
            lists.1.push(line);
        }
    }
    let (mut user_total, mut agent_total) = (0, 0);
    let mut days = Vec::new();
    for d in db.daily_totals_filtered(range.from, range.to, ctx.now, tag.as_deref())? {
        user_total += d.user_ms;
        agent_total += d.agent_ms;
        let (user_lines, agent_lines) = day_projects.remove(&d.day).unwrap_or_default();
        let mut day = obj(json!({ "day": timefmt::day_text(d.day) }));
        put_duration(&mut day, "user", d.user_ms);
        put_duration(&mut day, "agents", d.agent_ms);
        put_duration(&mut day, "active", d.active_ms);
        put_duration(&mut day, "break", d.break_ms);
        put_duration(&mut day, "passive", d.passive_ms);
        day.insert("user_projects".into(), json!(user_lines));
        day.insert("agent_projects".into(), json!(agent_lines));
        days.push(Value::Object(day));
    }
    let day_count = days.len();
    let (days, truncated) = keep_last(days, limit);

    let mut user = Map::new();
    put_duration(&mut user, "total", user_total);
    user.insert("by_project".into(), json!(user_projects));
    let mut agents = Map::new();
    put_duration(&mut agents, "total", agent_total);
    agents.insert("by_project".into(), json!(agent_projects));

    let mut out = range_json(range);
    out.insert("tag".into(), json!(tag));
    out.insert("user".into(), Value::Object(user));
    out.insert("agents".into(), Value::Object(agents));
    out.insert("day_count".into(), json!(day_count));
    out.insert("truncated".into(), json!(truncated));
    out.insert("days".into(), json!(days));
    out.insert(
        "note".into(),
        json!("Totals and days count the time an owner's entries cover once; by_project counts every entry in full. \"active\" is time at the computer from recorded activity, whether logged or not."),
    );
    Ok(Value::Object(out))
}

#[cfg(test)]
mod tests {
    use super::super::testkit::{HOUR, Home, MIN};
    use super::*;

    #[test]
    fn status_reports_timers_today_and_a_missing_recorder() {
        let home = Home::new();
        home.settings(|s| s.archive_dir = r"D:\Secret\ShotArchive".into());
        home.span(-2 * HOUR, -HOUR, "code.exe", "Code", "main.rs");
        home.call(
            "timer_start",
            json!({ "description": "Writing", "start": home.now - 30 * MIN }),
        )
        .unwrap();
        let s = home.call("status", json!({})).unwrap();
        assert_eq!(s["recorder"]["running"], false);
        assert_eq!(s["recorder"]["tracking"], false);
        assert_eq!(s["timers"].as_array().unwrap().len(), 1);
        assert_eq!(s["timers"][0]["owner"], "user");
        assert_eq!(s["timers"][0]["running"], true);
        assert_eq!(s["timers"][0]["duration_ms"], 30 * MIN);
        assert_eq!(s["timers"][0]["duration"], "30 min");
        assert_eq!(s["today"]["active_ms"], HOUR);
        assert_eq!(s["today"]["user_ms"], 30 * MIN);
        assert_eq!(s["today"]["agents_ms"], 0);
        assert_eq!(s["now_ts"], home.now);
        assert!(
            s["now"]
                .as_str()
                .unwrap()
                .starts_with("2026-06-17T12:00:00")
        );
        assert_eq!(s["agent"]["name"], Value::Null);
        assert_eq!(s["agent"]["created_by"], "agent");
        assert_eq!(s["window_titles_shared"], false);
        // Neither the archive location nor anything else of the screenshots.
        let text = s.to_string().to_lowercase();
        assert!(
            !text.contains("archive") && !text.contains("secret"),
            "{text}"
        );
        assert!(
            !text.contains("main.rs") && !text.contains(".webp"),
            "{text}"
        );
    }

    #[test]
    fn a_timer_starts_for_the_user_and_replaces_the_one_before() {
        let home = Home::new();
        home.db().project_create("Website", None, home.now).unwrap();
        let first = home
            .call(
                "timer_start",
                json!({ "project": "website", "description": " Landing " }),
            )
            .unwrap();
        assert_eq!(first["timer"]["project"], "Website");
        assert_eq!(first["timer"]["description"], "Landing");
        assert_eq!(first["timer"]["owner"], "user");
        assert_eq!(first["timer"]["created_by"], "agent");
        assert_eq!(first["timer"]["end"], Value::Null);
        assert_eq!(first["stopped"], Value::Null);

        let second = home.call("timer_start", json!({})).unwrap();
        assert_eq!(second["stopped"]["id"], first["timer"]["id"]);
        assert_eq!(second["stopped"]["running"], false);
        assert_eq!(second["timer"]["project"], Value::Null);
        assert_eq!(home.db().running().unwrap().len(), 1);
    }

    #[test]
    fn an_unknown_project_is_an_error_unless_it_may_be_created() {
        let home = Home::new();
        home.db().project_create("Website", None, home.now).unwrap();
        let err = home
            .call("timer_start", json!({ "project": "Webshop" }))
            .unwrap_err();
        assert!(
            err.0.contains("Webshop")
                && err.0.contains("existing projects: Website")
                && err.0.contains("create_project"),
            "{err}"
        );
        assert!(home.db().running().unwrap().is_empty());
        let made = home
            .call(
                "timer_start",
                json!({ "project": "Webshop", "create_project": true }),
            )
            .unwrap();
        assert_eq!(made["timer"]["project"], "Webshop");
        assert_eq!(home.db().projects(true).unwrap().len(), 2);
    }

    #[test]
    fn owner_self_needs_an_explicit_agent_name() {
        let home = Home::new();
        let mut ctx = home.ctx();
        // The MCP client's name is not enough.
        ctx.client = Some("claude-desktop".into());
        let err = super::super::call(&ctx, "timer_start", &json!({ "owner": "self" })).unwrap_err();
        assert!(
            err.0.contains("--agent")
                && err.0.contains("ENDROLL_AGENT")
                && err.0.contains("\"agent\""),
            "{err}"
        );
        // It is the creator, though.
        let user = super::super::call(&ctx, "timer_start", &json!({})).unwrap();
        assert_eq!(user["timer"]["created_by"], "claude-desktop");

        let own = super::super::call(
            &ctx,
            "timer_start",
            &json!({ "owner": "self", "agent": "codex" }),
        )
        .unwrap();
        assert_eq!(own["timer"]["owner"], "codex");
        assert_eq!(own["timer"]["created_by"], "codex");
        // The user's timer keeps running beside it.
        assert_eq!(home.db().running().unwrap().len(), 2);

        ctx.agent = Some("codex".into());
        let stopped = super::super::call(&ctx, "timer_stop", &json!({ "owner": "self" })).unwrap();
        assert_eq!(stopped["stopped"]["owner"], "codex");
        assert_eq!(home.db().running().unwrap().len(), 1);
        let err =
            super::super::call(&ctx, "timer_start", &json!({ "owner": "codex" })).unwrap_err();
        assert!(err.0.contains("\"user\" or \"self\""), "{err}");
    }

    #[test]
    fn stopping_returns_the_entry_or_says_that_nothing_ran() {
        let home = Home::new();
        home.call("timer_start", json!({ "start": home.now - 65 * MIN }))
            .unwrap();
        let stopped = home.call("timer_stop", json!({})).unwrap();
        assert_eq!(stopped["stopped"]["duration"], "1 h 05 min");
        assert_eq!(stopped["stopped"]["end_ts"], home.now);
        let nothing = home.call("timer_stop", json!({})).unwrap();
        assert_eq!(nothing["stopped"], Value::Null);
        assert!(nothing["note"].as_str().unwrap().contains("No timer"));
    }

    #[test]
    fn an_entry_is_added_for_the_agent_itself_with_both_time_forms() {
        let home = Home::new();
        let ctx = home.ctx_as("codex");
        let added = super::super::call(
            &ctx,
            "entry_add",
            &json!({
                "owner": "self",
                "project": "Endroll",
                "create_project": true,
                "description": "Export",
                "start": "2026-06-17T09:00",
                "end": "2026-06-17T10:05",
            }),
        )
        .unwrap();
        let e = &added["entry"];
        assert_eq!(e["owner"], "codex");
        assert_eq!(e["created_by"], "codex");
        assert_eq!(e["project"], "Endroll");
        assert_eq!(e["duration_ms"], 65 * MIN);
        assert_eq!(e["duration"], "1 h 05 min");
        assert!(
            e["start"]
                .as_str()
                .unwrap()
                .starts_with("2026-06-17T09:00:00")
        );
        assert_eq!(
            e["end_ts"].as_i64().unwrap() - e["start_ts"].as_i64().unwrap(),
            65 * MIN
        );
        assert_eq!(e["running"], false);
    }

    #[test]
    fn adding_an_entry_fails_with_a_reason() {
        let home = Home::new();
        let err = home
            .call("entry_add", json!({ "start": "09:00", "end": "10:00" }))
            .unwrap_err();
        assert!(err.0.contains("\"owner\" is required"), "{err}");
        let err = home
            .call(
                "entry_add",
                json!({ "owner": "user", "start": "10:00", "end": "09:00" }),
            )
            .unwrap_err();
        assert!(err.0.contains("cannot end before it starts"), "{err}");
        let err = home
            .call("entry_add", json!({ "owner": "user", "start": "09:00" }))
            .unwrap_err();
        assert!(err.0.contains("\"end\" is required"), "{err}");
        let err = home
            .call(
                "entry_add",
                json!({ "owner": "user", "start": "soon", "end": "10:00" }),
            )
            .unwrap_err();
        assert!(
            err.0.contains("\"start\"") && err.0.contains("soon"),
            "{err}"
        );
    }

    #[test]
    fn entries_are_listed_for_a_range_owner_and_project_most_recent_when_cut() {
        let home = Home::new();
        let db = home.db();
        let p = db.project_create("Website", None, home.now).unwrap();
        home.entry(-5 * HOUR, -4 * HOUR, "user", Some(p.id));
        home.entry(-3 * HOUR, -2 * HOUR, "user", None);
        home.entry(-2 * HOUR, -HOUR, "codex", Some(p.id));
        home.entry(-30 * HOUR, -29 * HOUR, "user", None);

        let all = home.call("entries_list", json!({})).unwrap();
        assert_eq!(all["count"], 3);
        assert_eq!(all["truncated"], false);
        assert_eq!(all["entries"][0]["project"], "Website");
        assert!(
            all["from"]
                .as_str()
                .unwrap()
                .starts_with("2026-06-17T00:00:00")
        );

        let user = home
            .call("entries_list", json!({ "owner": "user" }))
            .unwrap();
        assert_eq!(user["count"], 2);
        let agents = home
            .call("entries_list", json!({ "owner": "agents" }))
            .unwrap();
        assert_eq!(agents["entries"][0]["owner"], "codex");
        let own = super::super::call(
            &home.ctx_as("codex"),
            "entries_list",
            &json!({ "owner": "self" }),
        )
        .unwrap();
        assert_eq!(own["count"], 1);
        let website = home
            .call("entries_list", json!({ "project": p.id }))
            .unwrap();
        assert_eq!(website["count"], 2);
        let yesterday = home
            .call("entries_list", json!({ "range": "yesterday" }))
            .unwrap();
        assert_eq!(yesterday["count"], 1);

        let cut = home.call("entries_list", json!({ "limit": 1 })).unwrap();
        assert_eq!(cut["count"], 3);
        assert_eq!(cut["truncated"], true);
        assert_eq!(cut["entries"].as_array().unwrap().len(), 1);
        assert_eq!(cut["entries"][0]["owner"], "codex");

        let err = home
            .call("entries_list", json!({ "range": "someday" }))
            .unwrap_err();
        assert!(err.0.contains("someday"), "{err}");
        let err = home
            .call("entries_list", json!({ "owner": "self" }))
            .unwrap_err();
        assert!(err.0.contains("--agent"), "{err}");
    }

    #[test]
    fn an_entry_is_changed_and_its_project_set_or_cleared() {
        let home = Home::new();
        let db = home.db();
        let p = db.project_create("Website", None, home.now).unwrap();
        let id = home.entry(-3 * HOUR, -2 * HOUR, "user", None);

        let set = home
            .call(
                "entry_update",
                json!({ "id": id, "project": "Website", "description": "Fixes" }),
            )
            .unwrap();
        assert_eq!(set["entry"]["project_id"], p.id);
        assert_eq!(set["entry"]["description"], "Fixes");
        let cleared = home
            .call("entry_update", json!({ "id": id, "project": null }))
            .unwrap();
        assert_eq!(cleared["entry"]["project"], Value::Null);
        let longer = home
            .call("entry_update", json!({ "id": id, "end": home.now }))
            .unwrap();
        assert_eq!(longer["entry"]["duration"], "3 h 00 min");

        let err = home
            .call("entry_update", json!({ "id": 999, "description": "x" }))
            .unwrap_err();
        assert_eq!(err.0, "no entry with id 999");
        let err = home.call("entry_update", json!({ "id": id })).unwrap_err();
        assert!(err.0.contains("nothing to change"), "{err}");
        let err = home
            .call(
                "entry_update",
                json!({ "id": id, "end": home.now - 10 * HOUR }),
            )
            .unwrap_err();
        assert!(err.0.contains("cannot end before it starts"), "{err}");
        let err = home
            .call("entry_update", json!({ "description": "x" }))
            .unwrap_err();
        assert!(err.0.contains("\"id\" is required"), "{err}");
    }

    #[test]
    fn an_entry_is_deleted_once() {
        let home = Home::new();
        let id = home.entry(-3 * HOUR, -2 * HOUR, "user", None);
        let gone = home.call("entry_delete", json!({ "id": id })).unwrap();
        assert_eq!(gone["deleted"]["id"], id);
        let err = home.call("entry_delete", json!({ "id": id })).unwrap_err();
        assert_eq!(err.0, format!("no entry with id {id}"));
    }

    #[test]
    fn the_report_keeps_the_user_and_agents_apart_per_project_and_day() {
        let home = Home::new();
        let db = home.db();
        let p = db.project_create("Website", None, home.now).unwrap();
        home.entry(-5 * HOUR, -3 * HOUR, "user", Some(p.id));
        home.entry(-3 * HOUR, -2 * HOUR, "user", None);
        home.entry(-2 * HOUR, -HOUR, "codex", Some(p.id));
        home.entry(-30 * HOUR, -29 * HOUR, "user", Some(p.id));
        home.span(-5 * HOUR, -4 * HOUR, "code.exe", "Code", "main.rs");

        let r = home.call("report", json!({})).unwrap();
        assert_eq!(r["user"]["total_ms"], 3 * HOUR);
        assert_eq!(r["user"]["total"], "3 h 00 min");
        assert_eq!(r["user"]["by_project"][0]["project"], "Website");
        assert_eq!(r["user"]["by_project"][0]["duration_ms"], 2 * HOUR);
        assert_eq!(r["user"]["by_project"][0]["entries"], 1);
        assert_eq!(r["user"]["by_project"][1]["project"], Value::Null);
        assert_eq!(r["agents"]["total_ms"], HOUR);
        assert_eq!(r["agents"]["by_project"][0]["owner"], "codex");
        assert_eq!(r["days"].as_array().unwrap().len(), 1);
        let day = &r["days"][0];
        assert_eq!(day["day"], "2026-06-17");
        assert_eq!(day["user_ms"], 3 * HOUR);
        assert_eq!(day["agents_ms"], HOUR);
        assert_eq!(day["active_ms"], HOUR);
        assert_eq!(day["user_projects"].as_array().unwrap().len(), 2);
        assert_eq!(day["agent_projects"][0]["owner"], "codex");

        let week = home
            .call("report", json!({ "range": "last_7_days" }))
            .unwrap();
        assert_eq!(week["day_count"], 2);
        assert_eq!(week["user"]["total_ms"], 4 * HOUR);
        assert_eq!(week["days"][0]["day"], "2026-06-16");

        let err = home
            .call("report", json!({ "from": "10:00", "to": "09:00" }))
            .unwrap_err();
        assert!(err.0.contains("before it starts"), "{err}");
    }

    #[test]
    fn tags_go_in_through_timers_entries_and_updates_and_come_out_on_entries() {
        let home = Home::new();
        let timer = home
            .call(
                "timer_start",
                json!({ "description": "x", "tags": ["Deep", "ui"] }),
            )
            .unwrap();
        assert_eq!(timer["timer"]["tags"], json!(["Deep", "ui"]));
        let added = home
            .call(
                "entry_add",
                json!({
                    "owner": "user",
                    "start": "2026-06-17T08:00",
                    "end": "2026-06-17T09:00",
                    "tags": "review, deep",
                }),
            )
            .unwrap();
        assert_eq!(added["entry"]["tags"], json!(["Deep", "review"]));
        let id = added["entry"]["id"].as_i64().unwrap();
        let updated = home
            .call("entry_update", json!({ "id": id, "tags": ["Ops"] }))
            .unwrap();
        assert_eq!(updated["entry"]["tags"], json!(["Ops"]));
        let cleared = home
            .call("entry_update", json!({ "id": id, "tags": [] }))
            .unwrap();
        assert_eq!(cleared["entry"]["tags"], json!([]));
        let status = home.call("status", json!({})).unwrap();
        assert_eq!(status["timers"][0]["tags"], json!(["Deep", "ui"]));

        let listed = home.call("tags_list", json!({})).unwrap();
        assert_eq!(listed["count"], 4);
        let names: Vec<&str> = listed["tags"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap())
            .collect();
        assert_eq!(names, ["Deep", "Ops", "review", "ui"]);

        for bad in [json!(["a,b"]), json!([""]), json!(["x".repeat(41)])] {
            let err = home
                .call("entry_update", json!({ "id": id, "tags": bad }))
                .unwrap_err();
            assert!(err.0.contains("tag"), "{err}");
        }
        let err = home
            .call("entry_update", json!({ "id": id, "tags": [1] }))
            .unwrap_err();
        assert!(err.0.contains("list of texts"), "{err}");
    }

    #[test]
    fn entries_and_the_report_are_narrowed_by_tag() {
        let home = Home::new();
        let db = home.db();
        let tagged = |start: i64, end: i64, owner: &str, tags: &[&str]| {
            db.entry_add(
                &NewEntry {
                    start_ts: home.now + start,
                    end_ts: Some(home.now + end),
                    owner: owner.into(),
                    created_by: owner.into(),
                    tags: tags.iter().map(|t| t.to_string()).collect(),
                    ..Default::default()
                },
                home.now,
            )
            .unwrap();
        };
        tagged(-5 * HOUR, -4 * HOUR, "user", &["Deep"]);
        tagged(-4 * HOUR, -3 * HOUR - 30 * MIN, "user", &["other"]);
        tagged(-3 * HOUR, -2 * HOUR, "codex", &["deep"]);

        let list = home
            .call("entries_list", json!({ "tag": " DEEP " }))
            .unwrap();
        assert_eq!(list["count"], 2);
        assert_eq!(list["entries"][0]["tags"], json!(["Deep"]));
        let none = home
            .call("entries_list", json!({ "tag": "nothing" }))
            .unwrap();
        assert_eq!(none["count"], 0);

        let all = home.call("report", json!({})).unwrap();
        assert_eq!(all["user"]["total_ms"], HOUR + 30 * MIN);
        assert_eq!(all["tag"], Value::Null);
        let deep = home.call("report", json!({ "tag": "deep" })).unwrap();
        assert_eq!(deep["tag"], "deep");
        assert_eq!(deep["user"]["total_ms"], HOUR);
        assert_eq!(deep["agents"]["total_ms"], HOUR);
        assert_eq!(deep["days"][0]["user_ms"], HOUR);
        assert_eq!(deep["days"][0]["agent_projects"][0]["owner"], "codex");
    }

    #[test]
    fn an_entry_is_continued_as_a_new_timer_and_the_running_one_stops() {
        let home = Home::new();
        let db = home.db();
        db.project_create("Website", None, home.now).unwrap();
        let id = db
            .entry_add(
                &NewEntry {
                    start_ts: home.now - 3 * HOUR,
                    end_ts: Some(home.now - 2 * HOUR),
                    project_id: Some(1),
                    description: "Landing".into(),
                    owner: "user".into(),
                    created_by: "user".into(),
                    tags: vec!["deep".into()],
                },
                home.now,
            )
            .unwrap()
            .id;
        let running = home
            .call("timer_start", json!({ "description": "other" }))
            .unwrap();
        let out = home.call("entry_continue", json!({ "id": id })).unwrap();
        let t = &out["timer"];
        assert_eq!(t["running"], true);
        assert_eq!(t["project"], "Website");
        assert_eq!(t["description"], "Landing");
        assert_eq!(t["tags"], json!(["deep"]));
        assert_eq!(t["owner"], "user");
        assert_eq!(t["created_by"], "agent");
        assert_eq!(t["start_ts"], home.now);
        assert_eq!(out["continued"], id);
        assert_eq!(out["stopped"]["id"], running["timer"]["id"]);
        assert_eq!(out["stopped"]["running"], false);
        assert_eq!(home.db().running().unwrap().len(), 1);

        let err = home
            .call("entry_continue", json!({ "id": t["id"] }))
            .unwrap_err();
        assert!(err.0.contains("still running"), "{err}");
        let err = home
            .call("entry_continue", json!({ "id": 999 }))
            .unwrap_err();
        assert_eq!(err.0, "no entry with id 999");
    }
}
