//! Countdown tools. The recorder owns the countdowns, so these tools talk to it over the control
//! pipe and fail with a plain sentence when it is not running.

use end_core::ipc::{self, CountdownAction, CountdownPhase, CountdownView, Request};
use end_countdown::timer::TimerCommand;
use serde_json::{Value, json};

use super::{
    Args, Ctx, Recorder, Tool, ToolError, ToolResult, arg, boolean, fail, int_arg, obj,
    put_duration, put_time, schema, str_arg, text,
};

/// Said when nothing listens on the control pipe.
pub(crate) const NOT_RUNNING: &str = "The Endroll recorder is not running; countdowns need it.";

/// Said when the recorder does not know the countdown requests.
pub(crate) const RECORDER_OLDER: &str = "The Endroll recorder is older than this program and does not know countdowns; restart Endroll after updating it.";

/// The longest countdown a tool creates, in milliseconds: one year.
const MAX_MS: f64 = 365.0 * 86_400_000.0;

fn phase_text(phase: CountdownPhase) -> &'static str {
    match phase {
        CountdownPhase::Idle => "idle",
        CountdownPhase::Running => "running",
        CountdownPhase::Paused => "paused",
        CountdownPhase::Finished => "finished",
    }
}

/// A countdown for a result: durations as milliseconds and readable text, the end as local
/// RFC 3339 (`ends_at`, with `ends_at_ts`), null when it is not running.
pub(crate) fn countdown_json(c: &CountdownView) -> Value {
    let mut out = obj(json!({
        "id": c.id,
        "name": c.name,
        "phase": phase_text(c.phase),
        "repeat": c.repeat,
        "overtime": c.overtime,
        "shown_in_tray": c.shown,
    }));
    put_duration(
        &mut out,
        "duration",
        i64::try_from(c.duration_ms).unwrap_or(i64::MAX),
    );
    put_duration(&mut out, "remaining", c.remaining_ms.max(0));
    if c.remaining_ms < 0 {
        put_duration(&mut out, "over_by", -c.remaining_ms);
    }
    match c.ends_ts {
        Some(ts) => put_time(&mut out, "ends_at", ts),
        None => {
            out.insert("ends_at_ts".into(), Value::Null);
            out.insert("ends_at".into(), Value::Null);
        }
    }
    Value::Object(out)
}

/// Ask the recorder; its status on success, a sentence for the agent otherwise.
fn ask(ctx: &Ctx, request: Request) -> Result<ipc::Status, ToolError> {
    match ctx.ask_recorder(request) {
        Recorder::Up(status) => Ok(*status),
        Recorder::Down => fail(NOT_RUNNING),
        Recorder::Refused(message) if message == "unknown request" => fail(RECORDER_OLDER),
        Recorder::Refused(message) => fail(message),
        Recorder::Failed(message) => fail(message),
    }
}

/// Add or remove a countdown and record it in the history under the agent's name. `before` is
/// the countdown a removal names.
fn change(
    ctx: &Ctx,
    action: &CountdownAction,
    before: Option<&CountdownView>,
) -> Result<Vec<CountdownView>, ToolError> {
    ctx.db()?.countdown_change(action, before, |action| {
        let request = Request::Countdown {
            action: action.clone(),
        };
        Ok(ask(ctx, request)?.countdowns)
    })
}

fn names(list: &[CountdownView]) -> String {
    if list.is_empty() {
        "there are no countdowns yet".to_string()
    } else {
        let names: Vec<String> = list
            .iter()
            .map(|c| format!("{} (id {})", c.name, c.id))
            .collect();
        format!("existing countdowns: {}", names.join(", "))
    }
}

/// Which countdown an `id` or `name` argument asks for.
enum Target {
    Id(i64),
    Name(String),
}

