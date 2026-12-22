//! Three-way merge of a later edit (`current`) with the undo of an earlier one (`base` to `wanted`).
//!
//! Lines: diff3 as in git or `diffy` reports a conflict when a removed line touches an added one,
//! which is the normal case when one of several appended lines is undone. Here `similar` finds the
//! two sets of edits and only edits that overlap in `base` conflict.
use std::collections::BTreeSet;

use serde_json::{Map, Value};
use similar::{Algorithm, DiffTag, capture_diff_slices};

/// The merged content. With `conflict`, the clashing places hold the wanted side and every other
/// later edit is still kept.
pub(super) struct Merged {
    pub text: String,
    pub conflict: bool,
}

/// Replace `base[start..end]` with `new`.
#[derive(Debug, Clone, PartialEq)]
struct Edit<'a> {
    start: usize,
    end: usize,
    new: Vec<&'a str>,
}

impl Edit<'_> {
    fn is_insert(&self) -> bool {
        self.start == self.end
    }

    fn is_delete(&self) -> bool {
        self.new.is_empty()
    }
}

/// Split without line ends; a final newline shows as a last empty line.
fn split(text: &str) -> Vec<&str> {
    text.split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .collect()
}

fn edits<'a>(base: &[&'a str], other: &[&'a str]) -> Vec<Edit<'a>> {
    capture_diff_slices(Algorithm::Myers, base, other)
        .iter()
        .filter(|op| op.tag() != DiffTag::Equal)
        .map(|op| Edit {
            start: op.old_range().start,
            end: op.old_range().end,
            new: other[op.new_range()].to_vec(),
        })
        .collect()
}

/// Every position an insertion or deletion can take with the same result, without passing `lo` or
/// `hi`. Repeated lines (blank ones above all) make the diff's choice arbitrary.
fn slides<'a>(base: &[&'a str], edit: &Edit<'a>, lo: usize, hi: usize) -> Vec<Edit<'a>> {
    let mut out = vec![edit.clone()];
    if !edit.is_insert() && !edit.is_delete() {
        return out;
    }
    for down in [true, false] {
        let mut e = edit.clone();
        loop {
            if down {
                if e.end >= hi {
                    break;
                }
                if e.is_insert() {
                    if e.new.first() != Some(&base[e.start]) {
                        break;
                    }
                    e.new.rotate_left(1);
                } else if base[e.start] != base[e.end] {
                    break;
                }
                e.start += 1;
                e.end += 1;
            } else {
                if e.start <= lo {
                    break;
                }
                if e.is_insert() {
                    if e.new.last() != Some(&base[e.start - 1]) {
                        break;
                    }
                    e.new.rotate_right(1);
                } else if base[e.start - 1] != base[e.end - 1] {
                    break;
                }
                e.start -= 1;
                e.end -= 1;
            }
            out.push(e.clone());
        }
    }
    out
}

/// Edits that touch only at a boundary do not clash, and two removals never do.
fn clash(a: &Edit, b: &Edit) -> bool {
    if a == b || (a.is_delete() && b.is_delete()) {
        return false;
    }
    match (a.is_insert(), b.is_insert()) {
        (true, true) => false,
        (true, false) => b.start < a.start && a.start < b.end,
        (false, true) => a.start < b.start && b.start < a.end,
        (false, false) => a.start < b.end && b.start < a.end,
    }
}

