//! `models.json` and `history.jsonl`. Every operation locks, re-reads, and writes atomically.
//! The file is held as JSON so fields a newer library added survive.
use std::fs::{self, File};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use super::{Error, Need, ProviderId, Resolved, Result, TaskSpec};

pub(super) const BUILTIN: [(&str, &str); 3] = [
    ("quick", "Quick"),
    ("standard", "Standard"),
    ("deep", "Deep"),
];
pub(super) const OLLAMA_URL: &str = "http://127.0.0.1:11434";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct Change {
    /// `preset:<id>`, `task:<id>` (its preset choice) or `provider:<id>`.
    pub target: String,
    pub before: Value,
    pub after: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct Entry {
    pub id: String,
    pub at: String,
    pub app: String,
    pub what: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub undoes: Option<String>,
    pub changes: Vec<Change>,
}

fn io(what: &str, e: std::io::Error) -> Error {
    Error::Config(format!("Could not {what}: {e}"))
}

pub(super) struct Store {
    dir: PathBuf,
}

/// Holds `models.lock` until dropped.
pub(super) struct Locked {
    dir: PathBuf,
    _lock: File,
}

impl Store {
    pub fn new(shared: &Path) -> Self {
        Self {
            dir: shared.join("models"),
        }
    }

    pub fn lock(&self) -> Result<Locked> {
        fs::create_dir_all(&self.dir).map_err(|e| io("create the settings folder", e))?;
        let lock = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(self.dir.join("models.lock"))
            .map_err(|e| io("open the lock file", e))?;
        lock.lock().map_err(|e| io("lock the settings", e))?;
        Ok(Locked {
            dir: self.dir.clone(),
            _lock: lock,
        })
    }

    /// The current file, or the starting one when there is none yet.
    pub fn read(&self) -> Result<Value> {
        self.lock()?.read()
    }
}

impl Locked {
    pub fn read(&self) -> Result<Value> {
        let path = self.dir.join("models.json");
        let doc = match fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .map_err(|e| Error::Config(format!("{} could not be read: {e}", path.display())))?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => json!({"version": 1}),
            Err(e) => return Err(io("read the settings", e)),
        };
        complete(doc)
            .ok_or_else(|| Error::Config(format!("{} has an unexpected form.", path.display())))
    }

    pub fn write(&self, doc: &Value) -> Result<()> {
        let mut bytes = serde_json::to_vec_pretty(doc)
            .map_err(|e| Error::Config(format!("Could not encode the settings: {e}")))?;
        bytes.push(b'\n');
        let temp = self.dir.join("models.json.tmp");
        let mut file = File::create(&temp).map_err(|e| io("write the settings", e))?;
        file.write_all(&bytes)
            .and_then(|()| file.sync_all())
            .map_err(|e| io("write the settings", e))?;
        drop(file);
        let target = self.dir.join("models.json");
        // A scanner can hold the old file open for a moment on Windows.
        let mut tries = 0;
        loop {
            match fs::rename(&temp, &target) {
                Ok(()) => return Ok(()),
                Err(_) if tries < 20 => {
                    tries += 1;
                    std::thread::sleep(Duration::from_millis(25));
                }
                Err(e) => return Err(io("replace the settings", e)),
            }
        }
    }

    pub fn history(&self) -> Result<Vec<Entry>> {
        let text = match fs::read_to_string(self.dir.join("history.jsonl")) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(io("read the history", e)),
        };
        text.lines()
            .filter(|l| !l.trim().is_empty())
            .map(|l| {
                serde_json::from_str(l)
                    .map_err(|e| Error::Config(format!("The history could not be read: {e}")))
            })
            .collect()
    }

    /// Sets each target to its new value, saves, and logs what differed. Returns the id of the
    /// history line, or `None` when nothing differed.
    pub fn apply(
        &self,
        app: &str,
        what: &str,
        undoes: Option<String>,
        mut doc: Value,
        wanted: Vec<(String, Value)>,
    ) -> Result<Option<String>> {
        let mut changes = Vec::new();
        for (target, after) in wanted {
            let before = target_value(&doc, &target);
            if before != after {
                set_target(&mut doc, &target, after.clone())?;
                changes.push(Change {
                    target,
                    before,
                    after,
                });
            }
        }
        if changes.is_empty() {
            return Ok(None);
        }
        self.write(&doc)?;
        let (at, id) = stamp();
        let entry = Entry {
            id: id.clone(),
            at,
            app: app.to_string(),
            what: what.to_string(),
            undoes,
            changes,
        };
        let mut line = serde_json::to_string(&entry)
            .map_err(|e| Error::Config(format!("Could not encode the history: {e}")))?;
        line.push('\n');
        File::options()
            .create(true)
            .append(true)
            .open(self.dir.join("history.jsonl"))
            .and_then(|mut f| f.write_all(line.as_bytes()))
            .map_err(|e| io("write the history", e))?;
        Ok(Some(id))
    }
}