/// Exactly one of `id` and `name`; checked before the recorder is asked.
fn target_arg(args: &Args) -> Result<Target, ToolError> {
    match (int_arg(args, "id")?, str_arg(args, "name")?) {
        (Some(_), Some(_)) => fail("give the countdown by \"id\" or by \"name\", not both"),
        (None, None) => {
            fail("give the countdown by \"id\" or by \"name\"; countdown_list shows them")
        }
        (Some(id), None) => Ok(Target::Id(id)),
        (None, Some(name)) => Ok(Target::Name(name.trim().to_string())),
    }
}

/// The countdown of the list that `target` names.
fn find<'a>(list: &'a [CountdownView], target: &Target) -> Result<&'a CountdownView, ToolError> {
    match target {
        Target::Id(id) => match list.iter().find(|c| i64::try_from(c.id) == Ok(*id)) {
            Some(c) => Ok(c),
            None => fail(format!("no countdown with id {id}; {}", names(list))),
        },
        Target::Name(name) => {
            let wanted = name.to_lowercase();
            let mut found = list.iter().filter(|c| c.name.to_lowercase() == wanted);
            match (found.next(), found.next()) {
                (Some(c), None) => Ok(c),
                (Some(_), Some(_)) => fail(format!(
                    "several countdowns are named \"{name}\"; use the \"id\". {}",
                    names(list)
                )),
                _ => fail(format!("no countdown named \"{name}\"; {}", names(list))),
            }
        }
    }
}

/// A positive number of milliseconds from `minutes` or `seconds` (exactly one of them).
fn duration_ms(args: &Args, required: bool) -> Result<Option<u64>, ToolError> {
    let number = |key: &str| -> Result<Option<f64>, ToolError> {
        match arg(args, key) {
            None => Ok(None),
            Some(Value::Number(n)) => Ok(n.as_f64()),
            Some(Value::String(s)) => match s.trim().parse::<f64>() {
                Ok(n) => Ok(Some(n)),
                Err(_) => fail(format!("\"{key}\" must be a number")),
            },
            Some(_) => fail(format!("\"{key}\" must be a number")),
        }
    };
    let (minutes, seconds) = (number("minutes")?, number("seconds")?);
    let ms = match (minutes, seconds) {
        (Some(_), Some(_)) => return fail("give \"minutes\" or \"seconds\", not both"),
        (Some(m), None) => m * 60_000.0,
        (None, Some(s)) => s * 1000.0,
        (None, None) if required => return fail("give the length as \"minutes\" or \"seconds\""),
        (None, None) => return Ok(None),
    };
    if !ms.is_finite() || ms < 1.0 {
        return fail("the length must be a positive number");
    }
    if ms > MAX_MS {
        return fail("the length can be at most one year");
    }
    Ok(Some(ms.round() as u64))
}

// ---------------------------------------------------------------------------------------------

pub(super) const COUNTDOWN_LIST: Tool = Tool {
    name: "countdown_list",
    description: "List the user's countdown timers (a kitchen-timer style countdown shown in the tray, not a time entry) with name, length, phase (idle, running, paused, finished), time remaining and when a running one ends. Countdowns belong to the Endroll recorder, so this fails with a plain message when the recorder is not running. Example: {}",
    read_only: true,
    schema: || schema(vec![], &[]),
    run: countdown_list,
};

fn countdown_list(ctx: &Ctx, _args: &Args) -> ToolResult {
    let status = ask(ctx, Request::Status)?;
    let list: Vec<Value> = status.countdowns.iter().map(countdown_json).collect();
    Ok(json!({ "count": list.len(), "countdowns": list }))
}