pub(super) fn lines(base: &str, current: &str, wanted: &str) -> Merged {
    let b = split(base);
    let c = split(current);
    let w = split(wanted);
    let mut ours = edits(&b, &c);
    let mut theirs = edits(&b, &w);
    let mut conflict = false;
    let mut dropped = vec![false; ours.len()];

    for i in 0..theirs.len() {
        let lo = if i == 0 { 0 } else { theirs[i - 1].end };
        let hi = theirs.get(i + 1).map_or(b.len(), |e| e.start);
        let options = slides(&b, &theirs[i], lo, hi);
        // The same edit on both sides is applied once.
        if let Some(j) = (0..ours.len()).find(|&j| !dropped[j] && options.contains(&ours[j])) {
            theirs[i] = ours[j].clone();
            dropped[j] = true;
            continue;
        }
        let free = options.iter().find(|t| {
            ours.iter()
                .zip(&dropped)
                .all(|(o, gone)| *gone || !clash(t, o))
        });
        match free {
            Some(t) => theirs[i] = t.clone(),
            None => {
                conflict = true;
                for (j, o) in ours.iter().enumerate() {
                    if clash(&theirs[i], o) {
                        dropped[j] = true;
                    }
                }
            }
        }
    }

    let mut all: Vec<(Edit, u8)> = theirs.drain(..).map(|e| (e, 0)).collect();
    all.extend(
        ours.drain(..)
            .zip(dropped)
            .filter(|(_, gone)| !gone)
            .map(|(e, _)| (e, 1)),
    );
    // At one position insertions go before the replaced block, and restored lines before newer ones.
    all.sort_by_key(|(e, side)| (e.start, !e.is_insert(), *side));

    let mut out: Vec<&str> = Vec::new();
    let mut done = 0;
    for (e, _) in all {
        if e.start > done {
            out.extend(&b[done..e.start]);
            done = e.start;
        }
        out.extend(&e.new);
        done = done.max(e.end);
    }
    out.extend(&b[done..]);
    let end = if current.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    Merged {
        text: out.join(end),
        conflict,
    }
}

/// Key by key on JSON objects. `None` when one of the three is not an object.
pub(super) fn fields(base: &str, current: &str, wanted: &str) -> Option<Merged> {
    let parse = |s: &str| serde_json::from_str::<Map<String, Value>>(s).ok();
    let (b, c, w) = (parse(base)?, parse(current)?, parse(wanted)?);
    let mut out = Map::new();
    let mut conflict = false;
    let keys: BTreeSet<&String> = b.keys().chain(c.keys()).chain(w.keys()).collect();
    for key in keys {
        let (bv, cv, wv) = (b.get(key), c.get(key), w.get(key));
        let keep = if wv == bv {
            cv
        } else {
            conflict |= cv != bv && cv != wv;
            wv
        };
        if let Some(value) = keep {
            out.insert(key.clone(), value.clone());
        }
    }
    let out = Value::Object(out);
    let text = if current.contains('\n') {
        format!("{out:#}")
    } else {
        out.to_string()
    };
    Some(Merged { text, conflict })
}

/// As `fields`, but a top-level list of objects that each carry a text `id` is merged item by
/// item: an item added later stays when an earlier one is taken back. Items keep the current
/// order; one the undo brings back goes to the end. `None` when one of the three is not an object.
pub(super) fn items(base: &str, current: &str, wanted: &str) -> Option<Merged> {
    let parse = |s: &str| serde_json::from_str::<Map<String, Value>>(s).ok();
    let (b, c, w) = (parse(base)?, parse(current)?, parse(wanted)?);
    let mut out = Map::new();
    let mut conflict = false;
    let keys: BTreeSet<&String> = b.keys().chain(c.keys()).chain(w.keys()).collect();
    for key in keys {
        let (bv, cv, wv) = (b.get(key), c.get(key), w.get(key));
        if let (Some(bl), Some(cl), Some(wl)) = (by_id(bv), by_id(cv), by_id(wv))
            && [bv, cv, wv].iter().any(|v| v.is_some())
        {
            let mut merged = Vec::new();
            let ids = cl.iter().map(|(id, _)| *id);
            let back = wl
                .iter()
                .map(|(id, _)| *id)
                .filter(|id| find(&cl, id).is_none());
            for id in ids.chain(back) {
                let (bi, ci, wi) = (find(&bl, id), find(&cl, id), find(&wl, id));
                let keep = if wi == bi {
                    ci
                } else {
                    conflict |= ci != bi && ci != wi;
                    wi
                };
                if let Some(item) = keep {
                    merged.push(item.clone());
                }
            }
            out.insert(key.clone(), Value::Array(merged));
            continue;
        }
        let keep = if wv == bv {
            cv
        } else {
            conflict |= cv != bv && cv != wv;
            wv
        };
        if let Some(value) = keep {
            out.insert(key.clone(), value.clone());
        }
    }
    let out = Value::Object(out);
    let text = if current.contains('\n') {
        format!("{out:#}")
    } else {
        out.to_string()
    };
    Some(Merged { text, conflict })
}

