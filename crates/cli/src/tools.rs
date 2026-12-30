//! The tool registry: every tool once, with its name, description, JSON input schema and handler.
//! `endroll-cli mcp` serves it as MCP tools, `endroll-cli call` runs one tool, and
//! `endroll-cli tools` prints it.
//!
//! Rules that hold for every tool:
//! - No SQL here: the time record is reached only through [`end_time::TimeDb`].
//! - The settings file is read on every call, so a privacy switch the user flips applies at once.
//! - Window titles leave only through `end_time::redact` and `end_time::redact_totals`; excluded
//!   applications are never named; nothing reads or names the screenshot archive.
//! - Every time in a result comes as `<name>_ts` (Unix milliseconds) and `<name>` (local
//!   RFC 3339); every duration as `<name>_ms` and a readable `<name>`.

mod activity;
mod catalog;
mod countdown;
mod entries;
mod focus;
mod lists;
mod review;
mod schedules;
#[cfg(test)]
pub(crate) mod testkit;
mod todos;

use std::fmt;
use std::path::PathBuf;

use end_core::settings::Settings;
use end_core::{ipc, paths};
use end_time::{Actor, Entry, MAX_NAME_CHARS, OwnerFilter, Project, TimeDb, USER};
use serde_json::{Map, Value, json};

use crate::timefmt::{self, Range};

/// The arguments of one call: a JSON object.
pub type Args = Map<String, Value>;

/// What a tool returns: a JSON object, or a message for the caller.
pub type ToolResult = Result<Value, ToolError>;

/// A failed tool call. The text is written for the agent that made the call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolError(pub String);

impl fmt::Display for ToolError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<end_time::Error> for ToolError {
    fn from(e: end_time::Error) -> Self {
        ToolError(e.to_string())
    }
}

impl From<String> for ToolError {
    fn from(message: String) -> Self {
        ToolError(message)
    }
}

pub(crate) fn fail<T>(message: impl Into<String>) -> Result<T, ToolError> {
    Err(ToolError(message.into()))
}

/// One tool of the registry.
pub struct Tool {
    pub name: &'static str,
    /// Written for a language model: what it does, when to use it, the arguments, an example.
    pub description: &'static str,
    /// The tool changes nothing.
    pub read_only: bool,
    /// JSON Schema of the arguments.
    pub schema: fn() -> Value,
    pub run: fn(&Ctx, &Args) -> ToolResult,
}

/// Every tool, in the order they are listed.
pub fn registry() -> &'static [Tool] {
    static TOOLS: [Tool; 48] = [
        entries::STATUS,
        entries::TIMER_START,
        entries::TIMER_STOP,
        entries::ENTRIES_LIST,
        entries::ENTRY_ADD,
        entries::ENTRY_UPDATE,
        entries::ENTRY_DELETE,
        entries::ENTRY_CONTINUE,
        catalog::TAGS_LIST,
        catalog::PROJECTS_LIST,
        catalog::PROJECT_CREATE,
        catalog::PROJECT_UPDATE,
        catalog::RULES_LIST,
        catalog::RULE_CREATE,
        catalog::RULE_DELETE,
        activity::ACTIVITY_SUMMARY,
        activity::ACTIVITY_TIMELINE,
        entries::REPORT,
        activity::SUGGEST_ENTRIES,
        countdown::COUNTDOWN_LIST,
        countdown::COUNTDOWN_ADD,
        countdown::COUNTDOWN_CONTROL,
        countdown::COUNTDOWN_REMOVE,
        focus::FOCUS,
        focus::FOCUS_SESSIONS,
        focus::FOCUS_START,
        focus::FOCUS_CONTROL,
        focus::FOCUS_EDIT,
        focus::FOCUS_GOAL,
        schedules::FOCUS_SCHEDULES,
        schedules::SCHEDULE_CREATE,
        schedules::SCHEDULE_UPDATE,
        schedules::SCHEDULE_DELETE,
        schedules::SCHEDULE_SKIP,
        lists::BLOCK_LISTS,
        lists::BLOCK_LIST_CREATE,
        lists::BLOCK_LIST_UPDATE,
        lists::BLOCK_LIST_DELETE,
        todos::TODOS,
        todos::TODO_CREATE,
        todos::TODO_UPDATE,
        todos::TODO_DELETE,
        review::TIME_GOALS,
        review::TIME_GOAL_CREATE,
        review::TIME_GOAL_UPDATE,
        review::TIME_GOAL_DELETE,
        review::DAY_REVIEW,
        review::FIGURES,
    ];
    &TOOLS
}

