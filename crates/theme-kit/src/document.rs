//! Editing a settings or preset file in place: only the keys that change are touched, so comments,
//! unknown keys and formatting stay as they were.

use crate::model::{
    MODES, ModeBlock, OLD_KEYS, SCHEMA_VERSION, SEED_KEYS, SchemaTooNew, Settings, Values, check_schema, outdated,
    upgraded,
};
use serde_json::Value as Json;
use toml_edit::{Array, DocumentMut, Item, RawString, Table, TableLike, Value};

const SETTINGS: &str = "settings";

/// Parse a file for reading. The error is a message for the user.
pub fn read(text: &str) -> Result<Values, String> {
    Ok(values_of(parse(text)?.as_table()))
}

fn parse(text: &str) -> Result<DocumentMut, String> {
    text.parse::<DocumentMut>().map_err(|e| e.to_string().trim_end().to_string())
}

fn values_of(table: &dyn TableLike) -> Values {
    table.iter().map(|(key, item)| (key.to_string(), json_of(item))).collect()
}

fn json_of(item: &Item) -> Json {
    if let Some(table) = item.as_table_like() {
        return Json::Object(values_of(table));
    }
    match item {
        Item::Value(value) => json_of_value(value),
        Item::ArrayOfTables(tables) => tables.iter().map(|t| Json::Object(values_of(t))).collect(),
        _ => Json::Null,
    }
}

fn json_of_value(value: &Value) -> Json {
    match value {
        Value::String(v) => v.value().as_str().into(),
        Value::Integer(v) => (*v.value()).into(),
        Value::Float(v) => (*v.value()).into(),
        Value::Boolean(v) => (*v.value()).into(),
        Value::Datetime(_) => Json::Null, // no setting is a date
        Value::Array(items) => items.iter().map(json_of_value).collect(),
        Value::InlineTable(table) => Json::Object(values_of(table)),
    }
}

/// A setting as TOML: a string or a whole number.
fn toml_of(value: &Json) -> Value {
    value.as_i64().map_or_else(|| value.as_str().unwrap_or_default().into(), Value::from)
}

pub enum OpenError {
    Syntax(String),
    TooNew(SchemaTooNew),
}

/// A file open for editing.
pub struct Document {
    doc: DocumentMut,
    /// Comments whose place is gone; they go to the end of the file.
    orphans: String,
}

impl Document {
    /// Parse for editing and bring an older schema up to date. `place` names the file in messages.
    pub fn open(text: &str, place: &str) -> Result<Document, OpenError> {
        let doc = parse(&with_current_schema_ref(text)).map_err(OpenError::Syntax)?;
        let data = values_of(doc.as_table());
        check_schema(&data, place, &mut Vec::new()).map_err(OpenError::TooNew)?;
        let mut out = Document { doc, orphans: String::new() };
        if outdated(&data) {
            if let Some(Json::Object(settings)) = data.get(SETTINGS)
                && let Some(table) = out.doc[SETTINGS].as_table_like_mut()
            {
                for key in OLD_KEYS {
                    out.orphans += &remove(table, key);
                }
                for (key, value) in upgraded(settings) {
                    set(table, &key, toml_of(&value));
                }
            }
            out.set("schema", SCHEMA_VERSION);
        }
        Ok(out)
    }

    /// The file's text, with `\n` line ends.
    pub fn text(mut self) -> String {
        if !self.orphans.is_empty() {
            let mut end = self.doc.trailing().as_str().unwrap_or_default().to_string();
            if !end.is_empty() && !end.ends_with('\n') {
                end.push('\n');
            }
            self.doc.set_trailing(end + &self.orphans);
        }
        self.doc.to_string()
    }

    /// Set a top-level key.
    pub fn set(&mut self, key: &str, value: impl Into<Value>) {
        set(self.doc.as_table_mut(), key, value.into());
    }

    /// Remove a top-level key.
    pub fn remove(&mut self, key: &str) {
        self.orphans += &remove(self.doc.as_table_mut(), key);
    }

    pub fn palette(&self) -> Vec<String> {
        let colors = self.doc.get("palette").and_then(Item::as_array);
        colors.into_iter().flatten().filter_map(Value::as_str).map(str::to_lowercase).collect()
    }

    pub fn set_palette(&mut self, colors: Vec<String>) {
        self.set("palette", colors.into_iter().collect::<Array>());
    }

    pub fn set_own_colors(&mut self, keys: &[String]) {
        if keys.is_empty() {
            self.remove("own_colors");
        } else {
            self.set("own_colors", keys.iter().map(String::as_str).collect::<Array>());
        }
    }

    /// Set settings in `[settings]`; null removes one. A seed set here applies in every mode, so any
    /// per-mode value of that seed is removed. False when `settings` is not a table.
    #[must_use]
    pub fn set_values(&mut self, changes: &Values) -> bool {
        self.edit_settings(changes, |table| {
            let seeds = changes.keys().filter(|key| SEED_KEYS.contains(&key.as_str()));
            seeds.flat_map(|key| MODES.map(|mode| remove_seed(table, mode, key))).collect()
        })
    }

    /// Set settings and replace the per-mode extras. False when `settings` is not a table.
    #[must_use]
    pub fn set_look(&mut self, look: &Settings) -> bool {
        self.edit_settings(&look.values, |table| MODES.map(|mode| set_mode(table, mode, look.modes.get(mode))).concat())
    }

