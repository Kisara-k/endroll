//! The time-record parts of AC24. Every test works on a temporary folder.

use agent_kit::history::{ChangeRow, Filter, Keep, RequestRow};

use super::*;
use crate::db::testutil::*;
use crate::entries::testutil::timer;
use crate::{
    EntryPatch, NewAssignment, NewEntry, NewRule, NewSpan, NewTimer, OwnerFilter, ProjectPatch,
    RuleField, RulePatch, USER,
};

fn changes(db: &TimeDb) -> Vec<ChangeRow> {
    let mut rows = db.journal().unwrap().list(Filter::default()).unwrap();
    rows.reverse();
    rows
}

fn requests(db: &TimeDb) -> Vec<RequestRow> {
    let mut rows = db.journal().unwrap().requests(10_000).unwrap();
    rows.reverse();
    rows
}

/// `(kind, id, before, after)` of the changes of one request, oldest first.
fn texts(db: &TimeDb, request: RequestId) -> Vec<(String, Option<Value>, Option<Value>)> {
    let raw = Connection::open(&db.journal_path).unwrap();
    // As the journal's own connection: Windows can refuse to delete the rollback file under load.
    raw.pragma_update(None, "journal_mode", "TRUNCATE").unwrap();
    let mut stmt = raw
        .prepare("SELECT kind, before, after FROM changes WHERE request = ?1 ORDER BY id")
        .unwrap();
    let value = |s: Option<String>| s.map(|s| serde_json::from_str(&s).unwrap());
    stmt.query_map([request.0], |r| {
        Ok((r.get(0)?, value(r.get(1)?), value(r.get(2)?)))
    })
    .unwrap()
    .collect::<rusqlite::Result<_>>()
    .unwrap()
}

/// The request of the newest change.
fn latest(db: &TimeDb) -> RequestId {
    changes(db).last().unwrap().request.unwrap()
}

/// Everything the journal covers, to compare states exactly.
fn state(db: &TimeDb) -> Vec<String> {
    let mut out = Vec::new();
    for (kind, table) in [
        (Kind::Project, "projects"),
        (Kind::Tag, "tags"),
        (Kind::Entry, "entries"),
        (Kind::Rule, "rules"),
        (Kind::Assignment, "assignments"),
    ] {
        let mut stmt = db
            .conn
            .prepare(&format!("SELECT id FROM {table} ORDER BY id"))
            .unwrap();
        let ids: Vec<i64> = stmt
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        for id in ids {
            out.push(snapshot(&db.conn, kind, id).unwrap().unwrap());
        }
    }
    out
}

fn undo(db: &TimeDb, request: RequestId) -> agent_kit::history::UndoOutcome {
    db.journal()
        .unwrap()
        .undo_request(request, Origin::User, &TimeApplier::new(db))
        .unwrap()
}

/// Run one write, expect one request, and check that undoing it and then that undo gives back
/// exactly the state before and after.
fn round_trip(db: &TimeDb, what: &str, write: impl FnOnce(&TimeDb)) -> RequestId {
    let before = state(db);
    let count = requests(db).len();
    write(db);
    let after = state(db);
    assert_ne!(before, after, "{what}");
    assert_eq!(requests(db).len(), count + 1, "{what}: one request");
    let request = latest(db);
    assert_eq!(
        db.last_changes().len(),
        texts(db, request).len(),
        "{what}: all in it"
    );

    let undone = undo(db, request);
    assert!(undone.conflicts.is_empty(), "{what}: {undone:?}");
    assert_eq!(state(db), before, "{what}: undone");
    let redone = undo(db, undone.request);
    assert!(redone.conflicts.is_empty(), "{what}: {redone:?}");
    assert_eq!(state(db), after, "{what}: redone");
    request
}

fn rule(project_id: i64, pattern: &str) -> NewRule {
    NewRule {
        project_id,
        field: RuleField::App,
        pattern: pattern.into(),
        priority: 0,
        enabled: true,
    }
}

fn assignment(project_id: i64, source: &str) -> NewAssignment {
    NewAssignment {
        start_ts: T0,
        end_ts: T0 + HOUR,
        app: "blender.exe".into(),
        title: None,
        project_id,
        source: source.into(),
        ..Default::default()
    }
}