/// The registry as JSON: names, descriptions and input schemas.
pub fn describe() -> Value {
    let tools: Vec<Value> = registry()
        .iter()
        .map(|t| {
            json!({
                "name": t.name,
                "description": t.description,
                "read_only": t.read_only,
                "input_schema": (t.schema)(),
            })
        })
        .collect();
    json!({ "tools": tools })
}

/// Run one tool. `args` is a JSON object, or null for no arguments.
pub fn call(ctx: &Ctx, name: &str, args: &Value) -> ToolResult {
    let Some(tool) = registry().iter().find(|t| t.name == name) else {
        let names: Vec<&str> = registry().iter().map(|t| t.name).collect();
        return fail(format!(
            "unknown tool \"{name}\"; the tools are: {}",
            names.join(", ")
        ));
    };
    let empty = Args::new();
    let args = match args {
        Value::Null => &empty,
        Value::Object(map) => map,
        _ => return fail("the arguments of a tool must be a JSON object"),
    };
    // A misspelled argument would otherwise be ignored without a word.
    let schema = (tool.schema)();
    let known = schema["properties"].as_object();
    for key in args.keys() {
        if !known.is_some_and(|k| k.contains_key(key)) {
            let names: Vec<&str> = known
                .map(|k| k.keys().map(String::as_str).collect())
                .unwrap_or_default();
            return fail(format!(
                "{name} has no argument \"{key}\"; it takes: {}",
                if names.is_empty() {
                    "no arguments".to_string()
                } else {
                    names.join(", ")
                }
            ));
        }
    }
    (tool.run)(ctx, args)
}

/// Where one call runs and who makes it.
pub struct Ctx {
    /// The time record.
    pub db_path: PathBuf,
    /// The settings file; read on every call.
    pub settings_path: PathBuf,
    /// The recorder's control pipe.
    pub pipe: String,
    /// Agent name given explicitly: `--agent` or `ENDROLL_AGENT`.
    pub agent: Option<String>,
    /// Name the MCP client reported about itself. Used for `created_by` only.
    pub client: Option<String>,
    /// The time of the call, Unix milliseconds.
    pub now: i64,
}

impl Ctx {
    /// The context of a call in this process: paths from `ENDROLL_HOME` or the real home.
    pub fn from_env(agent: Option<String>, client: Option<String>) -> Self {
        Self {
            db_path: paths::time_db_path(),
            settings_path: paths::settings_path(),
            pipe: paths::pipe_name(),
            agent,
            client,
            now: chrono::Utc::now().timestamp_millis(),
        }
    }

    pub(crate) fn settings(&self) -> Settings {
        Settings::load_from(&self.settings_path)
    }

    pub(crate) fn db(&self) -> Result<TimeDb, ToolError> {
        self.db_for(&Args::new())
    }

    /// [`Ctx::db`] for a tool with an `agent` argument: its changes are recorded under the name
    /// that `created_by` gives.
    pub(crate) fn db_for(&self, args: &Args) -> Result<TimeDb, ToolError> {
        // A name that cannot be used stops the tools that need one; reading goes on.
        let actor = actor(&created_by(self, args).unwrap_or_else(|_| "agent".to_string()));
        let db = TimeDb::open(&self.db_path)?;
        db.set_actor(actor);
        Ok(db)
    }

    /// Send one request to the recorder and sort the answer.
    pub(crate) fn ask_recorder(&self, request: ipc::Request) -> Recorder {
        match ipc::send_to(&self.pipe, request) {
            Ok(ipc::Response::Ok { status }) => Recorder::Up(Box::new(status)),
            Ok(ipc::Response::Error { message }) => Recorder::Refused(message),
            Ok(_) => Recorder::Failed("the recorder gave an unexpected answer".into()),
            Err(e) if ipc::is_not_running(&e) => Recorder::Down,
            Err(e) => Recorder::Failed(format!("the recorder could not be asked: {e}")),
        }
    }
}

/// The answer of the recorder to one request.
pub(crate) enum Recorder {
    /// It answered with its status.
    Up(Box<ipc::Status>),
    /// Nothing listens on the control pipe.
    Down,
    /// It answered with an error sentence.
    Refused(String),
    /// The pipe exists but the conversation failed.
    Failed(String),
}