/// Adds the sections and builtin presets a file lacks. `None` when a section has the wrong type.
fn complete(mut doc: Value) -> Option<Value> {
    let root = doc.as_object_mut()?;
    root.entry("version").or_insert(json!(1));
    let providers = root
        .entry("providers")
        .or_insert_with(|| json!({}))
        .as_object_mut()?;
    for (id, start) in [
        ("claude", json!({"program": null})),
        ("openrouter", json!({})),
        ("ollama", json!({"base_url": OLLAMA_URL})),
    ] {
        providers.entry(id).or_insert(start).as_object()?;
    }
    let presets = root
        .entry("presets")
        .or_insert_with(|| json!([]))
        .as_array_mut()?;
    for (index, (id, name)) in BUILTIN.into_iter().enumerate() {
        if !presets.iter().any(|p| p["id"] == id) {
            presets.insert(
                index.min(presets.len()),
                json!({"id": id, "name": name, "builtin": true,
                       "provider": null, "model": null, "reasoning": null}),
            );
        }
    }
    let tasks = root
        .entry("tasks")
        .or_insert_with(|| json!({}))
        .as_object()?;
    tasks.values().all(Value::is_object).then_some(())?;
    Some(doc)
}

pub(super) fn presets(doc: &Value) -> &[Value] {
    doc["presets"].as_array().map_or(&[], Vec::as_slice)
}

pub(super) fn preset<'a>(doc: &'a Value, id: &str) -> Option<&'a Value> {
    presets(doc).iter().find(|p| p["id"] == id)
}

pub(super) fn tasks(doc: &Value) -> Option<&Map<String, Value>> {
    doc["tasks"].as_object()
}

pub(super) fn target_value(doc: &Value, target: &str) -> Value {
    match target.split_once(':') {
        Some(("preset", id)) => preset(doc, id).cloned().unwrap_or(Value::Null),
        Some(("task", id)) => doc["tasks"][id]["preset"].clone(),
        Some(("provider", id)) => doc["providers"][id].clone(),
        _ => Value::Null,
    }
}

fn set_target(doc: &mut Value, target: &str, value: Value) -> Result<()> {
    let bad = || Error::Conflict("That setting no longer exists.".into());
    match target.split_once(':') {
        Some(("preset", id)) => {
            let list = doc["presets"].as_array_mut().ok_or_else(bad)?;
            match list.iter().position(|p| p["id"] == id) {
                Some(at) if value.is_null() => {
                    list.remove(at);
                }
                Some(at) => list[at] = value,
                None => list.push(value),
            }
        }
        Some(("task", id)) => {
            let task = doc["tasks"]
                .get_mut(id)
                .and_then(Value::as_object_mut)
                .ok_or_else(bad)?;
            task.insert("preset".into(), value);
        }
        Some(("provider", id)) => {
            doc["providers"]
                .as_object_mut()
                .ok_or_else(bad)?
                .insert(id.to_string(), value);
        }
        _ => return Err(bad()),
    }
    Ok(())
}

