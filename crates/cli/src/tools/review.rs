//! Time goals, figures and the page of one day.

use end_core::focus::{
    DayReview, Figures, GoalDirection, GoalField, GoalPeriod, GoalProgress, ItemKind, NewTimeGoal,
    TimeGoal, TimeGoalPatch,
};
use end_core::settings::Settings;
use end_time::{Exclusions, SuggestOptions, TimeDb, redact_suggestions};
use serde_json::{Map, Value, json};

use super::focus::{
    choice, minutes_arg, number, put_opt_duration, reload, report_json, shown, who_prop,
};
use super::{
    Args, Ctx, Projects, Tool, ToolError, ToolResult, arg, bool_arg, boolean, fail, integer, obj,
    put_duration, put_time, range_json, req_int, req_str, schema, str_arg, text, time,
};
use crate::timefmt::Range;

/// A goal with its progress. For an application or website the agent may not read, neither its
/// name nor the time spent on it.
fn goal_json(
    g: &TimeGoal,
    progress: Option<&GoalProgress>,
    projects: &Projects,
    settings: &Settings,
) -> Value {
    let (field, named) = match g.field {
        GoalField::Project => ("project", true),
        GoalField::App => ("app", shown(settings, ItemKind::App, &g.value)),
        GoalField::Site => ("site", shown(settings, ItemKind::Site, &g.value)),
    };
    let name = match (g.field, progress) {
        (GoalField::Project, _) => projects.name(g.value.parse().ok()),
        (_, Some(p)) if named => json!(p.name),
        _ => json!(named.then_some(&g.value)),
    };
    let mut out = obj(json!({
        "id": g.id,
        "direction": g.direction,
        "per": g.per,
        "field": field,
        "value": named.then_some(&g.value),
        "name": name,
        "block": g.block,
        "enabled": g.enabled,
        "reached": progress.filter(|_| named).map(|p| p.reached),
        "created_by": g.created_by,
    }));
    put_duration(&mut out, "target", g.ms);
    put_opt_duration(
        &mut out,
        "used",
        progress.filter(|_| named).map(|p| p.used_ms),
    );
    Value::Object(out)
}

pub(super) const TIME_GOALS: Tool = Tool {
    name: "time_goals",
    description: "List the time goals: at least or at most a time per day or week (from Monday) on a project, application or website, with the time used in the present day or week. Example: {}",
    read_only: true,
    schema: || schema(vec![], &[]),
    run: time_goals,
};

fn time_goals(ctx: &Ctx, _args: &Args) -> ToolResult {
    let db = ctx.db()?;
    let projects = Projects::load(&db)?;
    let settings = ctx.settings();
    let progress = db.goal_progress(ctx.now)?;
    let goals: Vec<Value> = db
        .time_goals()?
        .iter()
        .map(|g| {
            let p = progress.iter().find(|p| p.goal.id == g.id);
            goal_json(g, p, &projects, &settings)
        })
        .collect();
    Ok(json!({ "count": goals.len(), "goals": goals }))
}

fn direction_arg(args: &Args) -> Result<Option<GoalDirection>, ToolError> {
    Ok(match str_arg(args, "direction")? {
        None => None,
        Some("at_least") => Some(GoalDirection::AtLeast),
        Some("at_most") => Some(GoalDirection::AtMost),
        Some(_) => return fail("\"direction\" must be at_least or at_most"),
    })
}

fn per_arg(args: &Args) -> Result<Option<GoalPeriod>, ToolError> {
    Ok(match str_arg(args, "per")? {
        None => None,
        Some("day") => Some(GoalPeriod::Day),
        Some("week") => Some(GoalPeriod::Week),
        Some(_) => return fail("\"per\" must be day or week"),
    })
}

fn direction_prop() -> (&'static str, Value) {
    (
        "direction",
        choice(&["at_least", "at_most"], "A target or a limit."),
    )
}

fn per_prop() -> (&'static str, Value) {
    ("per", choice(&["day", "week"], "Per day or per week."))
}

fn goal_saved(ctx: &Ctx, db: &TimeDb, goal: &TimeGoal) -> ToolResult {
    reload(ctx);
    let projects = Projects::load(db)?;
    Ok(json!({ "goal": goal_json(goal, None, &projects, &ctx.settings()) }))
}

fn must_find(db: &TimeDb, id: i64) -> Result<TimeGoal, ToolError> {
    match db.time_goals()?.into_iter().find(|g| g.id == id) {
        Some(g) => Ok(g),
        None => fail(format!("no time goal with id {id}; time_goals shows them")),
    }
}

