use std::cell::Cell;
use std::collections::HashMap;
use std::sync::Mutex;

use super::*;

#[derive(Default)]
struct Files {
    map: Mutex<HashMap<Target, String>>,
    fail: Cell<bool>,
}

impl Files {
    fn read(&self, t: &Target) -> Option<String> {
        self.map.lock().unwrap().get(t).cloned()
    }

    fn put(&self, t: &Target, content: Option<&str>) {
        let mut map = self.map.lock().unwrap();
        match content {
            Some(c) => map.insert(t.clone(), c.into()),
            None => map.remove(t),
        };
    }
}

impl Applier for Files {
    fn current(&self, t: &Target) -> std::result::Result<Option<String>, String> {
        Ok(self.read(t))
    }
    fn apply(&self, t: &Target, content: Option<&str>) -> std::result::Result<(), String> {
        if self.fail.get() {
            return Err("The disk is full.".into());
        }
        self.put(t, content);
        Ok(())
    }
    fn rename(&self, from: &Target, to: &Target) -> std::result::Result<(), String> {
        let content = self.read(from).ok_or("missing")?;
        self.put(from, None);
        self.put(to, Some(&content));
        Ok(())
    }
    fn merge(&self, t: &Target) -> Merge {
        if t.kind == "setting" {
            Merge::Fields
        } else {
            Merge::Lines
        }
    }
}

struct Bed {
    dir: tempfile::TempDir,
    journal: Journal,
    files: Files,
}

impl Bed {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let journal = Journal::open(&dir.path().join("data/history.db")).unwrap();
        Self {
            dir,
            journal,
            files: Files::default(),
        }
    }

    /// Records, then writes, as an app does.
    fn edit(
        &self,
        request: Option<RequestId>,
        t: &Target,
        after: Option<&str>,
        depends_on: Option<ChangeId>,
    ) -> ChangeId {
        let id = self
            .journal
            .record(NewChange {
                request,
                origin: if request.is_some() {
                    Origin::AppAi
                } else {
                    Origin::User
                },
                target: t.clone(),
                before: self.files.read(t),
                after: after.map(String::from),
                label: format!("edit {}", t.id),
                depends_on,
            })
            .unwrap();
        self.files.put(t, after);
        id
    }

    fn request(&self, text: &str) -> RequestId {
        self.journal.begin_request(Origin::AppAi, text).unwrap()
    }

    fn mv(&self, from: &Target, to: &Target) -> ChangeId {
        let id = self
            .journal
            .record_move(None, Origin::User, from, to, "rename")
            .unwrap();
        self.files.rename(from, to).unwrap();
        id
    }

    fn undo(&self, id: ChangeId) -> UndoOutcome {
        self.journal
            .undo_change(id, Origin::User, &self.files)
            .unwrap()
    }

    fn undo_request(&self, id: RequestId) -> UndoOutcome {
        self.journal
            .undo_request(id, Origin::User, &self.files)
            .unwrap()
    }

    fn resolve(&self, c: &Conflict, keep: Keep) {
        self.journal
            .resolve(c, keep, Origin::User, &self.files)
            .unwrap();
    }

    fn row(&self, id: ChangeId) -> ChangeRow {
        let all = self.journal.list(Filter::default()).unwrap();
        all.into_iter().find(|r| r.id == id).unwrap()
    }

    fn contents(&self, t: &Target) -> Vec<Option<String>> {
        let versions = self.journal.versions(t).unwrap();
        versions.into_iter().map(|v| v.content).collect()
    }

    fn text(&self, t: &Target) -> String {
        self.files.read(t).unwrap()
    }

    fn sql(&self, sql: &str) {
        self.journal.lock().execute_batch(sql).unwrap();
    }
}

fn note(id: &str) -> Target {
    Target::new("note", id)
}

fn some(s: &str) -> Option<String> {
    Some(s.to_string())
}