/// Returns whether anything changed.
pub(super) fn register(doc: &mut Value, app: &str, specs: &[TaskSpec]) -> Result<bool> {
    let mut changed = false;
    for spec in specs {
        if !BUILTIN.iter().any(|(id, _)| *id == spec.starts_at) {
            return Err(Error::Config(format!(
                "The task {} must start at quick, standard or deep.",
                spec.id
            )));
        }
        let old = doc["tasks"].get(&spec.id).cloned();
        let mut task = old
            .as_ref()
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        let kept = task
            .get("preset")
            .and_then(Value::as_str)
            .filter(|p| preset(doc, p).is_some())
            .unwrap_or(&spec.starts_at)
            .to_string();
        for (key, value) in [
            ("app", json!(app)),
            ("name", json!(spec.name)),
            ("description", json!(spec.description)),
            ("starts_at", json!(spec.starts_at)),
            ("needs", json!(spec.needs)),
            ("preset", json!(kept)),
        ] {
            task.insert(key.into(), value);
        }
        let task = Value::Object(task);
        if old.as_ref() != Some(&task) {
            changed = true;
            if let Some(all) = doc["tasks"].as_object_mut() {
                all.insert(spec.id.clone(), task);
            }
        }
    }
    Ok(changed)
}

pub(super) fn provider_id(value: &str) -> Result<ProviderId> {
    serde_json::from_value(json!(value))
        .map_err(|_| Error::Config(format!("Unknown provider: {value}.")))
}

pub(super) fn needs(doc: &Value, task: &str) -> Vec<Need> {
    doc["tasks"][task]["needs"]
        .as_array()
        .map(|list| {
            list.iter()
                .filter_map(|n| serde_json::from_value(n.clone()).ok())
                .collect()
        })
        .unwrap_or_default()
}

/// The provider, model and reasoning of one preset. `label` names what has no model.
pub(super) fn resolve_preset(doc: &Value, id: &str, label: &str) -> Result<Resolved> {
    let found =
        preset(doc, id).ok_or_else(|| Error::Config(format!("The preset {id} does not exist.")))?;
    let text = |key: &str| found[key].as_str().filter(|s| !s.is_empty());
    let (Some(provider), Some(model)) = (text("provider"), text("model")) else {
        return Err(Error::NoModel(label.to_string()));
    };
    Ok(Resolved {
        preset: id.to_string(),
        provider: provider_id(provider)?,
        model: model.to_string(),
        reasoning: text("reasoning").map(str::to_string),
    })
}

pub(super) fn resolve(doc: &Value, task: &str, preset_override: Option<&str>) -> Result<Resolved> {
    let found = tasks(doc)
        .and_then(|t| t.get(task))
        .ok_or_else(|| Error::Config(format!("The task {task} is not registered.")))?;
    let label = found["name"].as_str().unwrap_or(task);
    let id = preset_override
        .or_else(|| found["preset"].as_str())
        .ok_or_else(|| Error::NoModel(label.to_string()))?;
    resolve_preset(doc, id, label)
}

/// Lower case letters and digits joined by `-`, made unique with `-2`, `-3`.
pub(super) fn slug(doc: &Value, name: &str) -> String {
    let base = name
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    let base = if base.is_empty() {
        "preset".to_string()
    } else {
        base
    };
    let mut id = base.clone();
    let mut n = 2;
    while preset(doc, &id).is_some() {
        id = format!("{base}-{n}");
        n += 1;
    }
    id
}

/// The time now as RFC 3339 UTC, and a unique history id.
fn stamp() -> (String, String) {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let id = format!(
        "{:x}-{:x}-{:x}",
        now.as_nanos(),
        std::process::id(),
        COUNT.fetch_add(1, Ordering::Relaxed)
    );
    (rfc3339(now.as_secs()), id)
}

fn rfc3339(secs: u64) -> String {
    let (day, rest) = (secs / 86_400, secs % 86_400);
    // Howard Hinnant's civil-from-days, for dates after 1970.
    let z = day + 719_468;
    let era = z / 146_097;
    let doe = z % 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + u64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rest / 3600,
        rest % 3600 / 60,
        rest % 60
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn formats_time() {
        assert_eq!(super::rfc3339(0), "1970-01-01T00:00:00Z");
        assert_eq!(super::rfc3339(1_709_164_800), "2024-02-29T00:00:00Z");
        assert_eq!(super::rfc3339(1_798_761_599), "2026-12-31T23:59:59Z");
    }
}