fn added(start: i64, project_id: Option<i64>, description: &str, tags: &[&str]) -> NewEntry {
    NewEntry {
        start_ts: start,
        end_ts: Some(start + MIN),
        project_id,
        description: description.into(),
        owner: USER.into(),
        created_by: USER.into(),
        tags: tags.iter().map(|t| t.to_string()).collect(),
    }
}

#[test]
fn history_each_write_is_recorded_with_before_after_and_who_made_it() {
    let (_d, db) = open();
    let actors = [
        (Actor::default(), Origin::User, ""),
        (Actor::new(Origin::User, "tray"), Origin::User, "Tray: "),
        (
            Actor::agent("codex"),
            Origin::Agent(AgentName::new("codex")),
            "codex: ",
        ),
        (
            Actor::agent(""),
            Origin::Agent(AgentName::default()),
            "An agent: ",
        ),
        (Actor::new(Origin::AppAi, "assistant"), Origin::AppAi, ""),
    ];
    for (n, (actor, origin, lead)) in actors.into_iter().enumerate() {
        db.set_actor(actor);
        let project = db.project_create(&format!("P{n}"), None, T0).unwrap();
        let row = changes(&db).pop().unwrap();
        assert_eq!(row.origin, origin);
        assert_eq!(row.label, format!("{lead}Added project P{n}"));
        assert_eq!(row.target, Target::new("project", project.id.to_string()));
        let request = requests(&db).pop().unwrap();
        assert_eq!((request.origin, request.changes), (origin, 1));
        assert_eq!(request.state, RequestState::Done);
        assert_eq!(request.text, row.label);
    }

    db.set_actor(Actor::default());
    let p = db.projects(true).unwrap()[0].id;
    // Every kind of write, one after the other.
    db.project_update(
        p,
        &ProjectPatch {
            archived: Some(true),
            ..Default::default()
        },
    )
    .unwrap();
    let (_, before, after) = texts(&db, latest(&db)).remove(0);
    assert_eq!(before.unwrap()["archived"], false);
    assert_eq!(after.unwrap()["archived"], true);

    let e = db.entry_add(&added(T0, Some(p), "a", &[]), T0).unwrap();
    db.entry_update(
        e.id,
        &EntryPatch {
            description: Some("b".into()),
            ..Default::default()
        },
        T0 + 1,
    )
    .unwrap();
    let (kind, before, after) = texts(&db, latest(&db)).remove(0);
    let (before, after) = (before.unwrap(), after.unwrap());
    assert_eq!(kind, "entry");
    assert_eq!(
        (&before["description"], &after["description"]),
        (&"a".into(), &"b".into())
    );
    assert_eq!(after["project_id"], p);
    assert!(after.get("updated_ts").is_none() && after.get("tags").is_none());

    db.timer_start(&timer(USER), T0 + HOUR).unwrap();
    db.timer_stop(USER, T0 + 2 * HOUR).unwrap();
    db.entry_continue(e.id, USER, T0 + 3 * HOUR).unwrap();
    db.entry_delete(e.id).unwrap();
    assert_eq!(texts(&db, latest(&db))[0].2, None);
    let r = db.rule_create(&rule(p, "code")).unwrap();
    db.rule_update(
        r.id,
        &RulePatch {
            enabled: Some(false),
            ..Default::default()
        },
    )
    .unwrap();
    db.rule_delete(r.id).unwrap();
    let a = db.assignment_create(&assignment(p, USER), T0).unwrap();
    db.assignment_delete(a.id).unwrap();
    let labels: Vec<String> = changes(&db).into_iter().skip(5).map(|c| c.label).collect();
    assert_eq!(
        labels,
        [
            "Changed project P0",
            "Added entry: a",
            "Changed entry: b",
            "Started timer",
            "Stopped timer",
            "Started timer: b",
            "Deleted entry: b",
            "Added rule for \"code\"",
            "Changed rule for \"code\"",
            "Deleted rule for \"code\"",
            "Assigned blender.exe",
            "Deleted assignment of blender.exe",
        ]
        .map(String::from)
    );
}

