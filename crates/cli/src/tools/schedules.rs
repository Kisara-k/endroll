//! Planned focus sessions. They are written to the time record; a running recorder is told to read
//! them again.

use chrono::{Days, NaiveDate, NaiveTime, Timelike};
use end_core::focus::{DayState, NewSchedule, NewSession, Schedule, SchedulePatch};
use end_core::storage::day_of;
use end_time::TimeDb;
use serde_json::{Value, json};

use super::focus::{apply_session, put_opt_duration, reload, session_props, who_prop};
use super::{
    Args, Ctx, Projects, Tool, ToolError, ToolResult, arg, bool_arg, boolean, fail, integer, obj,
    req_int, schema, str_arg, text,
};

const WEEKDAYS: [&str; 7] = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];

/// A local day as YYYYMMDD: `today` (the default), `yesterday`, `tomorrow` or a date.
pub(super) fn day_arg(ctx: &Ctx, args: &Args, key: &str) -> Result<u32, ToolError> {
    let today = day_of(ctx.now);
    let text = str_arg(args, key)?.unwrap_or("today").trim();
    let date = NaiveDate::parse_from_str(&today.to_string(), "%Y%m%d").unwrap_or_default();
    let date = match text.to_lowercase().as_str() {
        "today" => Some(date),
        "yesterday" => date.checked_sub_days(Days::new(1)),
        "tomorrow" => date.checked_add_days(Days::new(1)),
        other => NaiveDate::parse_from_str(other, "%Y-%m-%d").ok(),
    };
    match date.and_then(|d| d.format("%Y%m%d").to_string().parse().ok()) {
        Some(day) => Ok(day),
        None => fail(format!("\"{key}\" must be a day like 2026-12-10 or today")),
    }
}

fn start_arg(args: &Args) -> Result<Option<u32>, ToolError> {
    let Some(text) = str_arg(args, "start")? else {
        return Ok(None);
    };
    match NaiveTime::parse_from_str(text.trim(), "%H:%M") {
        Ok(t) => Ok(Some(t.hour() * 60 + t.minute())),
        Err(_) => fail("\"start\" must be a local time of day like 09:30"),
    }
}

fn weekdays_arg(args: &Args) -> Result<Option<u8>, ToolError> {
    let Some(value) = arg(args, "weekdays") else {
        return Ok(None);
    };
    let bits = value.as_array().and_then(|days| {
        days.iter().try_fold(0u8, |bits, day| {
            let day = day.as_str()?.trim().to_lowercase();
            let bit = WEEKDAYS.iter().position(|w| *w == day)?;
            Some(bits | 1 << bit)
        })
    });
    match bits {
        Some(bits) => Ok(Some(bits)),
        None => fail("\"weekdays\" must be a list of mon, tue, wed, thu, fri, sat, sun"),
    }
}

fn optional_day(ctx: &Ctx, args: &Args) -> Result<Option<u32>, ToolError> {
    match arg(args, "day") {
        None => Ok(None),
        Some(_) => day_arg(ctx, args, "day").map(Some),
    }
}

fn schedule_json(s: &Schedule, projects: &Projects, today: Option<DayState>) -> Value {
    let new = &s.session;
    let weekdays = s.weekdays.map(|bits| {
        WEEKDAYS
            .iter()
            .enumerate()
            .filter(|(i, _)| bits & (1 << i) != 0)
            .map(|(_, d)| *d)
            .collect::<Vec<_>>()
    });
    let goals: Vec<Value> = new
        .goals
        .iter()
        .map(|g| json!({ "text": g.text, "todo_id": g.todo_id }))
        .collect();
    let mut out = obj(json!({
        "id": s.id,
        "name": s.name,
        "enabled": s.enabled,
        "day": s.day.map(crate::timefmt::day_text),
        "weekdays": weekdays,
        "start": format!("{:02}:{:02}", s.start_minute / 60, s.start_minute % 60),
        "from_day": crate::timefmt::day_text(s.from_day),
        "today": today,
        "intention": new.intention,
        "goals": goals,
        "project": projects.name(new.project_id),
        "project_id": new.project_id,
        "todo_id": new.todo_id,
        "list_id": new.options.list_id,
        "reference": new.reference,
        "created_by": s.created_by,
    }));
    put_opt_duration(&mut out, "planned", new.planned_ms);
    put_opt_duration(&mut out, "break_every", new.options.break_every_ms);
    put_opt_duration(&mut out, "break_length", new.options.break_ms);
    put_opt_duration(&mut out, "checkin_every", new.options.checkin_every_ms);
    Value::Object(out)
}

fn saved(ctx: &Ctx, db: &TimeDb, schedule: &Schedule) -> ToolResult {
    reload(ctx);
    let projects = Projects::load(db)?;
    Ok(json!({ "schedule": schedule_json(schedule, &projects, None) }))
}

fn must_find(db: &TimeDb, id: i64) -> Result<Schedule, ToolError> {
    match db.schedule(id)? {
        Some(s) => Ok(s),
        None => fail(format!(
            "no planned session with id {id}; focus_schedules shows them"
        )),
    }
}

pub(super) const FOCUS_SCHEDULES: Tool = Tool {
    name: "focus_schedules",
    description: "List the planned focus sessions: one day or weekdays, the local start time, what would start, and what became of today's (started, missed, skipped, or null). Example: {}",
    read_only: true,
    schema: || schema(vec![], &[]),
    run: focus_schedules,
};