impl Recorder {
    /// The `recorder` part of `status`. Never includes the archive location.
    pub(crate) fn json(&self) -> Value {
        match self {
            Recorder::Up(status) => {
                let mut out = obj(json!({
                    "running": true,
                    "tracking": status.tracking,
                    "tracking_paused": status.tracking_paused,
                    "screenshots_paused": status.screenshots_paused,
                    "suspended": status.suspended,
                    "version": status.version,
                }));
                put_time(&mut out, "started", status.started_ts);
                Value::Object(out)
            }
            Recorder::Refused(message) => json!({ "running": true, "error": message }),
            Recorder::Down => json!({
                "running": false,
                "tracking": false,
                "note": "The recorder is not running, so no activity is being recorded. Timers, entries, projects and reports work all the same. Countdowns need the recorder.",
            }),
            Recorder::Failed(message) => json!({ "running": null, "error": message }),
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Schemas

/// An object schema from its properties and the names of the required ones.
pub(crate) fn schema(properties: Vec<(&str, Value)>, required: &[&str]) -> Value {
    let properties: Map<String, Value> = properties
        .into_iter()
        .map(|(name, value)| (name.to_string(), value))
        .collect();
    json!({
        "type": "object",
        "properties": properties,
        "required": required,
        "additionalProperties": false,
    })
}

pub(crate) fn text(description: &str) -> Value {
    json!({ "type": "string", "description": description })
}

pub(crate) fn integer(description: &str) -> Value {
    json!({ "type": "integer", "description": description })
}

pub(crate) fn boolean(description: &str) -> Value {
    json!({ "type": "boolean", "description": description })
}

/// A time: text in one of the accepted forms, or Unix milliseconds.
pub(crate) fn time(description: &str) -> Value {
    json!({
        "type": ["string", "integer"],
        "description": format!(
            "{description} RFC 3339 (2026-12-10T09:30:00+01:00), local time (2026-12-10T09:30), a local date (2026-12-10), a time of today (09:30), \"now\", or Unix milliseconds (a *_ts value of a result)."
        ),
    })
}

/// A project by name or id.
pub(crate) fn project(description: &str) -> Value {
    json!({ "type": ["string", "integer"], "description": description })
}

/// The `range`, `from` and `to` properties of a tool that looks at a stretch of time.
pub(crate) fn range_props() -> Vec<(&'static str, Value)> {
    vec![
        (
            "range",
            text(
                "Which days: today (default), yesterday, this_week (Monday to Sunday), last_7_days, or one local date like 2026-12-10. Use this or from/to, not both.",
            ),
        ),
        ("from", time("Start of the range, instead of \"range\".")),
        (
            "to",
            time(
                "End of the range (exclusive); default now. A date alone includes that whole day.",
            ),
        ),
    ]
}

pub(crate) fn limit_prop(what: &str) -> (&'static str, Value) {
    (
        "limit",
        json!({
            "type": "integer",
            "minimum": 1,
            "maximum": MAX_LIMIT,
            "description": format!("Most {what} to return; default {DEFAULT_LIMIT}. When there are more, \"truncated\" is true."),
        }),
    )
}

pub(crate) fn agent_prop() -> (&'static str, Value) {
    (
        "agent",
        text(
            "Your agent name, for example \"claude-code\". Needed for owner \"self\" unless the program was started with --agent or ENDROLL_AGENT. Use the same name every time.",
        ),
    )
}

/// The `tags` property of the tools that write entries.
pub(crate) fn tags_prop(what: &str) -> Value {
    json!({
        "type": "array",
        "items": { "type": "string" },
        "description": format!("{what} Tag names are 1 to 40 characters without a comma, compared without regard to case; new names are created."),
    })
}

// ---------------------------------------------------------------------------------------------
// Arguments

pub(crate) const DEFAULT_LIMIT: usize = 200;
pub(crate) const MAX_LIMIT: usize = 1000;

/// An argument that is present and not null.
pub(crate) fn arg<'a>(args: &'a Args, key: &str) -> Option<&'a Value> {
    args.get(key).filter(|v| !v.is_null())
}

pub(crate) fn str_arg<'a>(args: &'a Args, key: &str) -> Result<Option<&'a str>, ToolError> {
    match arg(args, key) {
        None => Ok(None),
        Some(Value::String(s)) => Ok(Some(s)),
        Some(_) => fail(format!("\"{key}\" must be text")),
    }
}

