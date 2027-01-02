//! Presets and an app's appearance on disk (DESIGN D1, D8 to D10, R8).
//!
//! Layout:
//! - presets folder (`AGENTIC_PRESETS_DIR`, default `%APPDATA%\Agentic\presets`): `*.toml`, one preset
//!   each, and `schema\*.json`. Any app, and the preset editor, may read and write it.
//! - app folder: `appearance.toml`, the app's own settings and its preset link.
//! - built-in presets and schemas are compiled into this crate.
//!
//! An app's look always comes from its own file, with one exception: while it keeps a preset in sync,
//! the preset's settings win, and a change made in the app is written to the preset too. No process
//! has to keep running for that: every app reads the preset file when it starts and watches it while
//! open. Colors in `own_colors` take no part in any of this: they are only ever the app's own.
//!
//! Readers never fail. Writers patch only the keys they change and refuse files they cannot safely
//! patch.

use crate::app::Manifest;
use crate::document::{self, Document, OpenError};
use crate::model::{
    Appearance, Look, MODES, Modes, Preset, SCHEMA_VERSION, SEED_KEYS, SETTING_KEYS, Settings, Source, Values,
    Warnings, defaults, is_preset_id, parse_appearance, parse_preset, parse_settings, quoted, setting_value,
};
use crate::render::{Rendered, render};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::ffi::OsStr;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread::sleep;
use std::time::Duration;
use std::{env, fs, process};

const APPEARANCE: &str = "appearance.toml";
const DEFAULT_PRESET_ID: &str = "glass-green";
/// Changes that can still be undone; a notification offers it for seconds only.
const UNDO_STEPS: usize = 50;

pub(crate) const BUNDLED_PRESETS: [(&str, &str); 3] = [
    ("glass-green", include_str!("../assets/presets/glass-green.toml")),
    ("graphite", include_str!("../assets/presets/graphite.toml")),
    ("tempo", include_str!("../assets/presets/tempo.toml")),
];
pub(crate) const BUNDLED_SCHEMAS: [(&str, &str); 2] = [
    ("appearance.v3.schema.json", include_str!("../assets/schema/appearance.v3.schema.json")),
    ("preset.v3.schema.json", include_str!("../assets/schema/preset.v3.schema.json")),
];

/// The message is written for the user.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The request itself is wrong: an unknown setting, a value out of range, a missing preset.
    #[error("{0}")]
    Invalid(String),
    /// The target file cannot be changed safely (does not parse, newer schema, keeps changing), or
    /// the change is not allowed (a built-in preset cannot be deleted).
    #[error("{0}")]
    Refused(String),
    #[error("Can't read or save the appearance settings: {0}")]
    Io(#[from] io::Error),
}

fn invalid<T>(message: impl Into<String>) -> Result<T, Error> {
    Err(Error::Invalid(message.into()))
}

fn roaming() -> PathBuf {
    let set = |key: &str| env::var_os(key).filter(|v| !v.is_empty()).map(PathBuf::from);
    set("APPDATA").unwrap_or_else(|| env::home_dir().unwrap_or_default().join("AppData").join("Roaming"))
}

fn presets_root() -> PathBuf {
    match env::var_os("AGENTIC_PRESETS_DIR") {
        Some(dir) if !dir.is_empty() => dir.into(),
        _ => roaming().join("Agentic").join("presets"),
    }
}

pub(crate) fn slugify(name: &str) -> String {
    let mut slug = String::new();
    for c in name.to_lowercase().chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            slug.push(c);
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    slug.truncate(48); // ASCII only
    let slug = slug.trim_end_matches('-');
    if slug.is_empty() { "preset".into() } else { slug.into() }
}

/// A missing file reads as empty.
fn read_or_empty(path: &Path) -> io::Result<Vec<u8>> {
    match fs::read(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(Vec::new()),
        other => other,
    }
}

/// UTF-8 with or without a byte order mark.
fn decode(raw: &[u8]) -> Result<&str, std::str::Utf8Error> {
    std::str::from_utf8(raw.strip_prefix(b"\xef\xbb\xbf").unwrap_or(raw))
}