#[test]
fn history_nothing_is_recorded_when_nothing_changes_and_activity_is_not_recorded() {
    let (_d, db) = open();
    let e = db.entry_add(&added(T0, None, "a", &[]), T0).unwrap();
    db.entry_update(e.id, &EntryPatch::default(), T0 + HOUR)
        .unwrap();
    assert_eq!(db.timer_stop(USER, T0).unwrap(), None);
    assert!(!db.entry_delete(e.id + 1).unwrap());
    assert!(!db.project_delete(9).unwrap());
    assert!(!db.tag_delete(9).unwrap());
    assert!(!db.rule_delete(9).unwrap());
    assert!(!db.assignment_delete(9).unwrap());
    let span = db
        .span_open(&NewSpan {
            start_ts: T0,
            app: "code.exe".into(),
            app_name: "Code".into(),
            title: "secret".into(),
            ..Default::default()
        })
        .unwrap();
    db.span_touch(span, T0 + MIN).unwrap();
    db.prune_spans(T0 + HOUR).unwrap();
    assert_eq!(changes(&db).len(), 1);
    assert_eq!(requests(&db).len(), 1);
    assert!(db.last_changes().is_empty());
}

#[test]
fn history_the_users_edits_in_a_row_stay_separate_changes() {
    let (_d, db) = open();
    let t = db.timer_start(&timer(USER), T0).unwrap();
    db.timer_stop(USER, T0 + MIN).unwrap();
    assert_eq!(changes(&db).len(), 2);
    undo(&db, latest(&db));
    // Only the stop is taken back: the timer runs again.
    assert_eq!(db.running().unwrap()[0].id, t.id);
}

#[test]
fn history_effects_on_several_rows_are_one_request_that_undo_and_redo_restore() {
    let (_d, db) = open();
    let p = db.project_create("Gone", None, T0).unwrap();
    let e = db
        .entry_add(&added(T0, Some(p.id), "work", &["alpha", "beta"]), T0)
        .unwrap();
    db.entry_add(&added(T0 + HOUR, Some(p.id), "more", &["beta"]), T0)
        .unwrap();
    db.rule_create(&rule(p.id, "code")).unwrap();
    db.assignment_create(&assignment(p.id, USER), T0).unwrap();

    let id = round_trip(&db, "project delete", |db| {
        assert!(db.project_delete(p.id).unwrap());
    });
    let kinds: Vec<String> = texts(&db, id).into_iter().map(|t| t.0).collect();
    assert_eq!(kinds, ["entry", "entry", "assignment", "rule", "project"]);
    assert_eq!(
        requests(&db).iter().find(|r| r.id == id).unwrap().text,
        "Deleted project Gone"
    );

    let tags = db.tags().unwrap();
    let id = round_trip(&db, "tag merge", |db| {
        db.tag_rename(tags[0].id, "BETA").unwrap();
    });
    let kinds: Vec<String> = texts(&db, id).into_iter().map(|t| t.0).collect();
    assert_eq!(kinds, ["entry", "tag"], "only the entry whose tags changed");
    assert_eq!(
        requests(&db).iter().find(|r| r.id == id).unwrap().text,
        "Merged tag alpha into beta"
    );

    round_trip(&db, "tag rename", |db| {
        db.tag_rename(tags[1].id, "gamma").unwrap();
    });
    let id = round_trip(&db, "tag delete", |db| {
        db.tag_delete(tags[1].id).unwrap();
    });
    assert_eq!(texts(&db, id).len(), 3, "two entries and the tag");

    db.timer_start(&timer(USER), T0 + 2 * HOUR).unwrap();
    let id = round_trip(&db, "timer start that stops another", |db| {
        db.timer_start(&timer(USER), T0 + 3 * HOUR).unwrap();
    });
    assert_eq!(texts(&db, id).len(), 2);

    let id = round_trip(&db, "cut around time away", |db| {
        db.cut_running(USER, T0 + 4 * HOUR, T0 + 5 * HOUR, "viewer", T0 + 5 * HOUR)
            .unwrap()
            .unwrap();
    });
    assert_eq!(texts(&db, id).len(), 2);

    let id = round_trip(&db, "continue", |db| {
        db.entry_continue(e.id, USER, T0 + 6 * HOUR).unwrap();
    });
    assert_eq!(texts(&db, id).len(), 2);

    let csv = "Start date,Start time,Duration,Project,Tags\n\
               2026-06-20,09:00:00,01:00:00,Imported,\"one, two\"\n\
               2026-06-20,11:00:00,01:00:00,Imported,one\n";
    let id = round_trip(&db, "csv import", |db| {
        let report = db.import_csv(&mut csv.as_bytes(), "viewer", T0).unwrap();
        assert_eq!(
            (report.added, report.projects_created, report.tags_created),
            (2, 1, 2)
        );
    });
    let kinds: Vec<String> = texts(&db, id).into_iter().map(|t| t.0).collect();
    assert_eq!(kinds, ["project", "tag", "tag", "entry", "entry"]);
}