pub(super) const COUNTDOWN_ADD: Tool = Tool {
    name: "countdown_add",
    description: "Create a countdown timer for the user, optionally starting it at once. Give the length as minutes (fractions are fine) or as seconds, and a name (at most 40 characters). Create countdowns only when the user asks for one (\"remind me in ten minutes\"). It needs the Endroll recorder to be running. Example: {\"name\": \"Tea\", \"minutes\": 3, \"start\": true}",
    read_only: false,
    schema: || {
        schema(
            vec![
                (
                    "name",
                    text("Name of the countdown, at most 40 characters."),
                ),
                (
                    "minutes",
                    json!({ "type": "number", "description": "Length in minutes; use this or seconds." }),
                ),
                (
                    "seconds",
                    json!({ "type": "number", "description": "Length in seconds; use this or minutes." }),
                ),
                ("start", boolean("Start it right away. Default false.")),
            ],
            &["name"],
        )
    },
    run: countdown_add,
};

fn countdown_add(ctx: &Ctx, args: &Args) -> ToolResult {
    let name = super::req_str(args, "name")?.trim().to_string();
    if name.is_empty() {
        return fail("\"name\" must not be empty");
    }
    let duration_ms = duration_ms(args, true)?.unwrap_or(0);
    let start = super::bool_arg(args, "start")?.unwrap_or(false);
    let list = change(
        ctx,
        &CountdownAction::Add {
            name,
            duration_ms,
            start,
        },
        None,
    )?;
    // The new countdown has the highest id.
    let Some(added) = list.iter().max_by_key(|c| c.id) else {
        return fail("the recorder did not report the new countdown");
    };
    Ok(json!({
        "countdown": countdown_json(added),
        "count": list.len(),
    }))
}

pub(super) const COUNTDOWN_CONTROL: Tool = Tool {
    name: "countdown_control",
    description: "Control one countdown, given by id or by name (see countdown_list). Commands: start (idle: start; paused: resume; finished: start again), pause, resume, reset (back to the full length, keeps running or paused), restart (start again from the full length), stop (back to idle), add_time (needs minutes: add that much time, also snoozes a finished countdown). A command that changes nothing, such as pausing an idle countdown, is not an error. Control countdowns only when the user asks. It needs the Endroll recorder to be running. Example: {\"name\": \"Tea\", \"command\": \"add_time\", \"minutes\": 2}",
    read_only: false,
    schema: || {
        schema(
            vec![
                (
                    "id",
                    json!({ "type": "integer", "description": "Id of the countdown; use this or name." }),
                ),
                (
                    "name",
                    text("Name of the countdown (case does not matter); use this or id."),
                ),
                (
                    "command",
                    json!({
                        "type": "string",
                        "enum": ["start", "pause", "resume", "reset", "restart", "stop", "add_time"],
                        "description": "What to do.",
                    }),
                ),
                (
                    "minutes",
                    json!({ "type": "number", "description": "Minutes to add; only for add_time." }),
                ),
            ],
            &["command"],
        )
    },
    run: countdown_control,
};

fn command_arg(args: &Args) -> Result<TimerCommand, ToolError> {
    let command = super::req_str(args, "command")?.trim().to_lowercase();
    let has_minutes = arg(args, "minutes").is_some();
    if has_minutes && command != "add_time" {
        return fail("\"minutes\" goes only with the command add_time");
    }
    Ok(match command.as_str() {
        "start" => TimerCommand::Start,
        "pause" => TimerCommand::Pause,
        "resume" => TimerCommand::Resume,
        "reset" => TimerCommand::Reset,
        "restart" => TimerCommand::Restart,
        "stop" => TimerCommand::Stop,
        "add_time" => match duration_ms(args, false)? {
            Some(ms) if arg(args, "minutes").is_some() => TimerCommand::AddTime(ms),
            _ => return fail("add_time needs \"minutes\""),
        },
        other => {
            return fail(format!(
                "unknown command \"{other}\"; the commands are: start, pause, resume, reset, restart, stop, add_time"
            ));
        }
    })
}