pub(super) const TIME_GOAL_CREATE: Tool = Tool {
    name: "time_goal_create",
    description: "Add a time goal. field says what value is: project (name or id), app (executable name) or site (host). block (at_most on an app or site only) keeps it away once the limit is used up; set it only when the user asks. Example: {\"direction\": \"at_most\", \"minutes\": 30, \"per\": \"day\", \"field\": \"site\", \"value\": \"youtube.com\"}",
    read_only: false,
    schema: || {
        schema(
            vec![
                direction_prop(),
                ("minutes", number("The time, in minutes.")),
                per_prop(),
                (
                    "field",
                    choice(&["project", "app", "site"], "What value names."),
                ),
                (
                    "value",
                    json!({ "type": ["string", "integer"], "description": "Project name or id, executable name, or host." }),
                ),
                (
                    "block",
                    boolean("Keep it away at the limit. Default false."),
                ),
                who_prop(),
            ],
            &["direction", "minutes", "per", "field", "value"],
        )
    },
    run: time_goal_create,
};

fn time_goal_create(ctx: &Ctx, args: &Args) -> ToolResult {
    let db = ctx.db_for(args)?;
    let field = match req_str(args, "field")? {
        "project" => GoalField::Project,
        "app" => GoalField::App,
        "site" => GoalField::Site,
        _ => return fail("\"field\" must be project, app or site"),
    };
    let value = match arg(args, "value") {
        None => return fail("\"value\" is required"),
        Some(v) if field == GoalField::Project => Projects::load(&db)?.find(v)?.id.to_string(),
        Some(_) => req_str(args, "value")?.to_string(),
    };
    let (Some(direction), Some(per), Some(ms)) = (
        direction_arg(args)?,
        per_arg(args)?,
        minutes_arg(args, "minutes")?,
    ) else {
        return fail("\"direction\", \"minutes\" and \"per\" are required");
    };
    let goal = db.time_goal_create(&NewTimeGoal {
        direction,
        ms,
        per,
        field,
        value,
        block: bool_arg(args, "block")?.unwrap_or(false),
    })?;
    goal_saved(ctx, &db, &goal)
}

pub(super) const TIME_GOAL_UPDATE: Tool = Tool {
    name: "time_goal_update",
    description: "Change a time goal or turn it off and on; only the given fields change. What it is about cannot change. Example: {\"id\": 1, \"minutes\": 45}",
    read_only: false,
    schema: || {
        schema(
            vec![
                ("id", integer("Id of the goal.")),
                direction_prop(),
                ("minutes", number("The time, in minutes.")),
                per_prop(),
                ("block", boolean("Keep it away at the limit.")),
                ("enabled", boolean("false turns it off.")),
                who_prop(),
            ],
            &["id"],
        )
    },
    run: time_goal_update,
};

fn time_goal_update(ctx: &Ctx, args: &Args) -> ToolResult {
    let id = req_int(args, "id")?;
    let db = ctx.db_for(args)?;
    must_find(&db, id)?;
    let patch = TimeGoalPatch {
        direction: direction_arg(args)?,
        ms: minutes_arg(args, "minutes")?,
        per: per_arg(args)?,
        block: bool_arg(args, "block")?,
        enabled: bool_arg(args, "enabled")?,
    };
    let goal = db.time_goal_update(id, &patch)?;
    goal_saved(ctx, &db, &goal)
}

pub(super) const TIME_GOAL_DELETE: Tool = Tool {
    name: "time_goal_delete",
    description: "Delete a time goal; the user can undo it in Endroll's history. Delete only when the user asks. Example: {\"id\": 1}",
    read_only: false,
    schema: || {
        schema(
            vec![("id", integer("Id of the goal.")), who_prop()],
            &["id"],
        )
    },
    run: time_goal_delete,
};

fn time_goal_delete(ctx: &Ctx, args: &Args) -> ToolResult {
    let id = req_int(args, "id")?;
    let db = ctx.db_for(args)?;
    let old = must_find(&db, id)?;
    db.time_goal_delete(id)?;
    reload(ctx);
    let projects = Projects::load(&db)?;
    Ok(json!({ "removed": goal_json(&old, None, &projects, &ctx.settings()) }))
}

// ----- figures and the day ----------------------------------------------------------------------

fn figures_json(f: &Figures, projects: &Projects) -> Value {
    let longest = f.longest.as_ref().map(|s| {
        let mut out = obj(json!({
            "project": projects.name(Some(s.project_id)),
            "project_id": s.project_id,
        }));
        put_time(&mut out, "from", s.from_ts);
        put_time(&mut out, "to", s.to_ts);
        put_duration(&mut out, "duration", s.ms);
        Value::Object(out)
    });
    let by_hour: Vec<Value> = f
        .focus_by_hour
        .iter()
        .enumerate()
        .filter(|(_, ms)| **ms > 0)
        .map(|(hour, ms)| {
            let mut out = obj(json!({ "hour": hour }));
            put_duration(&mut out, "focused", *ms);
            Value::Object(out)
        })
        .collect();
    let mut out = obj(json!({
        "longest_stretch": longest,
        "switches_per_hour": f.switches_per_hour,
        "sessions_completed": f.sessions_completed,
        "sessions_ended_early": f.sessions_ended_early,
        "focus_by_hour": by_hour,
    }));
    put_duration(&mut out, "planned", f.planned_ms);
    put_duration(&mut out, "planned_focused", f.planned_focused_ms);
    Value::Object(out)
}