#[test]
fn records_and_lists_newest_first_with_paging() {
    let bed = Bed::new();
    let (a, b) = (note("a.md"), note("b.md"));
    let request = bed.request("add a source");
    let one = bed.edit(Some(request), &a, Some("1\n"), None);
    let two = bed.edit(Some(request), &b, Some("2\n"), Some(one));
    let three = bed.edit(Some(request), &a, Some("1\n3\n"), None);

    let ids = |f: Filter| -> Vec<ChangeId> {
        bed.journal.list(f).unwrap().iter().map(|r| r.id).collect()
    };
    assert_eq!(ids(Filter::default()), [three, two, one]);
    let paged = Filter {
        before: Some(three),
        limit: Some(1),
        ..Default::default()
    };
    assert_eq!(ids(paged), [two]);
    let by_target = Filter {
        target: Some(a.clone()),
        request: Some(request),
        ..Default::default()
    };
    assert_eq!(ids(by_target), [three, one]);

    let row = bed.row(two);
    assert!(row.created && !row.deleted && !row.erased);
    assert_eq!(row.depends_on, Some(one));
    assert_eq!(row.origin, Origin::AppAi);
    assert!(row.at.ends_with('Z') && row.at.contains('T'));
    assert_eq!(bed.contents(&a), [some("1\n3\n"), some("1\n")]);

    bed.journal
        .set_request_state(request, RequestState::Stopped("cancelled".into()))
        .unwrap();
    let second = bed.request("another");
    let requests = bed.journal.requests(10).unwrap();
    assert_eq!(requests[0].id, second);
    assert_eq!(requests[0].state, RequestState::Open);
    assert_eq!((requests[1].changes, requests[1].undone), (3, 0));
    assert_eq!(requests[1].state, RequestState::Stopped("cancelled".into()));
    assert_eq!(requests[1].text, "add a source");
    assert_eq!(bed.journal.requests(1).unwrap().len(), 1);
    assert!(matches!(
        bed.journal
            .undo_change(ChangeId(99), Origin::User, &bed.files),
        Err(Error::NotFound)
    ));
}

#[test]
fn autosave_extends_the_newest_row() {
    let bed = Bed::new();
    let a = note("a.md");
    bed.files.put(&a, Some("0"));
    let first = bed.edit(None, &a, Some("1"), None);
    bed.edit(None, &note("other.md"), Some("x"), None);
    assert_eq!(bed.edit(None, &a, Some("2"), None), first);
    assert_eq!(bed.contents(&a), [some("2")]);
    bed.undo(first);
    assert_eq!(bed.text(&a), "0");

    // An undone row, another origin, a request and an older row each start a new one.
    let second = bed.edit(None, &a, Some("3"), None);
    assert_ne!(second, first);
    let other_origin = bed
        .journal
        .record(NewChange {
            request: None,
            origin: Origin::Agent(AgentName::new("codex")),
            target: a.clone(),
            before: some("3"),
            after: some("4"),
            label: "edit".into(),
            depends_on: None,
        })
        .unwrap();
    bed.files.put(&a, Some("4"));
    assert_ne!(other_origin, second);
    let request = bed.request("r");
    let in_request = bed.edit(Some(request), &a, Some("5"), None);
    let after_request = bed.edit(None, &a, Some("6"), None);
    assert_ne!(after_request, in_request);
    bed.sql("UPDATE changes SET at = strftime('%Y-%m-%dT%H:%M:%fZ','now','-11 minutes')");
    assert_ne!(bed.edit(None, &a, Some("7"), None), after_request);

    // An edit made outside the app is not swallowed into the row.
    let last = bed.edit(None, &a, Some("8"), None);
    bed.files.put(&a, Some("outside"));
    assert_ne!(bed.edit(None, &a, Some("9"), None), last);
}

#[test]
fn undo_keeps_later_edits_between_adjacent_lines() {
    for (undone, expected) in [(0, "# N\n2\n3\n"), (1, "# N\n1\n3\n"), (2, "# N\n1\n2\n")] {
        let bed = Bed::new();
        let a = note("a.md");
        bed.files.put(&a, Some("# N\n"));
        let request = bed.request("three lines");
        let ids = [
            bed.edit(Some(request), &a, Some("# N\n1\n"), None),
            bed.edit(Some(request), &a, Some("# N\n1\n2\n"), None),
            bed.edit(Some(request), &a, Some("# N\n1\n2\n3\n"), None),
        ];
        let outcome = bed.undo(ids[undone]);
        assert!(outcome.conflicts.is_empty());
        assert_eq!(outcome.undone, [ids[undone]]);
        assert_eq!(bed.text(&a), expected);
        assert!(bed.row(ids[undone]).undone_by.is_some());
    }
}