fn countdown_control(ctx: &Ctx, args: &Args) -> ToolResult {
    let command = command_arg(args)?;
    let target = target_arg(args)?;
    let list = ask(ctx, Request::Status)?.countdowns;
    let id = find(&list, &target)?.id;
    let status = ask(
        ctx,
        Request::Countdown {
            action: CountdownAction::Command { id, command },
        },
    )?;
    match status.countdowns.iter().find(|c| c.id == id) {
        Some(c) => Ok(json!({ "countdown": countdown_json(c) })),
        None => fail("the countdown is gone; it was removed in the meantime"),
    }
}

pub(super) const COUNTDOWN_REMOVE: Tool = Tool {
    name: "countdown_remove",
    description: "Delete one countdown, given by id or by name (see countdown_list). The user can undo it in Endroll's history. Delete countdowns only when the user asks. It needs the Endroll recorder to be running. Example: {\"name\": \"Tea\"}",
    read_only: false,
    schema: || {
        schema(
            vec![
                (
                    "id",
                    json!({ "type": "integer", "description": "Id of the countdown; use this or name." }),
                ),
                (
                    "name",
                    text("Name of the countdown (case does not matter); use this or id."),
                ),
            ],
            &[],
        )
    },
    run: countdown_remove,
};

fn countdown_remove(ctx: &Ctx, args: &Args) -> ToolResult {
    let target = target_arg(args)?;
    let list = ask(ctx, Request::Status)?.countdowns;
    let target = find(&list, &target)?.clone();
    let list = change(
        ctx,
        &CountdownAction::Remove { id: target.id },
        Some(&target),
    )?;
    Ok(json!({
        "removed": countdown_json(&target),
        "count": list.len(),
    }))
}

#[cfg(test)]
mod tests {
    use super::super::testkit::{FakeRecorder, Home, MIN, status_with, view};
    use super::*;
    use end_core::ipc::Response;

    fn tea() -> CountdownView {
        view(1, "Tea", 3 * 60_000, CountdownPhase::Idle, 3 * 60_000, None)
    }

    /// A call whose recorder is `fake`.
    fn call(home: &Home, fake: &FakeRecorder, tool: &str, args: Value) -> ToolResult {
        let ctx = Ctx {
            pipe: fake.pipe.clone(),
            ..home.ctx()
        };
        super::super::call(&ctx, tool, &args)
    }

    #[test]
    fn without_a_recorder_every_countdown_tool_says_so_plainly() {
        let home = Home::new();
        for (tool, args) in [
            ("countdown_list", json!({})),
            ("countdown_add", json!({ "name": "Tea", "minutes": 3 })),
            ("countdown_control", json!({ "id": 1, "command": "start" })),
            ("countdown_remove", json!({ "id": 1 })),
        ] {
            let err = home.call(tool, args).unwrap_err();
            assert_eq!(
                err.0, "The Endroll recorder is not running; countdowns need it.",
                "{tool}"
            );
        }
        // Bad arguments are still reported first, with no pipe involved.
        let err = home
            .call("countdown_add", json!({ "name": "Tea" }))
            .unwrap_err();
        assert!(err.0.contains("minutes"), "{err}");
    }