pub(super) const FIGURES: Tool = Tool {
    name: "figures",
    description: "Figures of a stretch of time (default today): longest stretch on one project, switches between applications per hour of active time, focus sessions completed and ended early, planned against focused time of sessions, and focused time by local hour. Example: {\"from\": \"2026-12-07\", \"to\": \"2026-12-13\"}",
    read_only: true,
    schema: || {
        schema(
            vec![
                ("from", time("Start; default the start of today.")),
                (
                    "to",
                    time("End (exclusive); default now. A date alone includes that day."),
                ),
            ],
            &[],
        )
    },
    run: figures,
};

fn figures(ctx: &Ctx, args: &Args) -> ToolResult {
    let range: Range = super::range_arg(ctx, args)?;
    let db = ctx.db()?;
    let figures = db.figures(range.from, range.to, ctx.now)?;
    let mut out = range_json(range);
    out.extend(obj(figures_json(&figures, &Projects::load(&db)?)));
    Ok(Value::Object(out))
}

pub(super) const DAY_REVIEW: Tool = Tool {
    name: "day_review",
    description: "Everything about one local day: active, break and unsorted time, time per project, focus sessions with goals, events and summary, missed planned sessions, to-dos done, time goals, figures, and entries the activity suggests. Example: {\"day\": \"yesterday\"}",
    read_only: true,
    schema: || {
        schema(
            vec![("day", text("YYYY-MM-DD, today (default) or yesterday."))],
            &[],
        )
    },
    run: day_review,
};

fn day_review(ctx: &Ctx, args: &Args) -> ToolResult {
    let day = super::schedules::day_arg(ctx, args, "day")?;
    let db = ctx.db()?;
    let settings = ctx.settings();
    let projects = Projects::load(&db)?;
    let review: DayReview = db.day_review(day, ctx.now)?;

    let mut out = Map::new();
    out.insert("day".into(), json!(crate::timefmt::day_text(day)));
    put_time(&mut out, "from", review.from_ts);
    put_time(&mut out, "to", review.to_ts);
    for (key, ms) in [
        ("active", review.active_ms),
        ("passive", review.passive_ms),
        ("break", review.break_ms),
        ("unsorted", review.unsorted_ms),
        ("entries", review.entries_ms),
    ] {
        put_duration(&mut out, key, ms);
    }
    let shares: Vec<Value> = review
        .projects
        .iter()
        .map(|p| {
            let mut share = obj(json!({
                "project": p.name,
                "project_id": p.project_id,
                "is_break": p.is_break,
            }));
            put_duration(&mut share, "activity", p.activity_ms);
            put_duration(&mut share, "entries", p.entries_ms);
            Value::Object(share)
        })
        .collect();
    out.insert("projects".into(), json!(shares));
    let sessions: Vec<Value> = review
        .sessions
        .iter()
        .map(|r| {
            report_json(
                &r.session, &r.events, &r.summary, &projects, &settings, ctx.now,
            )
        })
        .collect();
    out.insert("sessions".into(), json!(sessions));
    let missed: Vec<Value> = review
        .missed
        .iter()
        .map(|m| {
            let mut missed = obj(json!({ "schedule_id": m.schedule_id, "name": m.name }));
            put_time(&mut missed, "start", m.start_ts);
            Value::Object(missed)
        })
        .collect();
    out.insert("missed".into(), json!(missed));
    let done: Vec<Value> = review
        .todos_done
        .iter()
        .map(|t| super::todos::todo_json(t, &projects))
        .collect();
    out.insert("todos_done".into(), json!(done));
    let goals: Vec<Value> = review
        .goals
        .iter()
        .map(|p| goal_json(&p.goal, Some(p), &projects, &settings))
        .collect();
    out.insert("goals".into(), json!(goals));
    out.insert("figures".into(), figures_json(&review.figures, &projects));

    let opts = SuggestOptions::default();
    let excluded = Exclusions::from(&settings);
    let suggestions: Vec<Value> = redact_suggestions(
        db.suggest_excluding(review.from_ts, review.to_ts, ctx.now, &opts, &excluded)?,
        &excluded,
    )
    .iter()
    .filter(|s| s.apps.iter().any(|app| app != end_time::EXCLUDED_APP))
    .map(|s| {
        let mut out = obj(json!({
            "project": projects.name(Some(s.project_id)),
            "project_id": s.project_id,
            "apps": s.apps,
        }));
        put_time(&mut out, "start", s.start_ts);
        put_time(&mut out, "end", s.end_ts);
        Value::Object(out)
    })
    .collect();
    out.insert("suggestions".into(), json!(suggestions));
    Ok(Value::Object(out))
}