pub(crate) fn req_str<'a>(args: &'a Args, key: &str) -> Result<&'a str, ToolError> {
    match str_arg(args, key)? {
        Some(s) => Ok(s),
        None => fail(format!("\"{key}\" is required")),
    }
}

/// A list of tag names: an array of text, or one text with the names separated by commas.
pub(crate) fn tags_arg(args: &Args, key: &str) -> Result<Option<Vec<String>>, ToolError> {
    match arg(args, key) {
        None => Ok(None),
        Some(Value::String(s)) => Ok(Some(
            s.split(',')
                .map(str::trim)
                .filter(|t| !t.is_empty())
                .map(str::to_string)
                .collect(),
        )),
        Some(Value::Array(items)) => items
            .iter()
            .map(|v| match v {
                Value::String(s) => Ok(s.clone()),
                _ => fail(format!("\"{key}\" must be a list of texts")),
            })
            .collect::<Result<Vec<_>, _>>()
            .map(Some),
        Some(_) => fail(format!("\"{key}\" must be a list of texts")),
    }
}

/// A whole number; text that holds one is accepted too.
pub(crate) fn int_arg(args: &Args, key: &str) -> Result<Option<i64>, ToolError> {
    let number = match arg(args, key) {
        None => return Ok(None),
        Some(Value::Number(n)) => n.as_i64(),
        Some(Value::String(s)) => s.trim().parse().ok(),
        Some(_) => None,
    };
    match number {
        Some(n) => Ok(Some(n)),
        None => fail(format!("\"{key}\" must be a whole number")),
    }
}

pub(crate) fn req_int(args: &Args, key: &str) -> Result<i64, ToolError> {
    match int_arg(args, key)? {
        Some(n) => Ok(n),
        None => fail(format!("\"{key}\" is required")),
    }
}

pub(crate) fn bool_arg(args: &Args, key: &str) -> Result<Option<bool>, ToolError> {
    match arg(args, key) {
        None => Ok(None),
        Some(Value::Bool(b)) => Ok(Some(*b)),
        Some(_) => fail(format!("\"{key}\" must be true or false")),
    }
}

/// A time argument as text: a number stands for Unix milliseconds.
fn time_text(args: &Args, key: &str) -> Result<Option<String>, ToolError> {
    match arg(args, key) {
        None => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(Value::Number(n)) if n.is_i64() => Ok(Some(n.to_string())),
        Some(_) => fail(format!("\"{key}\" must be a time")),
    }
}

pub(crate) fn time_arg(ctx: &Ctx, args: &Args, key: &str) -> Result<Option<i64>, ToolError> {
    match time_text(args, key)? {
        None => Ok(None),
        Some(text) => match timefmt::parse_time(&text, ctx.now) {
            Ok(ts) => Ok(Some(ts)),
            Err(e) => fail(format!("\"{key}\": {e}")),
        },
    }
}

/// The range of the `range`, `from` and `to` arguments; today when none is given.
pub(crate) fn range_arg(ctx: &Ctx, args: &Args) -> Result<Range, ToolError> {
    let range = str_arg(args, "range")?;
    let from = time_text(args, "from")?;
    let to = time_text(args, "to")?;
    Ok(timefmt::parse_range(
        range,
        from.as_deref(),
        to.as_deref(),
        ctx.now,
    )?)
}

pub(crate) fn limit_arg(args: &Args) -> Result<usize, ToolError> {
    match int_arg(args, "limit")? {
        None => Ok(DEFAULT_LIMIT),
        Some(n) if n >= 1 => Ok((n as usize).min(MAX_LIMIT)),
        Some(_) => fail("\"limit\" must be at least 1"),
    }
}

/// Keep the last `limit` items (the most recent of a list in time order). True when cut.
pub(crate) fn keep_last<T>(mut items: Vec<T>, limit: usize) -> (Vec<T>, bool) {
    let cut = items.len() > limit;
    if cut {
        items.drain(..items.len() - limit);
    }
    (items, cut)
}

// ---------------------------------------------------------------------------------------------
// Who is calling