/// Temp file in the same folder, fsync, then replace. Retries the replace for about a second when
/// another process (antivirus, indexer, an editor) holds the target.
pub(crate) fn write_atomic(path: &Path, text: impl AsRef<[u8]>) -> io::Result<()> {
    static COUNTER: AtomicU32 = AtomicU32::new(0);
    let folder = path.parent().unwrap_or(Path::new("."));
    fs::create_dir_all(folder)?;
    let name = path.file_name().and_then(OsStr::to_str).unwrap_or("file");
    let (tmp, mut file) = loop {
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let tmp = folder.join(format!(".{name}.{}-{n}.tmp", process::id()));
        match fs::File::create_new(&tmp) {
            Ok(file) => break (tmp, file),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {} // left by an earlier process with this id
            Err(e) => return Err(e),
        }
    };
    let result = file.write_all(text.as_ref()).and_then(|()| file.sync_all()).and_then(|()| {
        drop(file);
        replace(&tmp, path)
    });
    if result.is_err() {
        _ = fs::remove_file(&tmp);
    }
    result
}

fn replace(tmp: &Path, path: &Path) -> io::Result<()> {
    let mut delay = Duration::from_millis(10);
    for _ in 0..7 {
        match fs::rename(tmp, path) {
            Err(e) if is_held(&e) => sleep(delay),
            other => return other,
        }
        delay *= 2;
    }
    fs::rename(tmp, path)
}

fn is_held(e: &io::Error) -> bool {
    // ERROR_SHARING_VIOLATION and ERROR_LOCK_VIOLATION have no stable ErrorKind.
    e.kind() == ErrorKind::PermissionDenied || (cfg!(windows) && matches!(e.raw_os_error(), Some(32 | 33)))
}

/// A path as a `file:` URI, for the schema line editors read.
fn file_uri(path: &Path) -> String {
    let path = std::path::absolute(path).unwrap_or_else(|_| path.into());
    let text = path.to_string_lossy().replace('\\', "/");
    let mut out = String::from(if text.starts_with("//") {
        "file:"
    } else if text.starts_with('/') {
        "file://"
    } else {
        "file:///"
    });
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"/:_.-~".contains(&byte) {
            out.push(byte.into());
        } else {
            out += &format!("%{byte:02X}");
        }
    }
    out
}

fn checked(changes: &Values, allow_none: bool) -> Result<Values, Error> {
    let mut out = Values::new();
    for (key, value) in changes {
        if !SETTING_KEYS.contains(&key.as_str()) {
            return invalid(format!("unknown setting {}", quoted(key)));
        }
        if value.is_null() {
            if !allow_none {
                return invalid(format!("{key} needs a value"));
            }
            out.insert(key.clone(), Value::Null);
            continue;
        }
        let mut problems = Warnings::new();
        match setting_value(key, value, key, &mut problems) {
            Some(clean) => _ = out.insert(key.clone(), clean),
            None => return invalid(problems.join("; ")),
        }
    }
    Ok(out)
}

#[derive(Clone, Copy, PartialEq)]
enum FileKind {
    Preset,
    Appearance,
}

/// What an app shows and why.
#[derive(Clone, Debug)]
pub struct State {
    /// The app's own file.
    pub appearance: Appearance,
    /// The preset the app applied or syncs with, when it still exists.
    pub preset: Option<Preset>,
    /// The preset's settings win, and the app's changes go to the preset too.
    pub synced: bool,
    /// Not synced, and the settings differ from that preset's (without one, from the app's defaults).
    pub modified: bool,
    /// What is in effect: every setting has a value.
    pub values: Values,
    pub look: Look,
    /// Built-in ones first, then the user's by file name.
    pub presets: Vec<Preset>,
    pub warnings: Warnings,
}

impl State {
    pub fn find(&self, preset_id: &str) -> Option<&Preset> {
        find(&self.presets, preset_id)
    }
}

fn find<'a>(presets: &'a [Preset], id: &str) -> Option<&'a Preset> {
    presets.iter().find(|p| p.id == id)
}

/// Whether a preset comes with the kit, edited or not.
pub(crate) fn is_built_in(id: &str) -> bool {
    BUNDLED_PRESETS.iter().any(|(bundled, _)| *bundled == id)
}

fn existing(presets: &[Preset], id: &str) -> Result<Preset, Error> {
    find(presets, id).cloned().ok_or_else(|| Error::Invalid(format!("Can't find the preset {}.", quoted(id))))
}

type Files = BTreeMap<PathBuf, Vec<u8>>;

/// A file a change touched, before and after; None where it did not exist.
type Touched = (PathBuf, Option<Vec<u8>>, Option<Vec<u8>>);

/// The last changes, each with its number.
#[derive(Default)]
struct Changes {
    last: u64,
    kept: VecDeque<(u64, Vec<Touched>)>,
}