    #[test]
    fn the_list_shows_durations_twice_and_the_end_as_local_time() {
        let home = Home::new();
        let ends = home.now + 90_000;
        let running = view(
            2,
            "Focus",
            25 * 60_000,
            CountdownPhase::Running,
            90_000,
            Some(ends),
        );
        let mut over = view(
            3,
            "Pasta",
            10 * 60_000,
            CountdownPhase::Finished,
            -30_000,
            Some(home.now - 30_000),
        );
        over.overtime = true;
        let list = vec![tea(), running, over];
        let fake = FakeRecorder::start(1, move |_| status_with(list.clone(), None));
        let out = call(&home, &fake, "countdown_list", json!({})).unwrap();
        let asked = fake.finish();
        assert_eq!(asked, vec![Request::Status]);
        assert_eq!(out["count"], 3);
        let tea = &out["countdowns"][0];
        assert_eq!(tea["name"], "Tea");
        assert_eq!(tea["phase"], "idle");
        assert_eq!(tea["duration_ms"], 3 * MIN);
        assert_eq!(tea["duration"], "3 min");
        assert_eq!(tea["ends_at"], Value::Null);
        let focus = &out["countdowns"][1];
        assert_eq!(focus["phase"], "running");
        assert_eq!(focus["remaining_ms"], 90_000);
        assert_eq!(focus["remaining"], "1 min");
        assert_eq!(focus["ends_at_ts"], ends);
        assert!(
            focus["ends_at"]
                .as_str()
                .unwrap()
                .starts_with("2026-06-17T12:01:30")
        );
        let pasta = &out["countdowns"][2];
        assert_eq!(pasta["phase"], "finished");
        assert_eq!(pasta["overtime"], true);
        assert_eq!(pasta["remaining_ms"], 0);
        assert_eq!(pasta["over_by_ms"], 30_000);
        // Nothing else of the recorder leaks.
        assert!(!out.to_string().contains("Secret"));
    }

    #[test]
    fn a_countdown_is_added_from_minutes_or_seconds_and_found_by_its_id() {
        let home = Home::new();
        let fake = FakeRecorder::start(2, |request| match request {
            Request::Countdown {
                action:
                    CountdownAction::Add {
                        name,
                        duration_ms,
                        start,
                    },
            } => status_with(
                vec![
                    view(1, "Old", 1000, CountdownPhase::Idle, 1000, None),
                    view(
                        7,
                        name,
                        *duration_ms,
                        if *start {
                            CountdownPhase::Running
                        } else {
                            CountdownPhase::Idle
                        },
                        *duration_ms as i64,
                        None,
                    ),
                ],
                None,
            ),
            other => panic!("unexpected {other:?}"),
        });
        let first = call(
            &home,
            &fake,
            "countdown_add",
            json!({ "name": " Tea ", "minutes": 1.5, "start": true }),
        )
        .unwrap();
        let second = call(
            &home,
            &fake,
            "countdown_add",
            json!({ "name": "Quick", "seconds": 45 }),
        )
        .unwrap();
        let asked = fake.finish();
        assert_eq!(
            asked,
            vec![
                Request::Countdown {
                    action: CountdownAction::Add {
                        name: "Tea".into(),
                        duration_ms: 90_000,
                        start: true
                    },
                },
                Request::Countdown {
                    action: CountdownAction::Add {
                        name: "Quick".into(),
                        duration_ms: 45_000,
                        start: false
                    },
                },
            ]
        );
        assert_eq!(first["countdown"]["id"], 7);
        assert_eq!(first["countdown"]["phase"], "running");
        assert_eq!(first["countdown"]["duration_ms"], 90_000);
        assert_eq!(second["countdown"]["duration"], "45 s");
        assert_eq!(second["count"], 2);
    }

    #[test]
    fn bad_lengths_and_names_are_refused_before_the_recorder_is_asked() {
        let home = Home::new();
        for args in [
            json!({ "name": "x" }),
            json!({ "name": "x", "minutes": 0 }),
            json!({ "name": "x", "minutes": -2 }),
            json!({ "name": "x", "minutes": 1, "seconds": 5 }),
            json!({ "name": "x", "minutes": "soon" }),
            json!({ "name": "x", "minutes": 600000 }),
            json!({ "name": "  ", "minutes": 1 }),
        ] {
            let err = home.call("countdown_add", args.clone()).unwrap_err();
            assert!(!err.0.contains("recorder is not running"), "{args}: {err}");
        }
    }

