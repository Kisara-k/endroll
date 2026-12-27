//! The user's time-entry timer as the tray controls it: start, stop, continue a recent entry,
//! and discard time away. The time record is opened only for the moment of a menu, a shortcut
//! or an answer to the away prompt; nothing here runs on a schedule.

use std::path::Path;

use end_core::ipc::Away;
use end_core::paths;
use end_time::history::Origin;
use end_time::{Actor, Entry, NewTimer, Project, TimeDb, USER};

/// Entries started from the tray or its shortcut carry this creator.
pub const CREATED_BY: &str = "tray";
/// How many recent entries the tray offers to continue.
pub const RECENT_LIMIT: usize = 6;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Running {
    pub label: String,
    pub start_ts: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recent {
    pub id: i64,
    pub label: String,
}

/// What the tray menu shows about the timer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TimerInfo {
    pub running: Option<Running>,
    pub recent: Vec<Recent>,
}

pub fn open() -> Result<TimeDb, String> {
    open_at(&paths::time_db_path())
}

/// The time record at `path`; its changes are recorded as the user's, made from the tray.
pub fn open_at(path: &Path) -> Result<TimeDb, String> {
    let db = TimeDb::open(path).map_err(|e| format!("The time record could not be opened: {e}"))?;
    db.set_actor(Actor::new(Origin::User, "tray"));
    Ok(db)
}

/// "Project: description", either part alone, or "No description".
pub fn label(entry: &Entry, projects: &[Project]) -> String {
    let project = entry
        .project_id
        .and_then(|id| projects.iter().find(|p| p.id == id))
        .map(|p| p.name.as_str());
    let description = entry.description.trim();
    match (project, description.is_empty()) {
        (Some(p), false) => format!("{p}: {description}"),
        (Some(p), true) => p.to_string(),
        (None, false) => description.to_string(),
        (None, true) => "No description".to_string(),
    }
}

fn user_running(db: &TimeDb) -> end_time::Result<Option<Entry>> {
    Ok(db.running()?.into_iter().find(|e| e.owner == USER))
}

pub fn info(db: &TimeDb) -> end_time::Result<TimerInfo> {
    let projects = db.projects(true)?;
    let running = user_running(db)?.map(|e| Running {
        label: label(&e, &projects),
        start_ts: e.start_ts,
    });
    let recent = db
        .recent_distinct(USER, RECENT_LIMIT)?
        .iter()
        .map(|e| Recent {
            id: e.id,
            label: label(e, &projects),
        })
        .collect();
    Ok(TimerInfo { running, recent })
}

/// Stop the user's timer when one runs; otherwise continue the most recent entry, or start an
/// empty one when there is none. Returns a sentence for the notification.
pub fn toggle(db: &TimeDb, now: i64) -> end_time::Result<String> {
    if user_running(db)?.is_some() {
        return stop(db, now);
    }
    match db.recent_distinct(USER, 1)?.first() {
        Some(last) => continue_entry(db, last.id, now),
        None => start_empty(db, now),
    }
}

pub fn stop(db: &TimeDb, now: i64) -> end_time::Result<String> {
    let projects = db.projects(true)?;
    Ok(match db.timer_stop(USER, now)? {
        Some(e) => format!(
            "Stopped: {} ({}).",
            label(&e, &projects),
            minutes_text(e.end_ts.unwrap_or(now) - e.start_ts)
        ),
        None => "No timer was running.".to_string(),
    })
}

pub fn start_empty(db: &TimeDb, now: i64) -> end_time::Result<String> {
    db.timer_start(
        &NewTimer {
            owner: USER.to_string(),
            created_by: CREATED_BY.to_string(),
            ..NewTimer::default()
        },
        now,
    )?;
    Ok("Timer started.".to_string())
}

pub fn continue_entry(db: &TimeDb, id: i64, now: i64) -> end_time::Result<String> {
    let entry = db.entry_continue(id, CREATED_BY, now)?;
    Ok(format!(
        "Timer started: {}.",
        label(&entry, &db.projects(true)?)
    ))
}

/// End the running entry at the last input before the absence and start a like one at the
/// return. The entry of a focus session that ended meanwhile is only cut. Refused when another
/// entry the absence belongs to is no longer the running one.
pub fn discard_away(db: &TimeDb, away: &Away, creator: &str, now: i64) -> Result<(), String> {
    let running = user_running(db).map_err(|e| e.to_string())?;
    let cut = if running.is_some_and(|e| e.id == away.entry_id) {
        db.cut_running(USER, away.from_ts, away.to_ts, creator, now)
            .map(|cut| cut.is_some())
    } else {
        let entry = db.entry(away.entry_id).map_err(|e| e.to_string())?;
        if entry.is_none_or(|e| e.session_id.is_none()) {
            return Err("The timer that ran during that time away is no longer running.".into());
        }
        db.cut_ended(away.entry_id, away.from_ts, away.to_ts, now)
            .map(|cut| cut.is_some())
    };
    match cut {
        Ok(true) => Ok(()),
        Ok(false) => Err("There was no time to discard.".into()),
        Err(e) => Err(e.to_string()),
    }
}