fn focus_schedules(ctx: &Ctx, _args: &Args) -> ToolResult {
    let db = ctx.db()?;
    let projects = Projects::load(&db)?;
    let today = day_of(ctx.now);
    let days = db.schedule_days(today, today)?;
    let list: Vec<Value> = db
        .schedules()?
        .iter()
        .map(|s| {
            let state = days.iter().find(|d| d.schedule_id == s.id).map(|d| d.state);
            schedule_json(s, &projects, state)
        })
        .collect();
    Ok(json!({ "count": list.len(), "schedules": list }))
}

/// The properties that say when.
fn when_props() -> Vec<(&'static str, Value)> {
    vec![
        ("name", text("Shown in notices; default the intention.")),
        (
            "day",
            text("One day, YYYY-MM-DD, today or tomorrow; use this or weekdays."),
        ),
        (
            "weekdays",
            json!({
                "type": "array",
                "items": { "type": "string", "enum": WEEKDAYS },
                "description": "Repeat on these days; use this or day.",
            }),
        ),
        ("start", text("Local start time, HH:MM.")),
    ]
}

pub(super) const SCHEDULE_CREATE: Tool = Tool {
    name: "schedule_create",
    description: "Plan a focus session for one day or for weekdays at a local time, with what focus_start takes. The recorder starts it. Example: {\"weekdays\": [\"mon\", \"fri\"], \"start\": \"09:00\", \"minutes\": 90, \"intention\": \"Writing\"}",
    read_only: false,
    schema: || {
        let mut props = when_props();
        props.extend(session_props());
        props.push(who_prop());
        schema(props, &["start"])
    },
    run: schedule_create,
};

fn schedule_create(ctx: &Ctx, args: &Args) -> ToolResult {
    let db = ctx.db_for(args)?;
    let mut session = NewSession::default();
    apply_session(&db, args, &mut session)?;
    let Some(start_minute) = start_arg(args)? else {
        return fail("\"start\" is required");
    };
    let new = NewSchedule {
        name: str_arg(args, "name")?.unwrap_or_default().to_string(),
        day: optional_day(ctx, args)?,
        weekdays: weekdays_arg(args)?,
        start_minute,
        session,
    };
    let created = db.schedule_create(&new, ctx.now)?;
    saved(ctx, &db, &created)
}

pub(super) const SCHEDULE_UPDATE: Tool = Tool {
    name: "schedule_update",
    description: "Change a planned focus session, or turn it off and on; only the given fields change. Example: {\"id\": 2, \"enabled\": false}",
    read_only: false,
    schema: || {
        let mut props = vec![
            ("id", integer("Id of the planned session.")),
            ("enabled", boolean("false turns it off.")),
        ];
        props.extend(when_props());
        props.extend(session_props());
        props.push(who_prop());
        schema(props, &["id"])
    },
    run: schedule_update,
};

fn schedule_update(ctx: &Ctx, args: &Args) -> ToolResult {
    let id = req_int(args, "id")?;
    let db = ctx.db_for(args)?;
    let old = must_find(&db, id)?;
    let mut session = old.session.clone();
    apply_session(&db, args, &mut session)?;
    let patch = SchedulePatch {
        name: str_arg(args, "name")?.map(str::to_string),
        enabled: bool_arg(args, "enabled")?,
        day: optional_day(ctx, args)?,
        weekdays: weekdays_arg(args)?,
        start_minute: start_arg(args)?,
        session: (session != old.session).then_some(session),
    };
    let changed = db.schedule_update(id, &patch, ctx.now)?;
    saved(ctx, &db, &changed)
}

pub(super) const SCHEDULE_DELETE: Tool = Tool {
    name: "schedule_delete",
    description: "Delete a planned focus session; the user can undo it in Endroll's history. Delete only when the user asks. Example: {\"id\": 2}",
    read_only: false,
    schema: || {
        schema(
            vec![("id", integer("Id of the planned session.")), who_prop()],
            &["id"],
        )
    },
    run: schedule_delete,
};

fn schedule_delete(ctx: &Ctx, args: &Args) -> ToolResult {
    let id = req_int(args, "id")?;
    let db = ctx.db_for(args)?;
    let old = must_find(&db, id)?;
    db.schedule_delete(id)?;
    reload(ctx);
    let projects = Projects::load(&db)?;
    Ok(json!({ "removed": schedule_json(&old, &projects, None) }))
}

pub(super) const SCHEDULE_SKIP: Tool = Tool {
    name: "schedule_skip",
    description: "Leave out a planned focus session on one day (default today); undo: true takes that back. Example: {\"id\": 2, \"day\": \"tomorrow\"}",
    read_only: false,
    schema: || {
        schema(
            vec![
                ("id", integer("Id of the planned session.")),
                ("day", text("YYYY-MM-DD, today or tomorrow; default today.")),
                ("undo", boolean("Take the skip back. Default false.")),
                who_prop(),
            ],
            &["id"],
        )
    },
    run: schedule_skip,
};

fn schedule_skip(ctx: &Ctx, args: &Args) -> ToolResult {
    let id = req_int(args, "id")?;
    let day = day_arg(ctx, args, "day")?;
    let undo = bool_arg(args, "undo")?.unwrap_or(false);
    let db = ctx.db_for(args)?;
    must_find(&db, id)?;
    db.schedule_mark(id, day, (!undo).then_some(DayState::Skipped))?;
    reload(ctx);
    Ok(json!({ "id": id, "day": crate::timefmt::day_text(day), "skipped": !undo }))
}