fn find<'a>(list: &[(&str, &'a Value)], id: &str) -> Option<&'a Value> {
    list.iter().find(|(i, _)| *i == id).map(|(_, v)| *v)
}

/// The items of a list with their ids; a missing list is empty. `None` when it is anything else.
fn by_id(value: Option<&Value>) -> Option<Vec<(&str, &Value)>> {
    match value {
        None => Some(Vec::new()),
        Some(Value::Array(list)) => list
            .iter()
            .map(|item| Some((item.get("id")?.as_str()?, item)))
            .collect(),
        Some(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clean(base: &str, current: &str, wanted: &str) -> String {
        let m = lines(base, current, wanted);
        assert!(!m.conflict, "unexpected conflict: {:?}", m.text);
        m.text
    }

    #[test]
    fn removal_next_to_an_addition_is_clean() {
        // Without a final newline, with CRLF, and with blank lines between blocks.
        assert_eq!(clean("t\n1\n2", "t\n1\n2\n3", "t\n1"), "t\n1\n3");
        assert_eq!(
            clean("t\r\n1\r\n", "t\r\n1\r\n2\r\n", "t\r\n"),
            "t\r\n2\r\n"
        );
        assert_eq!(clean("T\n\nP1\n", "T\n\nP1\n\nP2\n", "T\n"), "T\n\nP2\n");
        assert_eq!(clean("a\nb\n", "x\na\nb\n", "a\n"), "x\na\n");
        assert_eq!(clean("a\nb\nc\n", "a\nb\nx\nc\n", "a\nc\n"), "a\nx\nc\n");
    }

    #[test]
    fn same_edit_once_and_overlap_conflicts() {
        assert_eq!(clean("a\nb\n", "a\n", "a\n"), "a\n");
        let m = lines("a\nb\nc\n", "a\nmine\nc\nlater\n", "a\nold\nc\n");
        assert!(m.conflict);
        assert_eq!(m.text, "a\nold\nc\nlater\n");
    }

    #[test]
    fn fields_merge_key_by_key() {
        let m = fields(r#"{"a":2,"b":1}"#, r#"{"a":2,"b":5}"#, r#"{"a":1,"b":1}"#).unwrap();
        assert!(!m.conflict);
        assert_eq!(m.text, r#"{"a":1,"b":5}"#);
        assert!(
            fields(r#"{"a":2}"#, r#"{"a":3}"#, r#"{"a":1}"#)
                .unwrap()
                .conflict
        );
        assert!(fields("[]", "{}", "{}").is_none());
    }

    #[test]
    fn items_merge_by_id() {
        let n = |ids: &[&str]| {
            let list: Vec<String> = ids
                .iter()
                .map(|i| format!(r#"{{"id":"{i}","x":0}}"#))
                .collect();
            format!(r#"{{"nodes":[{}]}}"#, list.join(","))
        };
        // Add b, then c, then take b back: c stays.
        let m = items(&n(&["a", "b"]), &n(&["a", "b", "c"]), &n(&["a"])).unwrap();
        assert!(!m.conflict);
        assert_eq!(m.text, n(&["a", "c"]));
        // Bring back a removed one while another was added: it goes to the end.
        let m = items(&n(&["a"]), &n(&["a", "c"]), &n(&["a", "b"])).unwrap();
        assert_eq!(m.text, n(&["a", "c", "b"]));
        // The same item changed on both sides conflicts; a list appearing for the first time does not.
        let moved = r#"{"nodes":[{"id":"a","x":9}]}"#;
        let other = r#"{"nodes":[{"id":"a","x":5}]}"#;
        assert!(items(&n(&["a"]), moved, other).unwrap().conflict);
        let m = items(r#"{}"#, r#"{"edges":[{"id":"e"}]}"#, r#"{}"#).unwrap();
        assert_eq!(m.text, r#"{"edges":[{"id":"e"}]}"#);
        assert!(items("[]", "{}", "{}").is_none());
    }
}