const SELF_HELP: &str = "owner \"self\" needs an agent name, so that two agents never share a timer: start endroll-cli with --agent <name>, set the environment variable ENDROLL_AGENT, or pass the \"agent\" argument";

/// A usable agent name: trimmed, not empty, not the user's, at most [`MAX_NAME_CHARS`] characters.
fn clean_agent(name: &str) -> Result<String, ToolError> {
    let name = name.trim();
    if name.is_empty() {
        return fail("the agent name must not be empty");
    }
    if name.eq_ignore_ascii_case(USER) {
        return fail("the agent name cannot be \"user\": that is the person's own time");
    }
    if name.chars().count() > MAX_NAME_CHARS {
        return fail(format!(
            "the agent name can have at most {MAX_NAME_CHARS} characters"
        ));
    }
    Ok(name.to_string())
}

/// The agent name given explicitly: the tool's `agent` argument, else `--agent` or
/// `ENDROLL_AGENT`. The MCP client's reported name does not count.
pub(crate) fn explicit_agent(ctx: &Ctx, args: &Args) -> Result<Option<String>, ToolError> {
    match str_arg(args, "agent")?.or(ctx.agent.as_deref()) {
        Some(name) => clean_agent(name).map(Some),
        None => Ok(None),
    }
}

/// Who creates an entry: the explicit agent name, else the MCP client's name, else `agent`.
pub(crate) fn created_by(ctx: &Ctx, args: &Args) -> Result<String, ToolError> {
    if let Some(name) = explicit_agent(ctx, args)? {
        return Ok(name);
    }
    let client: String = ctx
        .client
        .as_deref()
        .unwrap_or("")
        .trim()
        .chars()
        .take(MAX_NAME_CHARS)
        .collect();
    let client = client.trim();
    Ok(if client.is_empty() || client.eq_ignore_ascii_case(USER) {
        "agent".to_string()
    } else {
        client.to_string()
    })
}

/// Who the changes of this program are recorded as: the agent of this name.
fn actor(name: &str) -> Actor {
    Actor::agent(name)
}

/// The owner a writing tool acts for: `user`, or `self` (the explicit agent name).
/// `default` applies when the argument is missing; `None` makes it required.
pub(crate) fn owner_arg(
    ctx: &Ctx,
    args: &Args,
    default: Option<&str>,
) -> Result<String, ToolError> {
    let Some(owner) = str_arg(args, "owner")?.or(default) else {
        return fail(
            "\"owner\" is required: \"self\" for your own work as an agent, \"user\" for the person's time",
        );
    };
    match owner.trim().to_lowercase().as_str() {
        "user" => Ok(USER.to_string()),
        "self" => match explicit_agent(ctx, args)? {
            Some(name) => Ok(name),
            None => fail(SELF_HELP),
        },
        _ => fail(format!(
            "\"owner\" must be \"user\" or \"self\", not \"{owner}\""
        )),
    }
}

/// Whose entries a listing covers: `all` (default), `user`, `agents`, `self`, or an agent's name.
pub(crate) fn owner_filter(ctx: &Ctx, args: &Args) -> Result<OwnerFilter, ToolError> {
    let Some(owner) = str_arg(args, "owner")? else {
        return Ok(OwnerFilter::All);
    };
    Ok(match owner.trim().to_lowercase().as_str() {
        "all" => OwnerFilter::All,
        "user" => OwnerFilter::User,
        "agents" => OwnerFilter::Agents,
        "self" => match explicit_agent(ctx, args)? {
            Some(name) => OwnerFilter::Owner(name),
            None => return fail(SELF_HELP),
        },
        "" => return fail("\"owner\" must not be empty"),
        _ => OwnerFilter::Owner(owner.trim().to_string()),
    })
}

// ---------------------------------------------------------------------------------------------
// Projects by name

/// All projects, archived ones too, to turn ids into names and names into ids.
pub(crate) struct Projects(Vec<Project>);

impl Projects {
    pub(crate) fn load(db: &TimeDb) -> Result<Self, ToolError> {
        Ok(Self(db.projects(true)?))
    }

    /// The name of a project, or null for none.
    pub(crate) fn name(&self, id: Option<i64>) -> Value {
        id.and_then(|id| self.0.iter().find(|p| p.id == id))
            .map_or(Value::Null, |p| Value::String(p.name.clone()))
    }

