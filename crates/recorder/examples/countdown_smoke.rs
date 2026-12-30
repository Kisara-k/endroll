//! Smoke test of the countdowns of a running recorder. It starts nothing itself.
//!
//!     $env:ENDROLL_HOME = "<a temporary directory>"
//!     cargo run -p end-recorder -- --background      # in another terminal, same ENDROLL_HOME
//!     cargo run -p end-recorder --example countdown_smoke
//!
//! It talks to the recorder over the control pipe: adds a 3 second countdown that starts at
//! once, checks that it runs and is the one shown in the tray, polls the status until it has
//! finished (it must end within a second of its time), dismisses it and removes it again.
//! It prints `PASS` or `FAIL <reason>` and exits with 0 or 1. The finish notification and the
//! tray icon need eyes on the desktop; this checks what the pipe can show.

use std::time::{Duration, Instant};

use end_core::countdown::timer::TimerCommand;
use end_core::ipc::{
    self, CountdownAction, CountdownPhase, CountdownView, Request, Response, Status,
};

const DURATION_MS: u64 = 3_000;
const NAME: &str = "Smoke test";

fn call(request: Request) -> Result<Status, String> {
    match ipc::send(request) {
        Ok(Response::Ok { status }) => Ok(status),
        Ok(Response::Error { message }) => Err(format!("the recorder answered: {message}")),
        Ok(_) => Err("the recorder gave an unexpected answer".into()),
        Err(e) if ipc::is_not_running(&e) => Err("no recorder is running".into()),
        Err(e) => Err(format!("the pipe failed: {e}")),
    }
}

fn countdown(action: CountdownAction) -> Result<Status, String> {
    call(Request::Countdown { action })
}

fn mine(status: &Status, id: u64) -> Result<CountdownView, String> {
    status
        .countdowns
        .iter()
        .find(|c| c.id == id)
        .cloned()
        .ok_or_else(|| format!("countdown {id} is missing from the status"))
}

fn run() -> Result<(), String> {
    let before = call(Request::Status)?;
    println!(
        "recorder pid {} with {} countdown(s)",
        before.pid,
        before.countdowns.len()
    );

    let added = countdown(CountdownAction::Add {
        name: NAME.into(),
        duration_ms: DURATION_MS,
        start: true,
    })?;
    let started = Instant::now();
    let id = added
        .countdowns
        .iter()
        .map(|c| c.id)
        .max()
        .ok_or("the list is empty after an Add")?;
    let view = mine(&added, id)?;
    if view.name != NAME || view.phase != CountdownPhase::Running || !view.shown {
        return Err(format!(
            "the new countdown is not running and shown: {view:?}"
        ));
    }
    println!("added {id}: {:?}, ends at {:?}", view.phase, view.ends_ts);

    // Pausing and resuming must keep the end consistent.
    let paused = countdown(CountdownAction::Command {
        id,
        command: TimerCommand::Pause,
    })?;
    if mine(&paused, id)?.phase != CountdownPhase::Paused {
        return Err("pause did not pause".into());
    }
    let resumed = countdown(CountdownAction::Command {
        id,
        command: TimerCommand::Resume,
    })?;
    if mine(&resumed, id)?.phase != CountdownPhase::Running {
        return Err("resume did not resume".into());
    }
    let paused_for = started.elapsed();

    // An unknown id is an error with a sentence.
    match countdown(CountdownAction::Remove { id: u64::MAX }) {
        Err(message) if message.contains("no countdown") || message.contains("There is no") => {}
        other => return Err(format!("an unknown id should be an error, got {other:?}")),
    }

    let deadline = Instant::now() + Duration::from_secs(15);
    let finished = loop {
        let status = call(Request::Status)?;
        let view = mine(&status, id)?;
        if view.phase == CountdownPhase::Finished {
            break (status, view);
        }
        if Instant::now() > deadline {
            return Err(format!("it did not finish in time: {view:?}"));
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    let seen_after = started.elapsed();
    println!(
        "finished, seen {} ms after the start",
        seen_after.as_millis()
    );
    let (status, view) = finished;
    // Finished within a second of the full time (the pause above lasted a moment).
    let expected = Duration::from_millis(DURATION_MS) + paused_for.min(Duration::from_secs(1));
    if seen_after < Duration::from_millis(DURATION_MS - 100)
        || seen_after > expected + Duration::from_secs(1)
    {
        return Err(format!(
            "it finished at {} ms, expected about {} ms",
            seen_after.as_millis(),
            DURATION_MS
        ));
    }
    if view.remaining_ms != 0 || !view.shown {
        return Err(format!(
            "a finished countdown stays shown at zero: {view:?}"
        ));
    }
    if status.now_ts <= 0 {
        return Err("the status has no time".into());
    }

    // Dismiss, then remove: the list is as it was.
    let stopped = countdown(CountdownAction::Command {
        id,
        command: TimerCommand::Stop,
    })?;
    if mine(&stopped, id)?.phase != CountdownPhase::Idle {
        return Err("dismissing did not make it idle".into());
    }
    let removed = countdown(CountdownAction::Remove { id })?;
    if removed.countdowns.iter().any(|c| c.id == id) {
        return Err("remove did not remove".into());
    }
    if removed.countdowns.len() != before.countdowns.len() {
        return Err("the list is not as it was".into());
    }
    Ok(())
}

fn main() {
    match run() {
        Ok(()) => println!("PASS"),
        Err(reason) => {
            println!("FAIL {reason}");
            std::process::exit(1);
        }
    }
}