#[test]
fn history_single_writes_are_undone_and_redone_exactly() {
    let (_d, db) = open();
    let p = db.project_create("P", None, T0).unwrap();
    let r = db.rule_create(&rule(p.id, "code")).unwrap();
    let a = db.assignment_create(&assignment(p.id, USER), T0).unwrap();
    let e = db
        .entry_add(&added(T0, Some(p.id), "a", &["x"]), T0)
        .unwrap();

    round_trip(&db, "project create", |db| {
        db.project_create("Q", None, T0).unwrap();
    });
    round_trip(&db, "project update", |db| {
        let patch = ProjectPatch {
            name: Some("R".into()),
            color: Some("#000000".into()),
            archived: Some(true),
            ..Default::default()
        };
        db.project_update(p.id, &patch).unwrap();
    });
    round_trip(&db, "entry add with a new tag", |db| {
        db.entry_add(&added(T0 + HOUR, None, "b", &["new"]), T0)
            .unwrap();
    });
    round_trip(&db, "entry update with a new tag", |db| {
        let patch = EntryPatch {
            project_id: Some(None),
            tags: Some(vec!["y".into()]),
            ..Default::default()
        };
        db.entry_update(e.id, &patch, T0).unwrap();
    });
    round_trip(&db, "entry delete", |db| {
        db.entry_delete(e.id).unwrap();
    });
    round_trip(&db, "rule update", |db| {
        let patch = RulePatch {
            from_ts: Some(Some(T0)),
            ..Default::default()
        };
        db.rule_update(r.id, &patch).unwrap();
    });
    round_trip(&db, "rule delete", |db| {
        db.rule_delete(r.id).unwrap();
    });
    round_trip(&db, "assignment delete", |db| {
        db.assignment_delete(a.id).unwrap();
    });
    db.timer_start(&timer(USER), T0).unwrap();
    round_trip(&db, "timer stop", |db| {
        db.timer_stop(USER, T0 + MIN).unwrap();
    });
}

#[test]
fn history_one_change_is_undone_keeping_a_later_edit_and_a_same_field_edit_conflicts() {
    let (_d, db) = open();
    let e = db.entry_add(&added(T0, None, "first", &[]), T0).unwrap();
    let edit = |patch: EntryPatch| {
        db.entry_update(e.id, &patch, T0 + 1).unwrap();
        db.last_changes()[0]
    };
    let describe = |text: &str| EntryPatch {
        description: Some(text.into()),
        ..Default::default()
    };
    let renamed = edit(describe("second"));
    edit(EntryPatch {
        start_ts: Some(T0 - HOUR),
        ..Default::default()
    });
    let applier = TimeApplier::new(&db);
    let journal = db.journal().unwrap();
    let out = journal
        .undo_change(renamed, Origin::User, &applier)
        .unwrap();
    assert!(out.conflicts.is_empty());
    let now = db.entry(e.id).unwrap().unwrap();
    assert_eq!(
        (now.description.as_str(), now.start_ts),
        ("first", T0 - HOUR)
    );

    let again = edit(describe("third"));
    edit(describe("fourth"));
    let out = journal.undo_change(again, Origin::User, &applier).unwrap();
    assert_eq!(out.conflicts.len(), 1);
    assert!(out.undone.is_empty());
    assert_eq!(db.entry(e.id).unwrap().unwrap().description, "fourth");
    journal
        .resolve(&out.conflicts[0], Keep::Wanted, Origin::User, &applier)
        .unwrap();
    assert_eq!(db.entry(e.id).unwrap().unwrap().description, "first");
}