    fn by_name(&self, name: &str) -> Option<&Project> {
        let wanted = name.trim().to_lowercase();
        self.0.iter().find(|p| p.name.to_lowercase() == wanted)
    }

    fn names(&self) -> String {
        if self.0.is_empty() {
            "there are no projects yet".to_string()
        } else {
            let names: Vec<&str> = self.0.iter().map(|p| p.name.as_str()).collect();
            format!("existing projects: {}", names.join(", "))
        }
    }

    /// The project a tool argument names: a name (case does not matter) or an id.
    pub(crate) fn find(&self, value: &Value) -> Result<&Project, ToolError> {
        match value {
            Value::Number(n) => {
                match n.as_i64().and_then(|id| self.0.iter().find(|p| p.id == id)) {
                    Some(p) => Ok(p),
                    None => fail(format!("no project with id {n}; {}", self.names())),
                }
            }
            Value::String(name) => {
                if let Some(p) = self.by_name(name) {
                    return Ok(p);
                }
                // An id sent as text.
                let by_id = name
                    .trim()
                    .parse::<i64>()
                    .ok()
                    .and_then(|id| self.0.iter().find(|p| p.id == id));
                match by_id {
                    Some(p) => Ok(p),
                    None => fail(format!(
                        "no project named \"{}\"; {}",
                        name.trim(),
                        self.names()
                    )),
                }
            }
            _ => fail("a project is given by its name or its id"),
        }
    }
}

/// The id of the project the `project` argument names, if the argument is there. In a tool with
/// a `create_project` switch (`creatable`), an unknown name becomes a new project when the
/// switch is on, and the error says so when it is off.
pub(crate) fn project_arg(
    ctx: &Ctx,
    db: &TimeDb,
    args: &Args,
    creatable: bool,
) -> Result<Option<i64>, ToolError> {
    let create = creatable && bool_arg(args, "create_project")?.unwrap_or(false);
    let Some(value) = arg(args, "project") else {
        return Ok(None);
    };
    let projects = Projects::load(db)?;
    match (projects.find(value), value) {
        (Ok(p), _) => Ok(Some(p.id)),
        (Err(_), Value::String(name)) if create => {
            Ok(Some(db.project_create(name, None, ctx.now)?.id))
        }
        (Err(e), Value::String(_)) if creatable => {
            fail(format!("{e}. Pass create_project: true to create it."))
        }
        (Err(e), _) => Err(e),
    }
}

// ---------------------------------------------------------------------------------------------
// Result shapes