    #[test]
    fn a_countdown_is_controlled_by_name_and_the_command_reaches_the_recorder() {
        let home = Home::new();
        let fake = FakeRecorder::start(4, |request| match request {
            Request::Status => status_with(
                vec![
                    tea(),
                    view(4, "Focus", 60_000, CountdownPhase::Running, 50_000, Some(1)),
                ],
                None,
            ),
            Request::Countdown {
                action: CountdownAction::Command { id, command },
            } => {
                let phase = match command {
                    TimerCommand::Pause => CountdownPhase::Paused,
                    _ => CountdownPhase::Running,
                };
                status_with(
                    vec![view(*id, "Tea", 180_000, phase, 100_000, Some(5))],
                    None,
                )
            }
            other => panic!("unexpected {other:?}"),
        });
        let paused = call(
            &home,
            &fake,
            "countdown_control",
            json!({ "name": " tea ", "command": "pause" }),
        )
        .unwrap();
        assert_eq!(paused["countdown"]["phase"], "paused");
        let added = call(
            &home,
            &fake,
            "countdown_control",
            json!({ "id": 1, "command": "add_time", "minutes": 2 }),
        )
        .unwrap();
        assert_eq!(added["countdown"]["phase"], "running");
        let asked = fake.finish();
        assert_eq!(asked.len(), 4);
        assert_eq!(
            asked[1],
            Request::Countdown {
                action: CountdownAction::Command {
                    id: 1,
                    command: TimerCommand::Pause
                },
            }
        );
        assert_eq!(
            asked[3],
            Request::Countdown {
                action: CountdownAction::Command {
                    id: 1,
                    command: TimerCommand::AddTime(120_000)
                },
            }
        );
    }

    #[test]
    fn unknown_countdowns_and_commands_are_errors_that_name_the_choices() {
        let home = Home::new();
        let fake = FakeRecorder::start(3, |_| {
            status_with(
                vec![
                    tea(),
                    view(2, "Tea", 1000, CountdownPhase::Idle, 1000, None),
                    view(3, "Focus", 1000, CountdownPhase::Idle, 1000, None),
                ],
                None,
            )
        });
        let err = call(
            &home,
            &fake,
            "countdown_control",
            json!({ "name": "Nap", "command": "start" }),
        )
        .unwrap_err();
        assert!(
            err.0.contains("no countdown named \"Nap\"") && err.0.contains("Focus (id 3)"),
            "{err}"
        );
        let err = call(
            &home,
            &fake,
            "countdown_control",
            json!({ "id": 99, "command": "start" }),
        )
        .unwrap_err();
        assert!(err.0.contains("no countdown with id 99"), "{err}");
        let err = call(
            &home,
            &fake,
            "countdown_control",
            json!({ "name": "tea", "command": "start" }),
        )
        .unwrap_err();
        assert!(
            err.0.contains("several countdowns") && err.0.contains("id"),
            "{err}"
        );
        fake.finish();

        // Argument mistakes need no recorder at all.
        for args in [
            json!({ "id": 1, "command": "explode" }),
            json!({ "id": 1, "command": "add_time" }),
            json!({ "id": 1, "command": "start", "minutes": 1 }),
            json!({ "id": 1, "name": "Tea", "command": "start" }),
        ] {
            let err = home.call("countdown_control", args.clone()).unwrap_err();
            assert!(!err.0.contains("not running"), "{args}: {err}");
        }
        let err = home.call("countdown_remove", json!({})).unwrap_err();
        assert!(err.0.contains("\"id\" or by \"name\""), "{err}");
    }

    #[test]
    fn a_countdown_is_removed_and_described_one_last_time() {
        let home = Home::new();
        let fake = FakeRecorder::start(2, |request| match request {
            Request::Status => status_with(vec![tea()], None),
            _ => status_with(vec![], None),
        });
        let out = call(&home, &fake, "countdown_remove", json!({ "name": "Tea" })).unwrap();
        let asked = fake.finish();
        assert_eq!(out["removed"]["name"], "Tea");
        assert_eq!(out["count"], 0);
        assert_eq!(
            asked[1],
            Request::Countdown {
                action: CountdownAction::Remove { id: 1 }
            }
        );
    }