#[test]
fn history_undo_refuses_what_would_break_the_record() {
    let (_d, db) = open();
    let applier = TimeApplier::new(&db);
    let journal = db.journal().unwrap();
    let refused = |id: ChangeId, why: &str| {
        let before = state(&db);
        let err = journal
            .undo_change(id, Origin::User, &applier)
            .unwrap_err()
            .to_string();
        assert!(err.contains(why), "{err}");
        assert_eq!(state(&db), before);
    };

    let p = db.project_create("P", None, T0).unwrap();
    let project_made = db.last_changes()[0];
    db.entry_add(&added(T0, Some(p.id), "a", &["x"]), T0)
        .unwrap();
    let tag_made = db.last_changes()[0];
    refused(project_made, "still used");
    refused(tag_made, "still on entries");

    db.project_update(
        p.id,
        &ProjectPatch {
            name: Some("Old".into()),
            ..Default::default()
        },
    )
    .unwrap();
    let renamed = db.last_changes()[0];
    db.project_create("P", None, T0).unwrap();
    refused(renamed, "Another project is named 'P'");

    db.timer_start(&timer(USER), T0).unwrap();
    db.timer_stop(USER, T0 + MIN).unwrap();
    let stopped = db.last_changes()[0];
    db.timer_start(&timer(USER), T0 + HOUR).unwrap();
    refused(stopped, "Another timer of yours is running");

    assert!(applier.current(&Target::new("setting", "x")).is_err());
    assert_eq!(applier.current(&Target::new("entry", "999")).unwrap(), None);
}

#[test]
fn history_a_deleted_entry_comes_back_without_what_is_gone_since() {
    let (_d, db) = open();
    let p = db.project_create("P", None, T0).unwrap();
    let e = db
        .entry_add(&added(T0, Some(p.id), "a", &["x"]), T0)
        .unwrap();
    db.entry_delete(e.id).unwrap();
    let deleted = db.last_changes()[0];
    db.project_delete(p.id).unwrap();
    db.tag_delete(db.tags().unwrap()[0].id).unwrap();
    db.journal()
        .unwrap()
        .undo_change(deleted, Origin::User, &TimeApplier::new(&db))
        .unwrap();
    let back = db.entry(e.id).unwrap().unwrap();
    assert_eq!((back.project_id, back.tags.len()), (None, 0));
}

#[test]
fn history_rules_are_marked_with_the_actor() {
    let (_d, db) = open();
    let p = db.project_create("P", None, T0).unwrap();
    for (origin, source) in [
        (Origin::User, "user"),
        (Origin::AppAi, "app_ai"),
        (Origin::Agent(AgentName::new("n")), "agent"),
    ] {
        db.set_actor(Actor::new(origin, "n"));
        assert_eq!(db.source(), source);
        assert_eq!(db.rule_create(&rule(p.id, "x")).unwrap().source, source);
    }
}

#[test]
fn history_a_scope_groups_writes_and_leaves_no_empty_request() {
    let (_d, db) = open();
    db.set_actor(Actor::agent("codex"));
    db.in_request("Nothing", |_| Ok::<_, Error>(())).unwrap();
    assert!(requests(&db).is_empty());

    db.in_request("Set up", |db| {
        let p = db.project_create("P", None, T0)?;
        // An inner scope joins the outer one.
        db.in_request("Inner", |db| db.rule_create(&rule(p.id, "x")))
    })
    .unwrap();
    let all = requests(&db);
    assert_eq!((all.len(), all[0].changes), (1, 2));
    assert_eq!(all[0].text, "codex: Set up");
    assert_eq!(all[0].state, RequestState::Done);
    assert_eq!(db.last_changes().len(), 2);

    let failed: Result<()> = db.in_request("Half", |db| {
        db.project_create("Q", None, T0)?;
        invalid("no")
    });
    assert!(failed.is_err());
    let half = requests(&db).pop().unwrap();
    assert_eq!(half.state, RequestState::Stopped("no".into()));
    assert_eq!(half.changes, 1);

    let own = db
        .journal()
        .unwrap()
        .begin_request(Origin::AppAi, "Ask")
        .unwrap();
    db.with_request(own, |db| {
        db.project_create("S", None, T0).unwrap();
        db.project_create("T", None, T0).unwrap();
    });
    let asked = requests(&db).pop().unwrap();
    assert_eq!((asked.id, asked.changes), (own, 2));
    assert_eq!(asked.state, RequestState::Open, "its owner closes it");
    // The scope has ended.
    db.project_create("U", None, T0).unwrap();
    assert_ne!(latest(&db), own);
}