/// "12 min", "1 h 05 min".
pub fn minutes_text(ms: i64) -> String {
    let minutes = (ms.max(0) + 30_000) / 60_000;
    if minutes < 60 {
        format!("{minutes} min")
    } else {
        format!("{} h {:02} min", minutes / 60, minutes % 60)
    }
}

/// Elapsed time of a running timer for the menu: "0:42" (hours and minutes).
pub fn elapsed_text(ms: i64) -> String {
    let minutes = ms.max(0) / 60_000;
    format!("{}:{:02}", minutes / 60, minutes % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> (tempfile::TempDir, TimeDb) {
        let dir = tempfile::tempdir().unwrap();
        let db = TimeDb::open(&dir.path().join("time.db")).unwrap();
        (dir, db)
    }

    fn start(db: &TimeDb, project: Option<i64>, description: &str, now: i64) -> Entry {
        db.timer_start(
            &NewTimer {
                project_id: project,
                description: description.into(),
                owner: USER.into(),
                created_by: "viewer".into(),
                ..NewTimer::default()
            },
            now,
        )
        .unwrap()
    }

    #[test]
    fn timer_toggle_starts_empty_then_stops_then_continues_the_last_entry() {
        let (_dir, db) = db();
        assert_eq!(info(&db).unwrap(), TimerInfo::default());
        assert_eq!(toggle(&db, 1_000).unwrap(), "Timer started.");
        assert!(info(&db).unwrap().running.is_some());
        let stopped = toggle(&db, 601_000).unwrap();
        assert_eq!(stopped, "Stopped: No description (10 min).");

        let project = db.project_create("Endroll", None, 0).unwrap();
        start(&db, Some(project.id), "tray menu", 700_000);
        db.timer_stop(USER, 800_000).unwrap();
        assert_eq!(
            toggle(&db, 900_000).unwrap(),
            "Timer started: Endroll: tray menu."
        );
        let now = info(&db).unwrap();
        assert_eq!(now.running.unwrap().label, "Endroll: tray menu");
        assert_eq!(now.recent[0].label, "Endroll: tray menu");
    }

    #[test]
    fn timer_stop_without_a_timer_says_so() {
        let (_dir, db) = db();
        assert_eq!(stop(&db, 5).unwrap(), "No timer was running.");
    }

    #[test]
    fn away_discard_cuts_the_running_entry_and_refuses_a_stale_absence() {
        let (_dir, db) = db();
        let entry = start(&db, None, "writing", 0);
        let away = Away {
            entry_id: entry.id,
            from_ts: 600_000,
            to_ts: 1_800_000,
        };
        discard_away(&db, &away, "viewer", 1_900_000).unwrap();
        let all = db
            .entries_between(0, 2_000_000, &end_time::OwnerFilter::User)
            .unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].end_ts, Some(600_000));
        assert_eq!((all[1].start_ts, all[1].end_ts), (1_800_000, None));
        assert_eq!(all[1].description, "writing");

        // The entry the absence named is finished now: a second answer changes nothing.
        let err = discard_away(&db, &away, "viewer", 1_950_000).unwrap_err();
        assert!(err.contains("no longer running"), "{err}");
    }

    #[test]
    fn away_discard_cuts_the_entry_of_a_session_that_ended_meanwhile() {
        let (_dir, db) = db();
        let new = end_core::focus::NewSession {
            planned_ms: Some(1_500_000),
            ..Default::default()
        };
        let session = db
            .session_start(&new, end_time::StartedBy::default(), 0)
            .unwrap();
        let entry = user_running(&db).unwrap().unwrap();
        db.session_finish(
            session.id,
            end_core::focus::SessionStatus::Completed,
            1_500_000,
        )
        .unwrap();
        let away = Away {
            entry_id: entry.id,
            from_ts: 600_000,
            to_ts: 1_800_000,
        };
        discard_away(&db, &away, "viewer", 1_900_000).unwrap();
        let ended = db.entry(entry.id).unwrap().unwrap();
        assert_eq!(ended.end_ts, Some(600_000));
        assert!(user_running(&db).unwrap().is_none(), "no timer is started");
    }

    #[test]
    fn timer_texts_have_no_long_dash() {
        for text in [
            minutes_text(0),
            minutes_text(3_900_000),
            elapsed_text(2_520_000),
        ] {
            assert!(!text.contains('\u{2014}'));
        }
        assert_eq!(minutes_text(3_900_000), "1 h 05 min");
        assert_eq!(elapsed_text(2_520_000), "0:42");
    }
}