    #[test]
    fn an_older_recorder_and_a_recorder_error_are_told_apart() {
        let home = Home::new();
        let fake = FakeRecorder::start(1, |_| Response::Error {
            message: "unknown request".into(),
        });
        let err = call(&home, &fake, "countdown_list", json!({})).unwrap_err();
        fake.finish();
        assert_eq!(err.0, RECORDER_OLDER);
        assert!(err.0.contains("older"));

        let fake = FakeRecorder::start(1, |_| Response::Error {
            message: "No countdown with id 5.".into(),
        });
        let err = call(&home, &fake, "countdown_list", json!({})).unwrap_err();
        fake.finish();
        assert_eq!(err.0, "No countdown with id 5.");
    }

    #[test]
    fn status_lists_the_countdowns_and_the_pending_absence_or_null_without_a_recorder() {
        let home = Home::new();
        let down = home.call("status", json!({})).unwrap();
        assert_eq!(down["recorder"]["running"], false);
        assert_eq!(down["countdowns"], Value::Null);
        assert_eq!(down["away"], Value::Null);

        let away = end_core::ipc::Away {
            entry_id: 9,
            from_ts: home.now - 30 * MIN,
            to_ts: home.now - 10 * MIN,
        };
        let fake = FakeRecorder::start(1, move |_| status_with(vec![tea()], Some(away)));
        let up = call(&home, &fake, "status", json!({})).unwrap();
        fake.finish();
        assert_eq!(up["recorder"]["running"], true);
        assert_eq!(up["countdowns"][0]["name"], "Tea");
        assert_eq!(up["away"]["entry_id"], 9);
        assert_eq!(up["away"]["away_ms"], 20 * MIN);
        assert!(
            up["away"]["from"]
                .as_str()
                .unwrap()
                .starts_with("2026-06-17T11:30:00")
        );
        assert!(!up.to_string().contains("Secret"));

        let fake = FakeRecorder::start(1, |_| status_with(vec![], None));
        let none = call(&home, &fake, "status", json!({})).unwrap();
        fake.finish();
        assert_eq!(none["countdowns"], json!([]));
        assert_eq!(none["away"], Value::Null);
    }

    #[test]
    fn countdown_adding_and_removing_are_recorded_under_the_agents_name() {
        let home = Home::new();
        let fake = FakeRecorder::start(4, |_| status_with(vec![tea()], None));
        let add = json!({ "name": "Tea", "minutes": 3 });
        call(&home, &fake, "countdown_add", add).unwrap();
        call(&home, &fake, "countdown_remove", json!({ "id": 1 })).unwrap();
        // Controlling one is not recorded.
        let start = json!({ "id": 1, "command": "start" });
        let _ = call(&home, &fake, "countdown_control", start);
        fake.finish();

        let db = home.db();
        let mut rows = db.journal().unwrap().list(Default::default()).unwrap();
        rows.reverse();
        let labels: Vec<&str> = rows.iter().map(|r| r.label.as_str()).collect();
        assert_eq!(
            labels,
            [
                "agent: Added the countdown Tea",
                "agent: Removed the countdown Tea"
            ]
        );
        assert!(rows.iter().all(|r| r.target.kind == "countdown"));
        assert!(rows[1].deleted);
    }

    #[test]
    fn countdown_a_refused_removal_leaves_nothing_in_the_history() {
        let home = Home::new();
        let fake = FakeRecorder::start(2, |request| match request {
            Request::Status => status_with(vec![tea()], None),
            _ => Response::Error {
                message: "no".into(),
            },
        });
        assert!(call(&home, &fake, "countdown_remove", json!({ "id": 1 })).is_err());
        fake.finish();
        let db = home.db();
        assert!(
            db.journal()
                .unwrap()
                .list(Default::default())
                .unwrap()
                .is_empty()
        );
    }
}