/// One app's appearance, and the presets it can use. Share it between threads in an `Arc`.
pub struct Store {
    app: String,
    app_dir: PathBuf,
    presets_dir: PathBuf,
    /// The app's own first look; without one, `default_preset` applied and not synced.
    defaults: Settings,
    pub(crate) default_preset: Option<&'static str>,
    /// The app zooms its own windows.
    pub(crate) zoom: bool,
    last_good: Mutex<HashMap<PathBuf, Values>>,
    /// Held during every change, so that changes from several threads follow each other.
    writing: Mutex<()>,
    changes: Mutex<Changes>,
}

impl Store {
    /// `manifest` is the text of the app's `theme-kit.json`; its settings are in `%APPDATA%\<app>`.
    pub fn from_manifest(manifest: &str) -> Result<Store, Error> {
        let manifest = Manifest::parse(manifest)?;
        let app_dir = roaming().join(&manifest.app);
        Ok(Store::new(manifest, app_dir, presets_root()))
    }

    /// The same with the settings folder given (development builds). The presets folder is
    /// `AGENTIC_PRESETS_DIR` or `%APPDATA%\Agentic\presets`.
    pub fn with_dir(manifest: &str, app_dir: impl Into<PathBuf>) -> Result<Store, Error> {
        Ok(Store::new(Manifest::parse(manifest)?, app_dir.into(), presets_root()))
    }

    /// The same with both folders given (tests).
    pub fn with_dirs(
        manifest: &str,
        app_dir: impl Into<PathBuf>,
        presets_dir: impl Into<PathBuf>,
    ) -> Result<Store, Error> {
        Ok(Store::new(Manifest::parse(manifest)?, app_dir.into(), presets_dir.into()))
    }

    fn new(manifest: Manifest, app_dir: PathBuf, presets_dir: PathBuf) -> Store {
        Store {
            default_preset: manifest.defaults.is_none().then_some(DEFAULT_PRESET_ID),
            defaults: parse_settings(manifest.defaults.as_ref(), "app defaults", &mut Warnings::new()),
            zoom: manifest.zoom,
            app: manifest.app,
            app_dir,
            presets_dir,
            last_good: Mutex::default(),
            writing: Mutex::default(),
            changes: Mutex::default(),
        }
    }

    // Locations

    /// The app's name in its manifest.
    pub fn app(&self) -> &str {
        &self.app
    }

    pub fn app_file(&self) -> PathBuf {
        self.app_dir.join(APPEARANCE)
    }

    pub fn presets_dir(&self) -> &Path {
        &self.presets_dir
    }

    pub fn preset_file(&self, preset_id: &str) -> PathBuf {
        self.presets_dir.join(format!("{preset_id}.toml"))
    }

    /// The folders to watch for changes.
    pub fn watch_paths(&self) -> Vec<PathBuf> {
        vec![self.presets_dir.clone(), self.app_dir.clone()]
    }

    pub fn ensure_dirs(&self) -> Result<(), Error> {
        fs::create_dir_all(&self.app_dir)?;
        let schema_dir = self.presets_dir.join("schema");
        fs::create_dir_all(&schema_dir)?;
        for (name, text) in BUNDLED_SCHEMAS {
            let path = schema_dir.join(name);
            if fs::read(&path).ok().as_deref() != Some(text.as_bytes()) {
                write_atomic(&path, text)?;
            }
        }
        Ok(())
    }

    // Reading

    fn last_good(&self) -> MutexGuard<'_, HashMap<PathBuf, Values>> {
        self.last_good.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Parse a TOML file tolerantly: retry once, then fall back to the last good copy. None when the
    /// file does not exist.
    fn read(&self, path: &Path, warnings: &mut Warnings) -> Option<Values> {
        let attempt = || -> Result<Option<Values>, String> {
            let raw = match fs::read(path) {
                Ok(raw) => raw,
                Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
                Err(e) => return Err(format!("{} can't be read ({e})", path.display())),
            };
            let parsed = decode(&raw).map_err(|e| e.to_string()).and_then(document::read);
            parsed.map(Some).map_err(|e| format!("{} can't be read ({e})", path.display()))
        };
        let result = attempt().or_else(|_| {
            sleep(Duration::from_millis(100));
            attempt()
        });
        let mut last_good = self.last_good();
        match result {
            Ok(Some(data)) => {
                last_good.insert(path.into(), data.clone());
                Some(data)
            }
            Ok(None) => {
                last_good.remove(path);
                None
            }
            Err(problem) => {
                warnings.push(format!("{problem}. Changes in it are ignored until this is fixed."));
                Some(last_good.get(path).cloned().unwrap_or_default())
            }
        }
    }