#[test]
fn overlapping_edit_is_a_conflict_to_resolve() {
    for keep in [Keep::Wanted, Keep::Current] {
        let bed = Bed::new();
        let a = note("a.md");
        bed.files.put(&a, Some("a\nb\nc\n"));
        let request = bed.request("r");
        let change = bed.edit(Some(request), &a, Some("a\nB\nc\n"), None);
        bed.files.put(&a, Some("a\nmine\nc\nlater\n"));

        let outcome = bed.undo(change);
        assert!(outcome.undone.is_empty());
        let conflict = &outcome.conflicts[0];
        assert_eq!(conflict.change, change);
        assert_eq!(conflict.current, some("a\nmine\nc\nlater\n"));
        assert_eq!(conflict.wanted, some("a\nb\nc\nlater\n"));
        assert_eq!(bed.row(change).undone_by, None);

        bed.resolve(conflict, keep);
        assert!(bed.row(change).undone_by.is_some());
        let expected = match keep {
            Keep::Wanted => "a\nb\nc\nlater\n",
            Keep::Current => "a\nmine\nc\nlater\n",
        };
        assert_eq!(bed.text(&a), expected);
        // The resolution belongs to the undo request, so that request can be undone.
        bed.undo_request(outcome.request);
        assert_eq!(bed.text(&a), "a\nmine\nc\nlater\n");
        assert_eq!(bed.row(change).undone_by, None);
    }

    // Keeping the wanted side refuses to overwrite a still newer edit.
    let bed = Bed::new();
    let a = note("a.md");
    bed.files.put(&a, Some("x"));
    let change = bed.edit(None, &a, Some("y"), None);
    bed.files.put(&a, Some("z"));
    let conflict = bed.undo(change).conflicts.remove(0);
    bed.files.put(&a, Some("newer"));
    let again = bed
        .journal
        .resolve(&conflict, Keep::Wanted, Origin::User, &bed.files);
    assert!(matches!(again, Err(Error::Apply(_))));
    assert_eq!(bed.text(&a), "newer");
}