    /// `then` returns the comments whose place is gone.
    fn edit_settings(&mut self, changes: &Values, then: impl FnOnce(&mut dyn TableLike) -> String) -> bool {
        let Some(table) = settings_of(&mut self.doc) else { return false };
        let mut homeless = String::new();
        for (key, value) in changes {
            if value.is_null() {
                homeless += &remove(table, key);
            } else {
                set(table, key, toml_of(value));
            }
        }
        self.orphans += &then(table);
        if table.is_empty() {
            self.remove(SETTINGS); // with the comments in it
        } else {
            self.orphans += &homeless;
        }
        true
    }
}

/// An editor's schema line for schema 1 or 2 names the current one instead.
fn with_current_schema_ref(text: &str) -> String {
    let (first, rest) = text.split_at(text.find('\n').unwrap_or(text.len()));
    if first.starts_with("#:schema ") {
        for old in [".v1.schema", ".v2.schema"] {
            if let Some((before, after)) = first.rsplit_once(old) {
                return format!("{before}.v{SCHEMA_VERSION}.schema{after}{rest}");
            }
        }
    }
    text.to_string()
}

fn settings_of(doc: &mut DocumentMut) -> Option<&mut dyn TableLike> {
    if !doc.contains_key(SETTINGS) {
        doc.insert(SETTINGS, Item::Table(Table::new()));
    }
    doc[SETTINGS].as_table_like_mut()
}

/// Set a key; one that already has a value keeps its place and the comment behind it.
fn set(table: &mut dyn TableLike, key: &str, mut value: Value) {
    if let Some(Item::Value(old)) = table.get_mut(key) {
        *value.decor_mut() = old.decor().clone();
        *old = value;
    } else {
        table.insert(key, Item::Value(value));
    }
}

fn remove_seed(settings: &mut dyn TableLike, mode: &str, key: &str) -> String {
    let mut orphans = String::new();
    let Some(block) = settings.get_mut(mode).and_then(Item::as_table_like_mut) else { return orphans };
    let Some(seeds) = block.get_mut("seeds").and_then(Item::as_table_like_mut) else { return orphans };
    remove(seeds, key);
    if seeds.is_empty() {
        orphans += &remove(block, "seeds");
        if block.is_empty() {
            orphans += &remove(settings, mode);
        }
    }
    orphans
}

/// Make a mode's table hold exactly these extras.
fn set_mode(settings: &mut dyn TableLike, mode: &str, block: &ModeBlock) -> String {
    if block.is_empty() {
        return remove(settings, mode);
    }
    if settings.get(mode).is_none_or(|item| !item.is_table_like()) {
        let mut table = Table::new();
        table.set_implicit(true); // no `[settings.light]` line of its own
        settings.insert(mode, Item::Table(table));
    }
    let Some(table) = settings.get_mut(mode).and_then(Item::as_table_like_mut) else { return String::new() };
    set_colors(table, "seeds", &block.seeds) + &set_colors(table, "roles", &block.roles)
}

/// Make the table `part` hold exactly these colors.
fn set_colors(block: &mut dyn TableLike, part: &str, colors: &Values) -> String {
    if colors.is_empty() {
        return remove(block, part);
    }
    if block.get(part).is_none_or(|item| !item.is_table_like()) {
        block.insert(part, Item::Table(Table::new()));
    }
    let Some(table) = block.get_mut(part).and_then(Item::as_table_like_mut) else { return String::new() };
    let gone: Vec<String> = table.iter().map(|(k, _)| k.to_string()).filter(|k| !colors.contains_key(k)).collect();
    for (key, value) in colors {
        set(table, key, toml_of(value));
    }
    gone.iter().map(|key| remove(table, key)).collect()
}

/// Remove a key. The comment lines above it stay: they move to the next key, or behind the previous
/// one. Returns them when there is neither.
fn remove(table: &mut dyn TableLike, key: &str) -> String {
    let siblings: Vec<String> = table.iter().filter(|(_, item)| item.is_value()).map(|(k, _)| k.to_string()).collect();
    let mut comments = table.key(key).map(|k| comments_in(k.leaf_decor().prefix())).unwrap_or_default();
    let Some(item) = table.remove(key) else { return String::new() };
    let value = match item {
        Item::Value(value) => value,
        other => {
            header_comments(&other, &mut comments);
            return comments;
        }
    };
    // Comment lines an earlier removal left behind this value.
    if let Some((_, below)) = value.decor().suffix().and_then(RawString::as_str).and_then(|s| s.split_once('\n'))
        && !below.is_empty()
    {
        comments += &format!("{below}\n");
    }
    if comments.is_empty() {
        return comments;
    }
    let at = siblings.iter().position(|k| k == key).unwrap_or_default();
    if let Some(mut next) = siblings.get(at + 1).and_then(|k| table.key_mut(k)) {
        let decor = next.leaf_decor_mut();
        let own = decor.prefix().and_then(RawString::as_str).unwrap_or_default();
        let prefix = comments + own;
        decor.set_prefix(prefix);
    } else if let Some(previous) =
        at.checked_sub(1).and_then(|i| table.get_mut(&siblings[i])).and_then(Item::as_value_mut)
    {
        let decor = previous.decor_mut();
        let own = decor.suffix().and_then(RawString::as_str).unwrap_or_default();
        let suffix = format!("{own}\n{}", comments.trim_end_matches('\n'));
        decor.set_suffix(suffix);
    } else {
        return comments;
    }
    String::new()
}

fn comments_in(raw: Option<&RawString>) -> String {
    raw.and_then(RawString::as_str).filter(|s| s.contains('#')).unwrap_or_default().to_string()
}

/// The comment lines above the headers of a table and the tables in it.
fn header_comments(item: &Item, out: &mut String) {
    if let Item::Table(table) = item {
        *out += &comments_in(table.decor().prefix());
        for (_, inner) in table.iter() {
            header_comments(inner, out);
        }
    }
}