#[test]
fn history_a_write_that_cannot_be_recorded_fails_and_activity_goes_on() {
    let dir = tempfile::tempdir().unwrap();
    // A folder where the file belongs: the journal cannot be opened.
    std::fs::create_dir(dir.path().join("history.db")).unwrap();
    let db = TimeDb::open(&dir.path().join("time.db")).unwrap();
    let err = db.project_create("P", None, T0).unwrap_err().to_string();
    assert!(err.contains("history"), "{err}");
    assert!(db.timer_start(&timer(USER), T0).is_err());
    assert!(db.projects(true).unwrap().is_empty());
    assert!(db.running().unwrap().is_empty());
    db.span_open(&NewSpan {
        start_ts: T0,
        app: "code.exe".into(),
        app_name: "Code".into(),
        title: String::new(),
        ..Default::default()
    })
    .unwrap();
}

#[test]
fn history_a_record_that_fails_partway_leaves_no_change_and_no_record() {
    let (_d, db) = open();
    db.timer_start(&timer(USER), T0).unwrap();
    let before = state(&db);
    let raw = Connection::open(&db.journal_path).unwrap();
    // As the journal's own connection: Windows can refuse to delete the rollback file under load.
    raw.pragma_update(None, "journal_mode", "TRUNCATE").unwrap();
    raw.execute_batch(
        "CREATE TRIGGER full BEFORE INSERT ON changes WHEN NEW.before IS NULL
         BEGIN SELECT RAISE(ABORT, 'disk full'); END;",
    )
    .unwrap();
    // The stop is recorded, the start is not.
    assert!(db.timer_start(&timer(USER), T0 + HOUR).is_err());
    assert_eq!(state(&db), before);
    assert_eq!(changes(&db).len(), 1);
    assert!(db.last_changes().is_empty());
    assert!(matches!(
        requests(&db).pop().unwrap().state,
        RequestState::Stopped(_)
    ));
}

#[test]
fn history_a_failed_commit_takes_the_record_back() {
    let (_d, db) = open();
    let result = db.journaled(|c, changes| {
        // The missing project is noticed only at the commit.
        c.execute_batch("PRAGMA defer_foreign_keys = ON")?;
        c.execute(
            "INSERT INTO entries (start_ts, end_ts, project_id, owner, created_by, created_ts,
                                  updated_ts)
             VALUES (0, 1, 99, 'user', 'user', 0, 0)",
            [],
        )?;
        changes.created(Kind::Entry, c.last_insert_rowid());
        Ok(())
    });
    assert!(matches!(result, Err(Error::Db(_))), "{result:?}");
    assert!(state(&db).is_empty());
    assert!(changes(&db).is_empty());
}

#[test]
fn history_three_programs_record_at_once() {
    const ROUNDS: usize = 15;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("time.db");
    let barrier = std::sync::Arc::new(std::sync::Barrier::new(3));
    let handles: Vec<_> = [
        Actor::default(),
        Actor::new(Origin::User, "tray"),
        Actor::agent("codex"),
    ]
    .into_iter()
    .map(|actor| {
        let path = path.clone();
        let barrier = barrier.clone();
        std::thread::spawn(move || {
            barrier.wait();
            // Opened at once, so that creating both files is raced too.
            let db = TimeDb::open(&path).unwrap();
            let owner = actor.name.clone();
            db.set_actor(actor);
            let mine = NewTimer {
                owner: owner.clone(),
                ..timer(USER)
            };
            for i in 0..ROUNDS {
                db.timer_start(&mine, T0 + i as i64 * MIN).unwrap();
                db.timer_stop(&owner, T0 + i as i64 * MIN + 1).unwrap();
            }
        })
    })
    .collect();
    for h in handles {
        h.join().unwrap();
    }
    let db = TimeDb::open(&path).unwrap();
    assert_eq!(
        db.entries_between(0, i64::MAX, &OwnerFilter::All)
            .unwrap()
            .len(),
        3 * ROUNDS
    );
    assert_eq!(changes(&db).len(), 3 * 2 * ROUNDS);
    assert!(
        requests(&db)
            .iter()
            .all(|r| r.changes == 1 && r.state == RequestState::Done)
    );
}