#[test]
fn settings_merge_key_by_key() {
    let bed = Bed::new();
    let s = Target::new("setting", "vault");
    bed.files.put(&s, Some(r#"{"a":1,"b":1}"#));
    let change = bed.edit(Some(bed.request("r")), &s, Some(r#"{"a":2,"b":1}"#), None);
    bed.files.put(&s, Some(r#"{"a":2,"b":7}"#));
    assert!(bed.undo(change).conflicts.is_empty());
    assert_eq!(bed.text(&s), r#"{"a":1,"b":7}"#);
}

#[test]
fn creation_and_deletion_are_undone() {
    let bed = Bed::new();
    let a = note("a.md");
    let created = bed.edit(Some(bed.request("r")), &a, Some("new\n"), None);
    bed.undo(created);
    assert_eq!(bed.files.read(&a), None);

    let b = note("b.md");
    let created = bed.edit(Some(bed.request("r")), &b, Some("new\n"), None);
    bed.files.put(&b, Some("new\nedited\n"));
    let conflict = bed.undo(created).conflicts.remove(0);
    assert_eq!(conflict.wanted, None);
    assert_eq!(bed.text(&b), "new\nedited\n");
    bed.resolve(&conflict, Keep::Wanted);
    assert_eq!(bed.files.read(&b), None);

    let c = note("c.md");
    bed.files.put(&c, Some("old\n"));
    let deleted = bed.edit(Some(bed.request("r")), &c, None, None);
    assert!(bed.row(deleted).deleted);
    bed.undo(deleted);
    assert_eq!(bed.text(&c), "old\n");

    let deleted = bed.edit(Some(bed.request("r")), &c, None, None);
    bed.edit(Some(bed.request("r")), &c, Some("something else\n"), None);
    let outcome = bed.undo(deleted);
    assert_eq!(outcome.conflicts[0].current, some("something else\n"));
    assert_eq!(outcome.conflicts[0].wanted, some("old\n"));
    assert_eq!(bed.text(&c), "something else\n");
}

#[test]
fn dependants_are_undone_first() {
    let bed = Bed::new();
    let (new, x, y) = (note("new.md"), note("x.md"), note("y.md"));
    bed.files.put(&x, Some("X\n"));
    bed.files.put(&y, Some("Y\n"));
    let request = bed.request("add a source");
    let created = bed.edit(Some(request), &new, Some("insight\n"), None);
    let link_x = bed.edit(Some(request), &x, Some("X\n[[new]]\n"), Some(created));
    let link_y = bed.edit(Some(request), &y, Some("Y\n[[new]]\n"), Some(created));

    let outcome = bed.undo(created);
    assert_eq!(outcome.undone, [link_y, link_x, created]);
    assert_eq!(bed.files.read(&new), None);
    assert_eq!((bed.text(&x), bed.text(&y)), ("X\n".into(), "Y\n".into()));

    // Redo, then undo again: the dependency still holds.
    bed.undo_request(outcome.request);
    assert_eq!(bed.text(&new), "insight\n");
    assert_eq!(bed.text(&x), "X\n[[new]]\n");
    assert_eq!(bed.undo(created).undone.len(), 3);
    assert_eq!(bed.files.read(&new), None);
}

#[test]
fn moves_are_followed_and_undone() {
    let bed = Bed::new();
    let (a, b, c) = (note("a.md"), note("b.md"), note("c.md"));
    bed.files.put(&a, Some("t\n"));
    let request = bed.request("r");
    let edit = bed.edit(Some(request), &a, Some("t\n1\n"), None);
    let moved = bed.mv(&a, &b);
    bed.edit(Some(request), &b, Some("t\n1\n2\n"), None);
    assert_eq!(bed.row(moved).moved_from, some("a.md"));
    assert_eq!(
        bed.contents(&b),
        [some("t\n1\n2\n"), some("t\n1\n"), some("t\n1\n")]
    );
    assert!(bed.contents(&a).is_empty());

    bed.undo(edit);
    assert_eq!(bed.text(&b), "t\n2\n");
    assert_eq!(bed.files.read(&a), None);

    // The old id is taken.
    bed.files.put(&a, Some("squatter"));
    let conflict = bed.undo(moved).conflicts.remove(0);
    assert_eq!(conflict.target, a);
    assert_eq!(conflict.current, some("squatter"));
    assert_eq!(bed.text(&b), "t\n2\n");
    bed.files.put(&a, None);

    let back = bed.undo(moved);
    assert_eq!(bed.text(&a), "t\n2\n");
    assert_eq!(bed.files.read(&b), None);
    assert_eq!(bed.contents(&a).len(), 5);
    bed.undo_request(back.request);
    assert_eq!(bed.text(&b), "t\n2\n");
    assert_eq!(bed.row(moved).undone_by, None);

    // A new item under the old name does not inherit the history.
    bed.edit(None, &a, Some("fresh"), None);
    bed.mv(&a, &c);
    assert_eq!(bed.contents(&c), [some("fresh"), some("fresh")]);
}

#[test]
fn a_taken_old_id_can_be_overwritten() {
    let bed = Bed::new();
    let (a, b) = (note("a.md"), note("b.md"));
    bed.files.put(&a, Some("moved"));
    let moved = bed.mv(&a, &b);
    bed.files.put(&a, Some("squatter"));
    let outcome = bed.undo(moved);
    bed.resolve(&outcome.conflicts[0], Keep::Wanted);
    assert_eq!(bed.text(&a), "moved");
    assert_eq!(bed.files.read(&b), None);
    bed.undo_request(outcome.request);
    assert_eq!(bed.text(&a), "squatter");
    assert_eq!(bed.text(&b), "moved");
}

#[test]
fn requests_are_undone_whole_and_redone() {
    let bed = Bed::new();
    let (a, b, c) = (note("a.md"), note("b.md"), note("c.md"));
    for t in [&a, &b, &c] {
        bed.files.put(t, Some("0\n"));
    }
    let request = bed.request("add");
    let first = bed.edit(Some(request), &a, Some("0\n1\n"), None);
    let second = bed.edit(Some(request), &a, Some("0\n1\n2\n"), None);
    let third = bed.edit(Some(request), &b, Some("changed\n"), None);
    let fourth = bed.edit(Some(request), &c, Some("0\n4\n"), None);
    bed.files.put(&b, Some("mine\n"));
    bed.undo(second);

    let outcome = bed.undo_request(request);
    assert_eq!(outcome.undone, [fourth, first]);
    assert_eq!(outcome.conflicts.len(), 1);
    assert_eq!(outcome.conflicts[0].change, third);
    assert_eq!((bed.text(&a), bed.text(&c)), ("0\n".into(), "0\n".into()));
    assert_eq!(bed.text(&b), "mine\n");

    let redo = bed.undo_request(outcome.request);
    assert_ne!(redo.request, outcome.request);
    assert_eq!(
        (bed.text(&a), bed.text(&c)),
        ("0\n1\n".into(), "0\n4\n".into())
    );
    assert_eq!(bed.row(first).undone_by, None);

    let some_outcome = bed
        .journal
        .undo_some(&[first, fourth], Origin::User, &bed.files)
        .unwrap();
    assert_eq!(some_outcome.undone, [fourth, first]);
    assert_eq!((bed.text(&a), bed.text(&c)), ("0\n".into(), "0\n".into()));

    // Nothing left: an empty outcome that does not show up as a request.
    let empty = bed.undo(first);
    assert!(empty.undone.is_empty() && empty.conflicts.is_empty());
    let listed = bed.journal.requests(100).unwrap();
    assert!(listed.iter().all(|r| r.id != empty.request));
}

#[test]
fn retracted_changes_do_nothing() {
    let bed = Bed::new();
    let a = note("a.md");
    bed.files.put(&a, Some("0"));
    let change = |after: &str| NewChange {
        request: None,
        origin: Origin::User,
        target: a.clone(),
        before: bed.files.read(&a),
        after: some(after),
        label: "edit".into(),
        depends_on: None,
    };
    let id = bed.journal.record(change("never written")).unwrap();
    bed.journal.retract(id).unwrap();
    assert!(bed.journal.list(Filter::default()).unwrap().is_empty());
    assert!(bed.undo(id).undone.is_empty());
    assert_eq!(bed.text(&a), "0");

    // Retracting a failed autosave keeps the earlier saves.
    let id = bed.edit(None, &a, Some("1"), None);
    assert_eq!(bed.journal.record(change("2")).unwrap(), id);
    bed.journal.retract(id).unwrap();
    assert_eq!(bed.contents(&a), [some("1")]);
    bed.undo(id);
    assert_eq!(bed.text(&a), "0");

    // A failed write during undo leaves the change undoable.
    let id = bed.edit(Some(bed.request("r")), &a, Some("3"), None);
    bed.files.fail.set(true);
    let failed = bed.journal.undo_change(id, Origin::User, &bed.files);
    assert!(matches!(failed, Err(Error::Apply(_))));
    assert_eq!(bed.row(id).undone_by, None);
    bed.files.fail.set(false);
    bed.undo(id);
    assert_eq!(bed.text(&a), "0");
}

#[test]
fn restore_records_a_new_change() {
    let bed = Bed::new();
    let a = note("a.md");
    let request = bed.request("r");
    let one = bed.edit(Some(request), &a, Some("1"), None);
    bed.edit(Some(request), &a, Some("2"), None);
    let outcome = bed
        .journal
        .restore(&a, one, Origin::User, &bed.files)
        .unwrap();
    assert_eq!(bed.text(&a), "1");
    assert_eq!(bed.contents(&a), [some("1"), some("2"), some("1")]);
    bed.undo_request(outcome.request);
    assert_eq!(bed.text(&a), "2");
    let wrong = bed
        .journal
        .restore(&note("b.md"), one, Origin::User, &bed.files);
    assert!(matches!(wrong, Err(Error::NotFound)));
}

#[test]
fn erase_removes_the_text_from_the_file() {
    let bed = Bed::new();
    let a = note("a.md");
    // Long enough to spill onto overflow pages.
    let secret = "QZXSECRET ".repeat(2000);
    bed.files.put(&a, Some("plain"));
    let one = bed.edit(Some(bed.request("r")), &a, Some(&secret), None);
    let two = bed.edit(Some(bed.request("r")), &a, Some("after"), None);
    let three = bed.edit(Some(bed.request("r")), &a, Some("later"), None);
    bed.journal.erase(one).unwrap();

    assert!(bed.row(one).erased);
    assert!(bed.row(two).erased, "it held the same text");
    assert!(!bed.row(three).erased);
    let versions = bed.journal.versions(&a).unwrap();
    assert!(versions[2].erased && versions[2].content.is_none());
    assert_eq!(versions[1].content, some("after"));
    for id in [one, two] {
        let result = bed.journal.undo_change(id, Origin::User, &bed.files);
        assert!(matches!(result, Err(Error::Erased)));
    }
    let restored = bed.journal.restore(&a, one, Origin::User, &bed.files);
    assert!(matches!(restored, Err(Error::Erased)));
    assert_eq!(bed.text(&a), "later");

    let path = bed.dir.path().join("data/history.db");
    drop(bed.journal);
    let journal = Journal::open(&path).unwrap();
    assert_eq!(journal.list(Filter::default()).unwrap().len(), 3);
    drop(journal);
    for entry in std::fs::read_dir(path.parent().unwrap()).unwrap() {
        let bytes = std::fs::read(entry.unwrap().path()).unwrap();
        assert!(!bytes.windows(9).any(|w| w == b"QZXSECRET"));
    }
}

#[test]
fn threads_record_and_list_together() {
    fn shared<T: Send + Sync>() {}
    shared::<Journal>();
    let bed = Bed::new();
    let journal = &bed.journal;
    std::thread::scope(|scope| {
        for thread in 0..8 {
            scope.spawn(move || {
                for i in 0..25 {
                    journal
                        .record(NewChange {
                            request: None,
                            origin: Origin::AppAi,
                            target: note(&format!("{thread}-{i}.md")),
                            before: None,
                            after: some("x"),
                            label: "new".into(),
                            depends_on: None,
                        })
                        .unwrap();
                    journal.list(Filter::default()).unwrap();
                    journal.requests(5).unwrap();
                }
            });
        }
    });
    assert_eq!(journal.list(Filter::default()).unwrap().len(), 200);
}

/// Reads the journal from inside every call, which hangs if the journal's lock is held.
struct Reentrant<'a>(&'a Bed);

impl Applier for Reentrant<'_> {
    fn current(&self, t: &Target) -> std::result::Result<Option<String>, String> {
        self.0.journal.list(Filter::default()).unwrap();
        self.0.files.current(t)
    }
    fn apply(&self, t: &Target, content: Option<&str>) -> std::result::Result<(), String> {
        self.0.journal.versions(t).unwrap();
        self.0.files.apply(t, content)
    }
    fn rename(&self, from: &Target, to: &Target) -> std::result::Result<(), String> {
        self.0.journal.requests(1).unwrap();
        self.0.files.rename(from, to)
    }
}

#[test]
fn the_applier_may_read_the_journal() {
    let bed = Bed::new();
    let (a, b) = (note("a.md"), note("b.md"));
    let edit = bed.edit(None, &a, Some("1"), None);
    let moved = bed.mv(&a, &b);
    for id in [moved, edit] {
        bed.journal
            .undo_change(id, Origin::User, &Reentrant(&bed))
            .unwrap();
    }
    assert_eq!(bed.files.read(&a), None);
}

/// Names that differ only in letter case are one file, as on Windows.
struct AnyCase<'a>(&'a Files);

impl Applier for AnyCase<'_> {
    fn current(&self, t: &Target) -> std::result::Result<Option<String>, String> {
        let map = self.0.map.lock().unwrap();
        let found = map.iter().find(|(k, _)| k.id.eq_ignore_ascii_case(&t.id));
        Ok(found.map(|(_, v)| v.clone()))
    }
    fn apply(&self, t: &Target, content: Option<&str>) -> std::result::Result<(), String> {
        self.0.apply(t, content)
    }
    fn rename(&self, from: &Target, to: &Target) -> std::result::Result<(), String> {
        self.0.rename(from, to)
    }
}

#[test]
fn a_change_of_letter_case_is_undone() {
    let bed = Bed::new();
    let (lower, upper) = (note("a.md"), note("A.md"));
    bed.files.put(&lower, Some("t"));
    let moved = bed.mv(&lower, &upper);
    let outcome = bed
        .journal
        .undo_change(moved, Origin::User, &AnyCase(&bed.files))
        .unwrap();
    assert!(outcome.conflicts.is_empty());
    assert_eq!(bed.text(&lower), "t");
    assert_eq!(bed.files.read(&upper), None);
}

#[test]
fn a_moved_container_carries_what_is_inside() {
    let mut bed = Bed::new();
    bed.journal = Journal::open(&bed.dir.path().join("data/folders.db"))
        .unwrap()
        .with_container("folder", '/');
    let (old, new) = (note("ideas/x.md"), note("plans/x.md"));
    let near = note("ideas-old/x.md");
    bed.files.put(&old, Some("t\n"));
    bed.files.put(&near, Some("n\n"));
    let edit = bed.edit(None, &old, Some("t\n1\n"), None);
    bed.edit(None, &near, Some("n\n1\n"), None);

    // The app moves the folder: one record, and the files inside follow.
    let moved = bed
        .journal
        .record_move(
            None,
            Origin::User,
            &Target::new("folder", "ideas"),
            &Target::new("folder", "plans"),
            "rename",
        )
        .unwrap();
    bed.files.put(&old, None);
    bed.files.put(&new, Some("t\n1\n"));
    bed.edit(None, &new, Some("t\n1\n2\n"), None);

    assert_eq!(bed.contents(&new), [some("t\n1\n2\n"), some("t\n1\n")]);
    assert!(bed.contents(&old).is_empty());
    assert_eq!(bed.contents(&near), [some("n\n1\n")]);

    // An edit from before the move is undone at the new place, keeping the later edit.
    bed.undo(edit);
    assert_eq!(bed.text(&new), "t\n2\n");
    assert_eq!(bed.files.read(&old), None);
    assert_eq!(bed.row(moved).undone_by, None);
}

#[test]
fn many_are_recorded_together_and_texts_are_read() {
    let bed = Bed::new();
    let request = bed.request("import");
    let change = |id: &str, after: &str, request| NewChange {
        request,
        origin: Origin::AppAi,
        target: note(id),
        before: None,
        after: some(after),
        label: format!("add {id}"),
        depends_on: None,
    };
    let ids = bed
        .journal
        .record_many(vec![
            change("a.md", "1", Some(request)),
            change("b.md", "2", Some(request)),
        ])
        .unwrap();
    assert_eq!(ids.len(), 2);
    assert_eq!(bed.journal.texts(ids[1]).unwrap(), (None, some("2")));

    // One bad row and none is kept.
    let bad = bed.journal.record_many(vec![
        change("c.md", "3", Some(request)),
        change("d.md", "4", Some(RequestId(9999))),
    ]);
    assert!(bad.is_err());
    assert!(bed.contents(&note("c.md")).is_empty());
}

#[test]
fn origins_name_the_agent_and_older_rows_still_say_who() {
    let bed = Bed::new();
    let a = Target::new("note", "a.md");
    bed.edit(None, &a, Some("x"), None);
    for (stored, origin) in [
        ("franziska", Origin::Agent(AgentName::new("Franziska"))),
        ("agent", Origin::Agent(AgentName::default())),
        ("agent:codex", Origin::Agent(AgentName::new("codex"))),
        ("app_ai", Origin::AppAi),
        ("user", Origin::User),
    ] {
        bed.sql(&format!("UPDATE changes SET origin = '{stored}'"));
        let rows = bed.journal.list(Filter::default()).unwrap();
        assert_eq!(rows[0].origin, origin);
    }
}

#[test]
fn a_renamed_setting_keeps_its_history() {
    let bed = Bed::new();
    let old = Target::new("setting", "old_name");
    let all = Target::new("setting", "all");
    bed.edit(None, &old, Some("true"), None);
    bed.edit(
        None,
        &all,
        Some(r#"{"old_name":true,"text":"old_name"}"#),
        None,
    );
    for _ in 0..2 {
        bed.journal
            .rename_setting("setting", "old_name", "new_name")
            .unwrap();
    }
    let rows = bed.journal.list(Filter::default()).unwrap();
    assert_eq!(rows[1].target.id, "new_name");
    assert_eq!(
        bed.journal.texts(rows[0].id).unwrap().1.as_deref(),
        Some(r#"{"new_name":true,"text":"old_name"}"#)
    );
}