/// The map of a `json!({..})` object.
pub(crate) fn obj(value: Value) -> Map<String, Value> {
    match value {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}

/// Add a time as `<key>_ts` and `<key>`.
pub(crate) fn put_time(out: &mut Map<String, Value>, key: &str, ts: i64) {
    out.insert(format!("{key}_ts"), json!(ts));
    out.insert(key.to_string(), json!(timefmt::local_rfc3339(ts)));
}

/// Add a duration as `<key>_ms` and `<key>`.
pub(crate) fn put_duration(out: &mut Map<String, Value>, key: &str, ms: i64) {
    out.insert(format!("{key}_ms"), json!(ms));
    out.insert(key.to_string(), json!(timefmt::duration_text(ms)));
}

/// The start of a result about a range: `from` and `to`.
pub(crate) fn range_json(range: Range) -> Map<String, Value> {
    let mut out = Map::new();
    put_time(&mut out, "from", range.from);
    put_time(&mut out, "to", range.to);
    out
}

/// An entry for a result. A running entry has no end and lasts until now.
pub(crate) fn entry_json(e: &Entry, projects: &Projects, now: i64) -> Value {
    let mut out = obj(json!({ "id": e.id }));
    put_time(&mut out, "start", e.start_ts);
    match e.end_ts {
        Some(end) => put_time(&mut out, "end", end),
        None => {
            out.insert("end_ts".into(), Value::Null);
            out.insert("end".into(), Value::Null);
        }
    }
    out.insert("running".into(), json!(e.end_ts.is_none()));
    put_duration(
        &mut out,
        "duration",
        e.end_ts.unwrap_or(now.max(e.start_ts)) - e.start_ts,
    );
    out.insert("project".into(), projects.name(e.project_id));
    out.insert("project_id".into(), json!(e.project_id));
    out.insert("description".into(), json!(e.description));
    out.insert("owner".into(), json!(e.owner));
    out.insert("created_by".into(), json!(e.created_by));
    out.insert("tags".into(), json!(e.tags));
    Value::Object(out)
}

#[cfg(test)]
mod tests {
    use super::testkit::{HOUR, Home};
    use super::*;
    use end_time::history::Origin;

    #[test]
    fn the_registry_lists_every_tool_once_with_a_schema() {
        let names: Vec<&str> = registry().iter().map(|t| t.name).collect();
        assert_eq!(
            names,
            [
                "status",
                "timer_start",
                "timer_stop",
                "entries_list",
                "entry_add",
                "entry_update",
                "entry_delete",
                "entry_continue",
                "tags_list",
                "projects_list",
                "project_create",
                "project_update",
                "rules_list",
                "rule_create",
                "rule_delete",
                "activity_summary",
                "activity_timeline",
                "report",
                "suggest_entries",
                "countdown_list",
                "countdown_add",
                "countdown_control",
                "countdown_remove",
                "focus",
                "focus_sessions",
                "focus_start",
                "focus_control",
                "focus_edit",
                "focus_goal",
                "focus_schedules",
                "schedule_create",
                "schedule_update",
                "schedule_delete",
                "schedule_skip",
                "block_lists",
                "block_list_create",
                "block_list_update",
                "block_list_delete",
                "todos",
                "todo_create",
                "todo_update",
                "todo_delete",
                "time_goals",
                "time_goal_create",
                "time_goal_update",
                "time_goal_delete",
                "day_review",
                "figures",
            ]
        );
        for t in registry() {
            let schema = (t.schema)();
            assert_eq!(schema["type"], "object", "{}", t.name);
            let props = schema["properties"].as_object().unwrap();
            for required in schema["required"].as_array().unwrap() {
                assert!(props.contains_key(required.as_str().unwrap()), "{}", t.name);
            }
            for (name, prop) in props {
                assert!(
                    prop["description"].as_str().is_some_and(|d| !d.is_empty()),
                    "{}.{name} has no description",
                    t.name
                );
            }
            assert!(t.description.contains("Example"), "{}", t.name);
        }
        let described = describe();
        assert_eq!(described["tools"].as_array().unwrap().len(), 48);
        assert!(described["tools"][0]["input_schema"]["properties"].is_object());
    }

    #[test]
    fn unknown_tools_and_arguments_are_refused_by_name() {
        let home = Home::new();
        let err = home.call("timer_begin", json!({})).unwrap_err();
        assert!(
            err.0.contains("timer_begin") && err.0.contains("timer_start"),
            "{err}"
        );
        let err = home
            .call("timer_start", json!({ "projekt": "x" }))
            .unwrap_err();
        assert!(
            err.0.contains("projekt") && err.0.contains("project"),
            "{err}"
        );
        let err = home.call("status", json!([1])).unwrap_err();
        assert!(err.0.contains("JSON object"), "{err}");
        // No arguments at all is fine.
        assert!(home.call("status", Value::Null).is_ok());
    }

    #[test]
    fn the_creator_is_the_explicit_name_then_the_client_then_agent() {
        let home = Home::new();
        let none = Args::new();
        let mut ctx = home.ctx();
        assert_eq!(created_by(&ctx, &none).unwrap(), "agent");
        ctx.client = Some("  claude-desktop ".into());
        assert_eq!(created_by(&ctx, &none).unwrap(), "claude-desktop");
        // The client's name is no identity for owner self.
        let err = owner_arg(&ctx, &obj(json!({ "owner": "self" })), None).unwrap_err();
        assert!(
            err.0.contains("--agent") && err.0.contains("ENDROLL_AGENT"),
            "{err}"
        );
        ctx.agent = Some("codex".into());
        assert_eq!(created_by(&ctx, &none).unwrap(), "codex");
        let named = obj(json!({ "agent": "reviewer", "owner": "self" }));
        assert_eq!(created_by(&ctx, &named).unwrap(), "reviewer");
        assert_eq!(owner_arg(&ctx, &named, None).unwrap(), "reviewer");
        // A client that calls itself "user" does not become the user.
        ctx.agent = None;
        ctx.client = Some("User".into());
        assert_eq!(created_by(&ctx, &none).unwrap(), "agent");
        assert!(
            owner_arg(
                &ctx,
                &obj(json!({ "owner": "self", "agent": "user" })),
                None
            )
            .is_err()
        );
    }

    #[test]
    fn projects_are_found_by_name_or_id_and_unknown_names_list_the_existing_ones() {
        let home = Home::new();
        let db = home.db();
        let p = db.project_create("Endroll", None, home.now).unwrap();
        db.project_create("Website", None, home.now).unwrap();
        let projects = Projects::load(&db).unwrap();
        assert_eq!(projects.find(&json!("endroll")).unwrap().id, p.id);
        assert_eq!(projects.find(&json!(p.id)).unwrap().id, p.id);
        assert_eq!(projects.find(&json!(p.id.to_string())).unwrap().id, p.id);
        let err = projects.find(&json!("Chronicel")).unwrap_err();
        assert!(
            err.0.contains("Chronicel") && err.0.contains("Endroll, Website"),
            "{err}"
        );
        assert!(projects.find(&json!(999)).is_err());
    }

    fn history(home: &Home) -> Vec<end_time::history::ChangeRow> {
        let mut rows = home
            .db()
            .journal()
            .unwrap()
            .list(Default::default())
            .unwrap();
        rows.reverse();
        rows
    }

    #[test]
    fn history_an_agents_writes_are_recorded_under_its_name() {
        let home = Home::new();
        let ctx = home.ctx_as("codex");
        let run = |tool: &str, args: Value| call(&ctx, tool, &args).unwrap();
        run(
            "timer_start",
            json!({ "project": "Site", "create_project": true, "owner": "self" }),
        );
        run("timer_stop", json!({ "owner": "self" }));
        run(
            "rule_create",
            json!({ "project": "Site", "pattern": "code" }),
        );
        let rows = history(&home);
        assert!(rows.iter().all(|r| matches!(r.origin, Origin::Agent(_))));
        let labels: Vec<&str> = rows.iter().map(|r| r.label.as_str()).collect();
        assert_eq!(
            labels,
            [
                "codex: Added project Site",
                "codex: Started timer",
                "codex: Stopped timer",
                "codex: Added rule for \"code\"",
            ]
        );
        assert_eq!(rows[0].request, rows[1].request, "made for the timer");
        assert_ne!(rows[1].request, rows[2].request);

        let rules = run("rules_list", json!({}));
        assert_eq!(rules["rules"][0]["source"], "agent");
        assert_eq!(rules["rules"][0]["from_ts"], Value::Null);
        assert_eq!(rules["rules"][0]["from"], Value::Null);
    }

    #[test]
    fn history_the_agent_argument_and_the_client_say_who() {
        let home = Home::new();
        let add = |args: Value| {
            home.call("entry_add", args).unwrap();
            history(&home).pop().unwrap()
        };
        let named = add(json!({ "owner": "user", "start": "09:00", "end": "10:00",
                                "agent": "reviewer" }));
        assert_eq!(named.label, "reviewer: Added entry");
        let unnamed = add(json!({ "owner": "user", "start": "11:00", "end": "12:00" }));
        assert_eq!(
            (unnamed.origin, unnamed.label.as_str()),
            (actor("agent").origin, "agent: Added entry")
        );

        // A name nobody may use does not stop reading.
        assert!(call(&home.ctx_as("user"), "projects_list", &Value::Null).is_ok());

        let mut ctx = home.ctx();
        ctx.client = Some("claude-desktop".into());
        call(&ctx, "project_create", &json!({ "name": "P" })).unwrap();
        assert_eq!(
            history(&home).pop().unwrap().label,
            "claude-desktop: Added project P"
        );
    }

    #[test]
    fn history_an_agents_delete_can_be_undone() {
        let home = Home::new();
        let id = home.entry(0, HOUR, "user", None);
        home.call("entry_delete", json!({ "id": id })).unwrap();
        let db = home.db();
        let row = history(&home).pop().unwrap();
        assert!(row.deleted);
        db.journal()
            .unwrap()
            .undo_change(row.id, Origin::User, &end_time::TimeApplier::new(&db))
            .unwrap();
        assert!(db.entry(id).unwrap().is_some());
    }

    #[test]
    fn the_last_items_are_kept_when_a_list_is_cut() {
        assert_eq!(keep_last(vec![1, 2, 3], 2), (vec![2, 3], true));
        assert_eq!(keep_last(vec![1, 2], 2), (vec![1, 2], false));
    }
}