    /// Every preset: the built-in ones, then the user's. A user file replaces a built-in one with
    /// the same id.
    pub fn presets(&self, warnings: &mut Warnings) -> Vec<Preset> {
        let mut found: Vec<Preset> = Vec::new();
        let mut add = |id: &str, source, data: &Values, warnings: &mut Warnings| match parse_preset(data, id, source) {
            Ok((preset, w)) => {
                warnings.extend(w);
                match found.iter_mut().find(|p| p.id == id) {
                    Some(old) => *old = preset,
                    None => found.push(preset),
                }
            }
            Err(e) => warnings.push(format!("{e}, so it wasn't loaded.")),
        };
        for (id, text) in BUNDLED_PRESETS {
            add(id, Source::Bundled, &document::read(text).unwrap_or_default(), warnings);
        }
        let entries = fs::read_dir(&self.presets_dir).into_iter().flatten().flatten().map(|e| e.path());
        let is_toml = |p: &PathBuf| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("toml"));
        let mut paths: Vec<PathBuf> = entries.filter(is_toml).collect();
        paths.sort_by_key(|p| p.to_string_lossy().to_lowercase());
        for path in paths {
            let id = path.file_stem().unwrap_or_default().to_string_lossy().to_lowercase();
            if !is_preset_id(&id) {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                warnings.push(format!(
                    "{name} wasn't loaded. Preset file names can only have lowercase letters, digits and dashes."
                ));
            } else if let Some(data) = self.read(&path, warnings) {
                add(&id, Source::User, &data, warnings);
            }
        }
        found
    }

    /// The app's own file; None when it does not exist yet.
    fn appearance(&self, warnings: &mut Warnings) -> Option<Appearance> {
        let data = self.read(&self.app_file(), warnings)?;
        Some(match parse_appearance(&data, APPEARANCE) {
            Ok((appearance, w)) => {
                warnings.extend(w);
                appearance
            }
            Err(e) => {
                warnings.push(format!("{e}, so the default settings are used."));
                Appearance::default()
            }
        })
    }

    pub fn state(&self) -> State {
        let mut warnings = Warnings::new();
        let presets = self.presets(&mut warnings);
        let appearance = self.appearance(&mut warnings).unwrap_or_else(|| {
            // First run: the default preset, as if it had been applied.
            let first = self.default_preset.and_then(|id| find(&presets, id));
            first.map_or_else(Appearance::default, |p| Appearance {
                settings: p.settings.clone(),
                preset: Some(p.id.clone()),
                ..Appearance::default()
            })
        });
        let preset = appearance.preset.as_deref().and_then(|id| find(&presets, id)).cloned();
        let synced = preset.is_some() && appearance.sync;
        let mine = &appearance.settings;
        let merged = preset.as_ref().map(|p| mine.overlay(&p.settings.without(&appearance.own_colors)));
        let (full, modified) = match &merged {
            Some(merged) if synced => (self.full(merged), false),
            other => {
                let full = self.full(mine);
                let modified = full != self.full(other.as_ref().unwrap_or(&Settings::default()));
                (full, modified)
            }
        };
        let look = Look::of(&full.values, &full.modes);
        State { appearance, preset, synced, modified, values: full.values, look, presets, warnings }
    }

    /// The settings with the app's defaults under them, so every one has a value.
    fn full(&self, settings: &Settings) -> Settings {
        let kit = Settings { values: defaults(), modes: Modes::default() };
        kit.overlay(&self.defaults).overlay(settings)
    }

    /// The stylesheet, its version and the state it comes from; `transparency` is whether the OS
    /// allows it.
    pub fn render(&self, transparency: bool) -> (Rendered, String, State) {
        let st = self.state();
        let out = render(&st.values, &st.look.modes, transparency);
        // The version also covers what the stylesheet does not show, so open pages update their
        // settings too.
        let presets: Vec<_> = st.presets.iter().map(|p| (&p.id, &p.name, p.source)).collect();
        let mut hasher = DefaultHasher::new();
        out.css.hash(&mut hasher);
        format!(
            "{:?}",
            (&st.values, &st.preset, st.synced, &st.appearance.own_colors, &st.appearance.palette, presets)
        )
        .hash(&mut hasher);
        (out, format!("{:016x}", hasher.finish()), st)
    }

    // Writing. The public methods take the lock; the private ones expect it to be held.

    fn lock(&self) -> MutexGuard<'_, ()> {
        self.writing.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn head(&self, kind: FileKind) -> String {
        let schema = match kind {
            FileKind::Preset => format!("./schema/preset.v{SCHEMA_VERSION}.schema.json"),
            FileKind::Appearance => {
                file_uri(&self.presets_dir.join("schema").join(format!("appearance.v{SCHEMA_VERSION}.schema.json")))
            }
        };
        format!("#:schema {schema}\nschema = {SCHEMA_VERSION}\n")
    }

    /// Re-read, check, edit and replace if the file did not change meanwhile. `edit` returns false
    /// when the file is not laid out as expected.
    fn patch_file(&self, path: &Path, kind: FileKind, edit: impl Fn(&mut Document) -> bool) -> Result<(), Error> {
        let broken = |problem: &str| {
            Error::Refused(format!(
                "{} can't be read ({problem}). Fix or delete the file, then try again.",
                path.display()
            ))
        };
        for _ in 0..3 {
            let raw = read_or_empty(path)?;
            let text = if raw.is_empty() {
                self.head(kind)
            } else {
                decode(&raw).map_err(|e| broken(&e.to_string()))?.to_string()
            };
            let place = path.file_name().unwrap_or_default().to_string_lossy();
            let mut doc = Document::open(&text, &place).map_err(|e| match e {
                OpenError::Syntax(problem) => broken(&problem),
                OpenError::TooNew(e) => Error::Refused(format!("{e}, so it can't be changed.")),
            })?;
            if !edit(&mut doc) {
                return Err(Error::Refused(format!(
                    "The settings in {} can't be read. Fix or delete the file, then try again.",
                    path.display()
                )));
            }
            let mut new_text = doc.text();
            let crlf = text.contains("\r\n");
            let end = text.replace("\r\n", "\n");
            if end.ends_with('\n') && !end.ends_with("\n\n") {
                new_text.truncate(new_text.trim_end_matches('\n').len()); // removing a table leaves a blank line behind
                new_text.push('\n');
            }
            if crlf {
                new_text = new_text.replace('\n', "\r\n");
            }
            if let Err(problem) = document::read(&new_text) {
                return Err(broken(&problem)); // never replace a good file with one that does not parse
            }
            if read_or_empty(path)? != raw {
                continue; // changed while we edited: start over from the new content
            }
            if new_text.as_bytes() != raw {
                write_atomic(path, &new_text)?;
            }
            return Ok(());
        }
        Err(Error::Refused(format!("{} is being changed by another program. Try again.", path.display())))
    }

    fn patch_app(&self, edit: impl Fn(&mut Document) -> bool) -> Result<(), Error> {
        self.patch_file(&self.app_file(), FileKind::Appearance, edit)
    }

    /// Before the first change, give the app its own file: the default preset, applied.
    fn first_write(&self) -> Result<(), Error> {
        match self.default_preset {
            Some(id) if !self.app_file().exists() => self.apply_preset(id, false),
            _ => Ok(()),
        }
    }

    /// Edit a preset's file. A built-in preset is first copied to the presets folder, where the copy
    /// takes its place.
    fn patch_preset(&self, preset: &Preset, edit: impl Fn(&mut Document) -> bool) -> Result<(), Error> {
        let path = self.preset_file(&preset.id);
        if !path.exists() {
            write_atomic(&path, &self.preset_text(&preset.name, &preset.description, &preset.settings)?)?;
        }
        self.patch_file(&path, FileKind::Preset, edit)
    }

    fn preset_text(&self, name: &str, description: &str, settings: &Settings) -> Result<String, Error> {
        let Ok(mut doc) = Document::open(&self.head(FileKind::Preset), "preset") else {
            return Err(Error::Refused("Can't save the preset.".into()));
        };
        doc.set("name", name);
        if !description.is_empty() {
            doc.set("description", description);
        }
        let in_order = |key: &str| settings.values.get(key).map(|v| (key.to_string(), v.clone()));
        let ordered: Values = SETTING_KEYS.into_iter().filter_map(in_order).collect();
        _ = doc.set_look(&Settings { values: ordered, modes: settings.modes.clone() });
        Ok(doc.text())
    }

    /// Apply `{settings?: {name: value | null}, palette_add?, palette_remove?}` to the app. Null
    /// removes the app's own value of a setting, so its default applies. While the app keeps a preset
    /// in sync, a change is written to the preset as well.
    pub fn patch(&self, body: &Value) -> Result<(), Error> {
        let Some(body) = body.as_object() else { return invalid("expected an object") };
        let mut unknown: Vec<_> = body.keys().map(String::as_str).collect();
        unknown.retain(|k| !["settings", "palette_add", "palette_remove"].contains(k));
        if !unknown.is_empty() {
            return invalid(format!("unknown keys {}", unknown.join(", ")));
        }
        let settings = match body.get("settings") {
            None | Some(Value::Null) => Values::new(),
            Some(Value::Object(settings)) => checked(settings, true)?,
            Some(_) => return invalid("settings must be an object"),
        };
        let add = colors(body.get("palette_add"))?;
        let gone = colors(body.get("palette_remove"))?;
        let _lock = self.lock();
        self.ensure_dirs()?;
        self.first_write()?;
        let st = self.state();
        if let Some(preset) = st.preset.as_ref().filter(|_| st.synced) {
            let mut shared = settings.clone();
            shared.retain(|k, v| !v.is_null() && !st.appearance.own_colors.contains(k));
            if !shared.is_empty() {
                self.patch_preset(preset, |doc| doc.set_values(&shared))?;
            }
        }
        self.patch_app(|doc| {
            if !settings.is_empty() && !doc.set_values(&settings) {
                return false;
            }
            if add.is_some() || gone.is_some() {
                let mut palette = doc.palette();
                for color in add.iter().flatten() {
                    if !palette.contains(color) {
                        palette.push(color.clone());
                    }
                }
                palette.retain(|c| !gone.iter().flatten().any(|g| g == c));
                doc.set_palette(palette);
            }
            true
        })
    }

    /// Copy a preset's settings into the app's own, once. With `sync`, also keep the two in step from now on. None unlinks the app from its
    /// preset and changes no setting.
    pub fn apply(&self, preset_id: Option<&str>, sync: bool) -> Result<(), Error> {
        let _lock = self.lock();
        self.ensure_dirs()?;
        if let Some(id) = preset_id {
            return self.apply_preset(id, sync);
        }
        self.first_write()?;
        self.absorb_preset()?;
        self.patch_app(|doc| {
            doc.remove("preset");
            doc.remove("sync");
            true
        })
    }

    fn apply_preset(&self, preset_id: &str, sync: bool) -> Result<(), Error> {
        let preset = existing(&self.presets(&mut Warnings::new()), preset_id)?;
        let app = self.appearance(&mut Warnings::new()).unwrap_or_default();
        let (own, shared) = (app.settings, preset.settings.without(&app.own_colors));
        let modes = own.overlay(&shared).modes;
        let look = Settings { values: shared.values, modes };
        self.patch_app(|doc| {
            doc.set("preset", preset.id.as_str());
            if sync {
                doc.set("sync", true);
            } else {
                doc.remove("sync");
            }
            if look.modes.is_empty() && own.modes.is_empty() {
                doc.set_values(&look.values)
            } else {
                doc.set_look(&look)
            }
        })
    }

    /// Start or stop keeping the app and its preset in step. Starting applies the preset first, so
    /// the preset wins; stopping leaves the app with the look it has now.
    pub fn set_sync(&self, on: bool) -> Result<(), Error> {
        let _lock = self.lock();
        self.ensure_dirs()?;
        self.first_write()?;
        if on {
            return match self.state().preset {
                Some(preset) => self.apply_preset(&preset.id, true),
                None => invalid("Select a preset first."),
            };
        }
        self.absorb_preset()?;
        self.patch_app(|doc| {
            doc.remove("sync");
            true
        })
    }

    /// Keep one of the app's colors out of its preset, or let it follow the preset again. The color
    /// stays as it is, unless the app syncs: then a color that follows again is the preset's at once.
    pub fn set_own_color(&self, key: &str, on: bool) -> Result<(), Error> {
        if !SEED_KEYS.contains(&key) {
            return invalid(format!("{} isn't a color setting", quoted(key)));
        }
        let _lock = self.lock();
        self.ensure_dirs()?;
        self.first_write()?;
        self.absorb_preset()?;
        let st = self.state();
        let listed = |k: &str| if k == key { on } else { st.appearance.own_colors.iter().any(|o| o == k) };
        let keys: Vec<String> = SEED_KEYS.into_iter().filter(|k| listed(k)).map(String::from).collect();
        // Written out, so that it no longer depends on the preset or the defaults.
        let values = st.values.iter().filter(|(k, _)| *k == key).map(|(k, v)| (k.clone(), v.clone())).collect();
        let look = Settings { values, modes: st.look.modes.clone() };
        self.patch_app(|doc| {
            doc.set_own_colors(&keys);
            !on || doc.set_look(&look)
        })?;
        self.absorb_preset().map(drop)
    }

    /// Back to the preset the app has, or without one to the app's defaults.
    pub fn reset(&self) -> Result<(), Error> {
        let _lock = self.lock();
        self.ensure_dirs()?;
        let st = self.state();
        if let Some(preset) = &st.preset {
            self.apply_preset(&preset.id, st.synced)
        } else if self.app_file().exists() {
            self.patch_app(|doc| {
                doc.remove("settings");
                true
            })
        } else {
            Ok(())
        }
    }

    /// While synced, copy the preset's current settings into the app's own file, so the app keeps its
    /// look if the preset is deleted or the sync is stopped. Returns whether the file changed. The
    /// watcher calls it at start and after every change; safe to call at any time.
    pub fn absorb(&self) -> Result<bool, Error> {
        let _lock = self.lock();
        self.absorb_preset()
    }

    fn absorb_preset(&self) -> Result<bool, Error> {
        let st = self.state();
        let Some(preset) = st.preset.filter(|_| st.synced) else { return Ok(false) };
        let shared = preset.settings.without(&st.appearance.own_colors);
        let merged = st.appearance.settings.overlay(&shared);
        if merged == st.appearance.settings {
            return Ok(false);
        }
        let look = Settings { values: shared.values, modes: merged.modes };
        self.patch_app(|doc| doc.set_look(&look))?;
        Ok(true)
    }

    // Undo

    /// Every file a change can write: the app's own and the presets.
    fn files(&self) -> Files {
        let presets = fs::read_dir(&self.presets_dir).into_iter().flatten().flatten().map(|e| e.path());
        let presets = presets.filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("toml")));
        // One that cannot be read is not there, or was not changed here either.
        presets.chain([self.app_file()]).filter_map(|p| fs::read(&p).ok().map(|raw| (p, raw))).collect()
    }

    fn changes(&self) -> MutexGuard<'_, Changes> {
        self.changes.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Make a change and return its number for [`Store::undo`]; None if no file changed.
    pub fn recorded(&self, change: impl FnOnce() -> Result<(), Error>) -> Result<Option<u64>, Error> {
        let mut changes = self.changes(); // held, so that two changes are not recorded as one
        let mut before = self.files();
        change()?;
        let mut touched = Vec::new();
        for (path, now) in self.files() {
            let old = before.remove(&path);
            if old.as_ref() != Some(&now) {
                touched.push((path, old, Some(now)));
            }
        }
        touched.extend(before.into_iter().map(|(path, old)| (path, Some(old), None)));
        if touched.is_empty() {
            return Ok(None);
        }
        changes.last += 1;
        let number = changes.last;
        changes.kept.push_back((number, touched));
        if changes.kept.len() > UNDO_STEPS {
            changes.kept.pop_front();
        }
        Ok(Some(number))
    }

    /// Put the files of one recorded change back as they were, unless one has changed again since.
    pub fn undo(&self, change: u64) -> Result<(), Error> {
        let mut changes = self.changes();
        let Some(at) = changes.kept.iter().position(|(number, _)| *number == change) else {
            return Err(Error::Refused("This can't be undone anymore.".into()));
        };
        let _lock = self.lock();
        let now = self.files();
        let touched = &changes.kept[at].1;
        if touched.iter().any(|(path, _, after)| now.get(path) != after.as_ref()) {
            return Err(Error::Refused("The settings have changed since then, so this can't be undone.".into()));
        }
        for (path, before, _) in touched {
            match before {
                Some(raw) => write_atomic(path, raw)?,
                None => self.remove_file(path)?,
            }
        }
        changes.kept.remove(at);
        Ok(())
    }

    // Presets

    /// Write a new preset and return its id. Without `values` it takes the settings the app has now;
    /// one that `values` leaves out has its default.
    /// With `select` the app is linked to it, not synced.
    pub fn create_preset(&self, name: &str, values: Option<&Values>, select: bool) -> Result<String, Error> {
        let _lock = self.lock();
        self.ensure_dirs()?;
        let st = self.state();
        let settings = match values {
            None => Settings { values: st.values.clone(), modes: st.look.modes.clone() },
            Some(values) => Settings { values: checked(values, false)?, modes: Modes::default() },
        };
        let base = slugify(name);
        let free = |id: &String| st.find(id).is_none() && !self.preset_file(id).exists();
        let ids = std::iter::once(base.clone()).chain((2..).map(|n| format!("{base}-{n}")));
        let Some(id) = ids.into_iter().find(free) else { return invalid("no free name") };
        let name = Some(name.trim()).filter(|n| !n.is_empty()).unwrap_or(&id);
        let text = self.preset_text(name, "", &settings)?;
        fs::File::create_new(self.preset_file(&id))?.write_all(text.as_bytes())?; // never overwrite
        if select {
            self.apply_preset(&id, false)?;
        }
        Ok(id)
    }

    /// Change a preset's name. Its id, and so every app's link to it, stays the same.
    pub fn rename_preset(&self, preset_id: &str, name: &str) -> Result<(), Error> {
        let name = name.trim();
        if name.is_empty() {
            return invalid("Enter a name for the preset.");
        }
        let _lock = self.lock();
        self.ensure_dirs()?;
        let preset = existing(&self.presets(&mut Warnings::new()), preset_id)?;
        self.patch_preset(&preset, |doc| {
            doc.set("name", name);
            true
        })
    }

    /// Write the app's settings to the preset it has, which keeps its own value of a color the app
    /// keeps to itself.
    pub fn save_preset(&self) -> Result<(), Error> {
        let _lock = self.lock();
        self.ensure_dirs()?;
        let st = self.state();
        let Some(preset) = &st.preset else { return invalid("Select a preset first.") };
        if !st.modified {
            return Ok(());
        }
        let own = &st.appearance.own_colors;
        let mut look = Settings { values: st.values.clone(), modes: st.look.modes.clone() }.without(own);
        for mode in MODES {
            let theirs = preset.settings.modes.get(mode).seeds.iter().filter(|(k, _)| own.contains(k));
            look.modes.get_mut(mode).seeds.extend(theirs.map(|(k, v)| (k.clone(), v.clone())));
        }
        self.patch_preset(preset, |doc| doc.set_look(&look))
    }

    /// Make a built-in preset the original again. Apps synced with it follow; others keep their look.
    pub fn reset_preset(&self, preset_id: &str) -> Result<(), Error> {
        let _lock = self.lock();
        let preset = existing(&self.presets(&mut Warnings::new()), preset_id)?;
        if !is_built_in(preset_id) {
            return Err(Error::Refused(format!(
                "{} isn't a built-in preset, so it has no default settings.",
                preset.name
            )));
        }
        self.remove_preset_file(preset_id)?;
        self.absorb_preset().map(drop)
    }

    /// Delete a preset. Apps that applied or synced it keep their look and lose the link.
    pub fn delete_preset(&self, preset_id: &str) -> Result<(), Error> {
        let _lock = self.lock();
        let preset = existing(&self.presets(&mut Warnings::new()), preset_id)?;
        if is_built_in(preset_id) {
            return Err(Error::Refused(format!("{} is a built-in preset and can't be deleted.", preset.name)));
        }
        if self.state().preset.is_some_and(|p| p.id == preset_id) {
            self.absorb_preset()?;
        }
        self.remove_preset_file(preset_id)
    }

    fn remove_preset_file(&self, preset_id: &str) -> Result<(), Error> {
        self.remove_file(&self.preset_file(preset_id))
    }

    fn remove_file(&self, path: &Path) -> Result<(), Error> {
        match fs::remove_file(path) {
            Err(e) if e.kind() != ErrorKind::NotFound => return Err(e.into()),
            _ => {}
        }
        self.last_good().remove(path);
        Ok(())
    }

    /// Set a preset's settings; null puts one back to its default. Apps that
    /// sync with the preset pick the change up when they next read it.
    pub fn update_preset(&self, preset_id: &str, values: &Values) -> Result<(), Error> {
        let changes = checked(values, true)?;
        let _lock = self.lock();
        self.ensure_dirs()?;
        let preset = existing(&self.presets(&mut Warnings::new()), preset_id)?;
        self.patch_preset(&preset, |doc| doc.set_values(&changes))
    }
}

/// A list of colors in a request, in lower case.
fn colors(value: Option<&Value>) -> Result<Option<Vec<String>>, Error> {
    let Some(value) = value.filter(|v| !v.is_null()) else { return Ok(None) };
    let color = |v| setting_value("accent", v, "", &mut Warnings::new()).and_then(|c| c.as_str().map(String::from));
    match value.as_array().and_then(|items| items.iter().map(color).collect()) {
        Some(colors) => Ok(Some(colors)),
        None => invalid("expected colors like #336699"),
    }
}
