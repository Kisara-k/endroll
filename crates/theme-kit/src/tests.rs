//! The shared vectors, and what `tests/test_store.py` checks beyond them. Everything is in temporary
//! folders: nothing here may touch the real %APPDATA%.

use crate::color::{contrast, parse_hex};
use crate::model::{Look, Modes, SETTING_KEYS, Seeds, Source, Values, defaults, parse_settings};
use crate::render::render;
use crate::resolve::{Level, Material, Mode, resolve};
use crate::service;
use crate::store::{BUNDLED_PRESETS, BUNDLED_SCHEMAS, Error, Store, slugify, write_atomic};
use crate::watch;
use serde_json::{Map, Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};
use std::time::Duration;
use tempfile::TempDir;

const PLAIN: &str = r#"{"app": "test"}"#;

/// The kit's repository, which a vendored copy of this crate does not have around it.
fn kit(path: &str) -> Option<PathBuf> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").join(path);
    path.exists().then_some(path)
}

fn vectors(name: &str) -> Vec<Value> {
    let Some(path) = kit("vectors") else {
        eprintln!("skipped: no vectors beside this copy");
        return Vec::new();
    };
    let cases: Vec<Value> = serde_json::from_str(&fs::read_to_string(path.join(name)).unwrap()).unwrap();
    assert!(!cases.is_empty());
    cases
}

struct Dirs(TempDir);

impl Dirs {
    fn new() -> Dirs {
        Dirs(tempfile::tempdir().unwrap())
    }

    fn with_files(case: &Value) -> Dirs {
        let dirs = Dirs::new();
        for (path, text) in case["files"].as_object().into_iter().flatten() {
            dirs.write(path, text.as_str().unwrap());
        }
        dirs
    }

    fn path(&self, path: &str) -> PathBuf {
        self.0.path().join(path)
    }

    fn write(&self, path: &str, text: &str) {
        let path = self.path(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn read(&self, path: &str) -> String {
        fs::read_to_string(self.path(path)).unwrap()
    }

    fn open(&self, manifest: &str, app: &str) -> Store {
        Store::with_dirs(manifest, self.path(app), self.path("presets")).unwrap()
    }

    fn store(&self) -> Store {
        self.open(PLAIN, "app")
    }
}

fn values(value: Value) -> Values {
    value.as_object().unwrap().clone()
}

fn set(store: &Store, settings: Value) {
    store.patch(&json!({ "settings": settings })).unwrap();
}

fn light_accent(store: &Store) -> String {
    store.state().look.seeds_for("light").accent
}

fn preset_values(store: &Store, id: &str) -> Values {
    store.state().find(id).unwrap().settings.values.clone()
}

// Shared vectors

#[test]
fn assets_equal_the_python_package() {
    let Some(python) = kit("python/theme_kit") else { return };
    let read = |folder: &str| -> Vec<(String, String)> {
        let mut files: Vec<_> = fs::read_dir(python.join(folder))
            .unwrap()
            .map(|e| e.unwrap().path())
            .map(|p| (p.file_name().unwrap().to_str().unwrap().to_string(), fs::read_to_string(p).unwrap()))
            .collect();
        files.sort();
        files
    };
    let presets: Vec<_> = BUNDLED_PRESETS.map(|(id, text)| (format!("{id}.toml"), text.to_string())).into();
    assert_eq!(presets, read("presets"));
    let schemas: Vec<_> = BUNDLED_SCHEMAS.map(|(name, text)| (name.to_string(), text.to_string())).into();
    assert_eq!(schemas, read("schema"));
}

#[test]
fn resolve_vectors() {
    for case in vectors("resolve.v2.json") {
        let seed = |key: &str| case["seeds"][key].as_str().unwrap().to_string();
        let look = Look { seeds: Seeds { accent: seed("accent"), surface: seed("surface") }, modes: Modes::default() };
        let mode = if case["mode"] == "dark" { Mode::Dark } else { Mode::Light };
        let level = if case["contrast"] == "more" { Level::More } else { Level::Standard };
        let material = if case["material"] == "glass" { Material::Glass } else { Material::Solid };
        let v = resolve(&look, mode, level, material);
        let roles: Map<String, Value> = v.colors().map(|(name, c)| (name.into(), c.hex().into())).collect();
        assert_eq!(Value::Object(roles).to_string(), case["roles"].to_string(), "{}", case["seeds"]);
    }
}

#[test]
fn css_vectors() {
    for case in vectors("css.v1.json") {
        let mut all = defaults();
        all.extend(values(case["settings"].clone()));
        let mut warnings = Vec::new();
        let modes = parse_settings(Some(&case["modes"]), "case", &mut warnings).modes;
        assert!(warnings.is_empty());
        let out = render(&all, &modes, case["transparency"] == true);
        assert_eq!(out.css, case["css"].as_str().unwrap(), "{}", case["settings"]);
    }
}

#[test]
fn file_vectors() {
    for case in vectors("files.v3.json") {
        let dirs = Dirs::with_files(&case);
        let manifest = json!({"app": "test", "defaults": case["defaults"]}).to_string();
        let st = dirs.open(&manifest, "app").state();
        let seeds = |mode| {
            let s = st.look.seeds_for(mode);
            json!({"accent": s.accent, "surface": s.surface})
        };
        let got = json!({
            "preset": st.preset.as_ref().map(|p| &p.id),
            "synced": st.synced,
            "modified": st.modified,
            "values": st.values,
            "seeds": {"light": seeds("light"), "dark": seeds("dark")},
            "warnings": st.warnings.len(),
        });
        assert_eq!(got.to_string(), case["expect"].to_string(), "{}: {:?}", case["name"], st.warnings);
    }
}

#[test]
fn service_vectors() {
    for case in vectors("service.v1.json") {
        let dirs = Dirs::with_files(&case);
        let store = dirs.store();
        for (step, expected) in case["ops"].as_array().unwrap().iter().zip(case["expect"].as_array().unwrap()) {
            let mut undo = Value::Null;
            let error = match service::handle_with(&store, step[0].as_str().unwrap(), &step[1], true) {
                Ok(answer) => {
                    undo = answer["undo"].clone();
                    None
                }
                Err(Error::Invalid(_)) => Some("invalid"),
                Err(Error::Refused(_)) => Some("refused"),
                Err(e) => panic!("{e}"),
            };
            let mut state = service::state_with(&store, true);
            for key in ["version", "paths", "warnings"] {
                assert!(state.as_object_mut().unwrap().shift_remove(key).is_some());
            }
            let got = json!({"error": error, "undo": undo, "state": state});
            assert_eq!(got.to_string(), expected.to_string(), "{}: {step}", case["name"]);
        }
    }
}

// Reading and patching

#[test]
fn the_first_run_reads_without_writing_and_the_first_change_applies_the_default_preset() {
    let dirs = Dirs::new();
    let s = dirs.store();
    let st = s.state();
    assert_eq!(st.preset.unwrap().id, "glass-green");
    assert!(!st.synced && !st.modified && st.warnings.is_empty());
    assert!(!s.app_file().exists() && !dirs.path("presets").exists());
    set(&s, json!({"mode": "dark"}));
    let text = dirs.read("app/appearance.toml");
    assert!(text.contains("preset = \"glass-green\"") && text.contains("accent = \"#5fe0a8\""), "{text}");
    assert!(!text.contains("sync") && text.starts_with("#:schema file:///"), "{text}");
}

#[test]
fn patching_keeps_comments_unknown_keys_and_formatting() {
    let dirs = Dirs::new();
    let mut s = dirs.store();
    s.default_preset = None;
    set(&s, json!({"mode": "dark"}));
    let hand = dirs.read("app/appearance.toml")
        + "\n# my note about colors\nmystery   = \"kept\"   # trailing\n\n[later]\nx=1\n";
    dirs.write("app/appearance.toml", &hand);
    set(&s, json!({"accent": "#f59a5b", "radius": 12}));
    let after = dirs.read("app/appearance.toml");
    assert!(after.contains("# my note about colors\nmystery   = \"kept\"   # trailing\n"), "{after}");
    let st = s.state();
    assert_eq!((&st.values["accent"], &st.values["radius"]), (&json!("#f59a5b"), &json!(12)));
    assert!(st.warnings.iter().any(|w| w.contains("mystery")));
    set(&s, json!({"accent": null, "radius": null}));
    assert_eq!(dirs.read("app/appearance.toml"), hand); // removing the settings restores the hand file exactly
}

#[test]
fn a_changed_or_removed_setting_leaves_the_comments_around_it() {
    let dirs = Dirs::new();
    let s = dirs.store();
    let text = "# top\nschema = 3\n[settings]\n# about mode\nmode = \"dark\" # inline\n# about radius\nradius = 4\n# about border\npanel_border = 9\n";
    dirs.write("app/appearance.toml", text);
    set(&s, json!({"mode": "light", "radius": null}));
    let changed = text.replace("\"dark\"", "\"light\"").replace("radius = 4\n", "");
    assert_eq!(dirs.read("app/appearance.toml"), changed);
    set(&s, json!({"panel_border": null})); // the last one: its comments stay behind the one before
    assert_eq!(dirs.read("app/appearance.toml"), changed.replace("panel_border = 9\n", ""));
    set(&s, json!({"contrast": "more"}));
    let text = dirs.read("app/appearance.toml");
    for comment in ["# top", "# about mode", "# inline", "# about radius", "# about border"] {
        assert!(text.contains(comment), "{comment} is gone:\n{text}");
    }
    assert_eq!(s.state().values["contrast"], "more");
}

#[test]
fn per_mode_tables_are_edited_in_place() {
    let dirs = Dirs::new();
    let s = dirs.store();
    let text = "schema = 3\npreset = \"tempo\"\n[settings]\nradius = 1\n# lights\n[settings.light.seeds]\n# why\naccent = \"#111111\"\n[settings.dark.roles]\ntext = \"#eeeeee\"\n";
    dirs.write("app/appearance.toml", text);
    s.apply(Some("tempo"), false).unwrap();
    let after = dirs.read("app/appearance.toml");
    assert!(after.contains("# lights\n[settings.light.seeds]\n# why\naccent = \"#b4561c\"\n"), "{after}");
    assert!(after.contains("[settings.dark.roles]\ntext = \"#eeeeee\"\n"), "{after}");
    assert_eq!(light_accent(&s), "#b4561c");
    set(&s, json!({"accent": "#222222"})); // applies in both modes, so the light one goes
    let after = dirs.read("app/appearance.toml");
    assert!(!after.contains("[settings.light") && after.contains("# lights"), "{after}");
    assert_eq!(light_accent(&s), "#222222");
}

#[test]
fn other_layouts_of_the_settings_table_can_be_patched() {
    for text in [
        "schema = 3\nsettings = {mode = \"dark\", light = {seeds = {accent = \"#111111\"}}}\n",
        "schema = 3\nsettings.mode = \"dark\"\nsettings.light.seeds.accent = \"#111111\"\n",
        "schema = 3\r\n# note\r\n[settings]\r\nmode = \"dark\"\r\n",
        "\u{feff}schema = 3\n[settings]\nmode = \"dark\"\n",
    ] {
        let dirs = Dirs::new();
        let s = dirs.store();
        dirs.write("app/appearance.toml", text);
        set(&s, json!({"radius": 3}));
        s.apply(Some("tempo"), true).unwrap();
        set(&s, json!({"accent": "#333333", "mode": "light"}));
        let st = s.state();
        assert!(st.warnings.is_empty(), "{:?}", st.warnings);
        assert_eq!((&st.values["accent"], &st.values["mode"]), (&json!("#333333"), &json!("light")));
        let after = dirs.read("app/appearance.toml");
        let (crlf, lines) = (after.matches("\r\n").count(), after.matches('\n').count());
        assert_eq!(crlf, if text.contains('\r') { lines } else { 0 }, "{after:?}");
    }
}

#[test]
fn bad_files_load_with_a_warning() {
    for (text, warning) in [
        ("schema = 2\n[settings]\nmode = \"da", "can't be read"),
        ("schema = 2\n[settings]\nmode = 3\n", "mode"),
        ("schema = 2\n[settings]\noutline = [1]\nmaterial = 2\nradius = {}\n", "radius"),
        ("schema = 2\nfoo = 1\n", "unknown setting"),
        ("schema = 99\n[settings]\nmode = \"dark\"\n", "newer"),
        ("settings = 4\n", "must be a section"),
    ] {
        let dirs = Dirs::new();
        dirs.write("app/appearance.toml", text);
        let st = dirs.store().state();
        assert_eq!(st.values["mode"], "system");
        assert!(st.warnings.iter().any(|w| w.contains(warning)), "{:?}", st.warnings);
    }
}

#[test]
fn the_last_good_copy_survives_a_later_truncation() {
    let dirs = Dirs::new();
    let s = dirs.store();
    s.apply(Some("tempo"), false).unwrap();
    assert_eq!(s.state().values["accent"], "#f5a25b");
    dirs.write("app/appearance.toml", "schema = 2\npreset = \"tem");
    assert_eq!(s.state().values["accent"], "#f5a25b");
}

#[test]
fn writes_refuse_broken_and_newer_files() {
    for text in ["schema = 2\n[settings]\nmode = \"da", "schema = 99\n", "schema = 3\nsettings = 4\n"] {
        let dirs = Dirs::new();
        dirs.write("app/appearance.toml", text);
        let result = dirs.store().patch(&json!({"settings": {"mode": "dark"}}));
        assert!(matches!(result, Err(Error::Refused(_))), "{result:?}");
        assert_eq!(dirs.read("app/appearance.toml"), text);
    }
}

#[test]
fn bad_preset_files_are_skipped_or_warned() {
    let dirs = Dirs::new();
    dirs.write("presets/broken.toml", "schema = 2\n[settings]\naccent = 5\n");
    dirs.write("presets/Bad Name.toml", "schema = 2\n");
    dirs.write("presets/newer.toml", "schema = 9\n");
    let st = dirs.store().state();
    assert!(st.find("broken").unwrap().settings.values == defaults() && st.find("newer").is_none());
    assert!(["Bad Name", "broken", "newer"].iter().all(|n| st.warnings.iter().any(|w| w.contains(n))));
}

#[test]
fn schema_2_files_are_upgraded_on_the_first_change() {
    let dirs = Dirs::new();
    let s = dirs.store();
    dirs.write(
        "presets/old.toml",
        "schema = 2\nname = \"Old\"\n[settings]\nmaterial = \"solid\"\noutline = \"strong\"\n",
    );
    dirs.write(
        "app/appearance.toml",
        "#:schema file:///x/appearance.v2.schema.json\nschema = 2\n# note\n[settings]\nmaterial = \"glass\"\noutline = \"none\"\nradius = 4\n",
    );
    let st = s.state();
    assert!(st.warnings.is_empty());
    assert_eq!((&st.values["transparency"], &st.values["panel_border"]), (&json!("system"), &json!(0)));
    set(&s, json!({"field_corners": 2}));
    let text = dirs.read("app/appearance.toml");
    assert!(text.starts_with("#:schema file:///x/appearance.v3.schema.json\nschema = 3\n# note\n"), "{text}");
    assert!(!text.contains("material") && !text.contains("outline"), "{text}");
    assert_eq!(s.state().values["panel_border"], 0);
    s.update_preset("old", &values(json!({"radius": 1}))).unwrap();
    let mut expected = defaults();
    expected.extend(values(json!({"transparency": "off", "radius": 1, "panel_border": 40})));
    assert_eq!(preset_values(&s, "old"), expected);
}

// Presets and sync

#[test]
fn applying_copies_every_setting_once() {
    let dirs = Dirs::new();
    let s = dirs.store();
    set(&s, json!({"panel_border": 40, "mode": "light"}));
    let red = values(json!({"accent": "#ff0000", "radius": 2}));
    assert_eq!(s.create_preset("Red", Some(&red), false).unwrap(), "red");
    s.apply(Some("red"), false).unwrap();
    let st = s.state();
    assert!(!st.synced && !st.modified && st.preset.unwrap().id == "red");
    assert_eq!((&st.values["accent"], &st.values["panel_border"]), (&json!("#ff0000"), &json!(22)));
    assert_eq!(light_accent(&s), "#ff0000"); // the old preset's light-mode accent is replaced
    s.update_preset("red", &values(json!({"accent": "#0000ff"}))).unwrap();
    assert!(s.state().values["accent"] == "#ff0000" && s.state().modified);
    set(&s, json!({"radius": 9}));
    assert_eq!(preset_values(&s, "red")["radius"], 2);
    s.apply(Some("red"), false).unwrap();
    assert_eq!(s.state().values["accent"], "#0000ff");
}

#[test]
fn sync_goes_both_ways_and_stopping_it_or_losing_the_preset_keeps_the_look() {
    let dirs = Dirs::new();
    let (a, b) = (dirs.open(PLAIN, "a"), dirs.open(PLAIN, "b"));
    let id = a.create_preset("Shared look", Some(&values(json!({"accent": "#ff0000", "radius": 2}))), true).unwrap();
    a.set_sync(true).unwrap();
    b.apply(Some(&id), true).unwrap();
    set(&a, json!({"accent": "#00ff00", "panel_border": 0}));
    assert_eq!((&b.state().values["accent"], &b.state().values["panel_border"]), (&json!("#00ff00"), &json!(0)));
    assert_eq!(preset_values(&a, &id), a.state().values);
    a.update_preset(&id, &values(json!({"radius": 5}))).unwrap();
    b.set_sync(false).unwrap(); // b keeps radius 5, then goes its own way
    set(&a, json!({"radius": 11}));
    assert!(b.state().values["radius"] == 5 && !b.state().synced && b.state().modified);
    assert!(!a.absorb().unwrap()); // already level with the preset
    a.delete_preset(&id).unwrap();
    let st = a.state();
    assert!(st.preset.is_none() && !st.synced && st.values["radius"] == 11 && st.values["accent"] == "#00ff00");
    assert!(b.state().preset.is_none() && b.state().values["radius"] == 5);
}

#[test]
fn absorb_copies_an_outside_edit_into_the_apps_file() {
    let dirs = Dirs::new();
    let s = dirs.store();
    s.create_preset("P", Some(&values(json!({"accent": "#ff0000"}))), true).unwrap();
    s.set_sync(true).unwrap();
    dirs.write("presets/p.toml", "schema = 2\nname = \"P\"\n[settings]\naccent = \"#123456\"\n");
    assert!(s.absorb().unwrap() && dirs.read("app/appearance.toml").contains("accent = \"#123456\""));
    fs::remove_file(s.preset_file("p")).unwrap();
    assert_eq!(s.state().values["accent"], "#123456");
}

#[test]
fn no_preset_unlinks_and_changes_nothing() {
    let dirs = Dirs::new();
    let s = dirs.store();
    s.apply(Some("tempo"), true).unwrap();
    let before = s.state().values;
    s.apply(None, false).unwrap();
    let st = s.state();
    assert!(st.preset.is_none() && !st.synced && st.values == before);
    assert!(matches!(s.set_sync(true), Err(Error::Invalid(_))));
}

#[test]
fn create_from_the_current_look_rename_and_delete() {
    let dirs = Dirs::new();
    let s = dirs.store();
    set(&s, json!({"accent": "#f59a5b", "panel_border": 40, "mode": "dark"}));
    let css = s.render(true).0.css;
    assert_eq!(s.create_preset("Glass Green", None, true).unwrap(), "glass-green-2");
    assert!(!s.state().modified && s.render(true).0.css == css);
    assert_eq!(s.create_preset("Glass Green", None, false).unwrap(), "glass-green-3");
    s.rename_preset("glass-green-2", " Evening ").unwrap();
    assert_eq!(s.state().preset.unwrap().name, "Evening"); // the link survives a rename
    assert!(matches!(s.reset_preset("glass-green-2"), Err(Error::Refused(_))));
    assert!(matches!(s.delete_preset("tempo"), Err(Error::Refused(_))));
    s.delete_preset("glass-green-2").unwrap();
    assert!(s.state().find("glass-green-2").is_none() && s.render(true).0.css == css);
}

#[test]
fn editing_a_built_in_preset_saves_a_copy_that_takes_its_place() {
    let dirs = Dirs::new();
    let s = dirs.store();
    s.set_sync(true).unwrap();
    set(&s, json!({"accent": "#ff0000"}));
    let preset = s.state().find("glass-green").unwrap().clone();
    assert!(preset.source == Source::User && preset.settings.values["accent"] == "#ff0000");
    assert!(preset.name == "Glass Green" && preset.settings.modes.is_empty());
    s.reset_preset("glass-green").unwrap();
    let st = s.state();
    assert!(st.find("glass-green").unwrap().source == Source::Bundled && st.synced && st.values["accent"] == "#5fe0a8");
}

#[test]
fn every_setting_goes_into_a_preset_and_reaches_a_synced_app() {
    let dirs = Dirs::new();
    let (a, b) = (dirs.open(PLAIN, "a"), dirs.open(PLAIN, "b"));
    let all = json!({
        "mode": "dark", "contrast": "more", "animations": "off", "transparency": "on", "accent": "#ff0000",
        "surface": "#00ff00", "radius": 1, "field_corners": 2, "button_corners": 3, "panel_border": 4,
        "field_border": 5, "button_border": 6, "density": "compact", "font": "Verdana", "text_size": 110, "zoom": 90,
        "scrollbar_opacity": 30, "scrollbar_highlight": 80,
    });
    assert!(SETTING_KEYS.iter().all(|k| all.get(k).is_some()));
    set(&a, all.clone());
    let id = a.create_preset("All", None, true).unwrap();
    assert_eq!(preset_values(&a, &id), values(all.clone()));
    b.apply(Some(&id), true).unwrap();
    assert_eq!(b.state().values, values(all));
    set(&b, json!({"button_border": "linked"}));
    assert_eq!(preset_values(&a, &id)["button_border"], "linked");
}

#[test]
fn an_apps_own_defaults_and_reset() {
    let dirs = Dirs::new();
    let manifest =
        r##"{"app": "x", "defaults": {"accent": "#7aa2f7", "radius": 5, "light": {"seeds": {"accent": "#3b5bdb"}}}}"##;
    let s = dirs.open(manifest, "app");
    assert!(s.state().preset.is_none() && !s.state().modified && light_accent(&s) == "#3b5bdb");
    set(&s, json!({"accent": "#ff0000", "radius": 9}));
    assert!(s.state().modified && light_accent(&s) == "#ff0000");
    s.reset().unwrap();
    assert!(!s.state().modified && light_accent(&s) == "#3b5bdb");
    s.apply(Some("tempo"), false).unwrap();
    set(&s, json!({"radius": 1}));
    s.reset().unwrap();
    assert!(s.state().values["radius"] == 10 && !s.state().modified);
}

#[test]
fn bad_requests_are_refused() {
    let dirs = Dirs::new();
    let s = dirs.store();
    for (op, args) in [
        ("patch", json!({"settings": {"radius": 8.0}})),
        ("patch", json!({"settings": {"radius": true}})),
        ("patch", json!({"settings": [1]})),
        ("patch", json!({"palette_add": "#112233"})),
        ("apply", json!({"preset": 3})),
        ("create_preset", json!({"name": "x".repeat(64)})),
        ("sync", json!([1])),
    ] {
        let result = service::handle_with(&s, op, &args, true);
        assert!(matches!(result, Err(Error::Invalid(_))), "{op} {args}: {result:?}");
    }
    assert!(matches!(s.patch(&json!({"follow": "shared"})), Err(Error::Invalid(_))));
    assert!(!s.app_file().exists());
}

#[test]
fn manifests() {
    for bad in ["", "[]", "{}", r#"{"app": ""}"#, r#"{"app": "..\\x"}"#, r#"{"app": "a/b"}"#, r#"{"app": ".."}"#] {
        assert!(matches!(Store::with_dirs(bad, "a", "b"), Err(Error::Invalid(_))), "{bad}");
    }
    let s = Store::from_manifest(r#"{"app": "YouTube Memoir"}"#).unwrap(); // opening writes nothing
    assert!(s.app_file().ends_with("YouTube Memoir/appearance.toml"));
}

// Version, concurrency, files

#[test]
fn the_version_covers_changes_the_stylesheet_does_not_show() {
    let dirs = Dirs::new();
    let s = dirs.store();
    let version = || s.render(true).1;
    let mut seen = vec![version()];
    assert_eq!(version(), seen[0]);
    let changes: [&dyn Fn(); 4] = [
        &|| s.patch(&json!({"palette_add": ["#112233"]})).unwrap(),
        &|| drop(s.create_preset("New", None, false).unwrap()),
        &|| s.rename_preset("new", "Newer").unwrap(),
        &|| s.apply(Some("glass-green"), true).unwrap(),
    ];
    for change in changes {
        change();
        assert!(!seen.contains(&version()));
        seen.push(version());
    }
}

#[test]
fn concurrent_patches_all_land() {
    let dirs = Dirs::new();
    let s = dirs.store();
    std::thread::scope(|scope| {
        for (i, key) in ["radius", "field_corners", "button_corners", "panel_border", "field_border"].iter().enumerate()
        {
            let s = &s;
            scope.spawn(move || {
                for n in 0..5 {
                    set(s, json!({ *key: i + n }));
                    s.patch(&json!({"palette_add": [format!("#0000{i}{n}")]})).unwrap();
                    assert!(s.state().warnings.is_empty());
                }
            });
        }
    });
    let st = s.state();
    assert_eq!((&st.values["radius"], &st.values["field_border"]), (&json!(4), &json!(8)));
    assert_eq!(st.appearance.palette.len(), 25);
    assert_eq!(fs::read_dir(dirs.path("app")).unwrap().count(), 1); // no temporary files left
}

#[test]
fn write_atomic_replaces_the_whole_file_and_waits_for_a_reader() {
    let dirs = Dirs::new();
    let path = dirs.path("f.toml");
    write_atomic(&path, "a = 1\n").unwrap();
    write_atomic(&path, "a = 2\n").unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "a = 2\n");
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        let held = fs::OpenOptions::new().read(true).share_mode(1).open(&path).unwrap(); // no delete sharing
        let release = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(200));
            drop(held);
        });
        write_atomic(&path, "a = 3\n").unwrap();
        release.join().unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "a = 3\n");
    }
    assert_eq!(fs::read_dir(dirs.0.path()).unwrap().count(), 1);
}

#[test]
fn slugs() {
    assert_eq!(["My Look!", " -- ", "Été 2", "a  b"].map(slugify), ["my-look", "preset", "t-2", "a-b"]);
    assert_eq!(slugify(&"ab ".repeat(30)).len(), 47);
}

// Before the page loads

#[test]
fn the_window_background_is_the_stylesheets() {
    let dirs = Dirs::new();
    let s = dirs.store();
    for (mode, system_dark, dark) in
        [("system", true, true), ("system", false, false), ("dark", false, true), ("light", true, false)]
    {
        set(&s, json!({ "mode": mode }));
        assert_eq!(service::is_dark(&s, system_dark), dark);
        let bg = service::background(&s, system_dark);
        assert!(bg.len() == 7 && s.render(true).0.css.contains(&format!("--t-bg: {bg};")), "{bg}");
        let black = parse_hex("#000000").unwrap();
        assert_eq!(contrast(parse_hex(&bg).unwrap(), black) < 4.0, dark);
    }
}

// Watching

const SOON: Duration = Duration::from_secs(5);

#[test]
fn the_watcher_reports_an_outside_edit_of_a_synced_preset_to_each_store_that_shows_it() {
    let dirs = Dirs::new();
    let stores = ["a", "b", "c"].map(|app| Arc::new(dirs.open(PLAIN, app)));
    stores[0].create_preset("P", Some(&values(json!({"accent": "#ff0000"}))), true).unwrap();
    stores[0].set_sync(true).unwrap();
    stores[1].apply(Some("p"), true).unwrap();
    let (tx, rx) = mpsc::channel();
    let watcher = watch::start(stores.to_vec(), move |i, version| _ = tx.send((i, version.to_string()))).unwrap();

    dirs.write("presets/p.toml", "schema = 2\nname = \"P\"\n[settings]\naccent = \"#0000ff\"\n");
    let mut got = [rx.recv_timeout(SOON).unwrap(), rx.recv_timeout(SOON).unwrap()];
    got.sort();
    assert_eq!(got.clone().map(|(i, _)| i), [0, 1]); // c does not use that preset
    assert_eq!(got[0].1, service::css(&stores[0]).version);
    assert!(dirs.read("b/appearance.toml").contains("accent = \"#0000ff\"")); // absorbed into the app's own file

    set(&stores[2], json!({"radius": 1})); // one app's own file concerns that app only
    assert_eq!(rx.recv_timeout(SOON).unwrap().0, 2);
    let text = dirs.read("c/appearance.toml") + "# a comment\n";
    dirs.write("c/appearance.toml", &text);
    assert!(rx.recv_timeout(Duration::from_millis(700)).is_err()); // nothing the app shows changed

    drop(watcher);
    std::thread::sleep(Duration::from_millis(100));
    set(&stores[2], json!({"radius": 2}));
    assert!(rx.recv_timeout(Duration::from_millis(700)).is_err());
}

#[test]
fn the_watcher_recovers_when_a_folder_vanishes() {
    let dirs = Dirs::new();
    let store = Arc::new(dirs.store());
    set(&store, json!({"radius": 1}));
    let (tx, rx) = mpsc::channel();
    let _watcher = watch::start(vec![store.clone()], move |_, version| _ = tx.send(version.to_string())).unwrap();
    fs::remove_dir_all(dirs.path("app")).unwrap();
    assert_eq!(rx.recv_timeout(SOON).unwrap(), service::css(&store).version); // back to the first look
    set(&store, json!({"radius": 2}));
    assert_eq!(rx.recv_timeout(SOON).unwrap(), service::css(&store).version);
    fs::remove_dir_all(dirs.path("presets")).unwrap();
    std::thread::sleep(Duration::from_secs(1));
    dirs.write("presets/mine.toml", "schema = 3\nname = \"Mine\"\n");
    assert_eq!(rx.recv_timeout(SOON).unwrap(), service::css(&store).version);
}

#[test]
fn a_color_of_its_own_stays_out_of_the_preset() {
    let dirs = Dirs::new();
    let open = |app: &str| Store::with_dirs(PLAIN, dirs.path(app), dirs.path("presets")).unwrap();
    let (a, b) = (open("a"), open("b"));
    let set = |store: &Store, key: &str, value: Value| store.patch(&json!({"settings": {key: value}})).unwrap();
    let value = |store: &Store, key: &str| store.state().values[key].clone();
    for store in [&a, &b] {
        store.apply(Some("graphite"), true).unwrap();
    }
    let (accent, surface) = (value(&a, "accent"), value(&a, "surface"));
    a.set_own_color("accent", true).unwrap();
    assert_eq!(value(&a, "accent"), accent, "keeping it changes nothing yet");
    assert!(a.set_own_color("radius", true).is_err());

    // Synced: neither side changes the other's accent; everything else still goes both ways.
    set(&a, "accent", json!("#ff0000"));
    set(&a, "radius", json!(3));
    set(&b, "accent", json!("#00ff00"));
    set(&b, "surface", json!("#123456"));
    a.absorb().unwrap();
    assert_eq!((value(&a, "accent"), value(&b, "accent")), (json!("#ff0000"), json!("#00ff00")));
    assert_eq!((value(&a, "surface"), value(&b, "radius")), (json!("#123456"), json!(3)));
    a.set_sync(true).unwrap();
    assert_eq!(value(&a, "accent"), "#ff0000", "starting the sync again");

    // Not synced: it does not count as a change, and discarding, updating and applying leave it.
    a.set_sync(false).unwrap();
    assert!(!a.state().modified);
    set(&a, "radius", json!(9));
    assert!(a.state().modified);
    a.save_preset().unwrap();
    assert_eq!((value(&b, "radius"), value(&b, "accent")), (json!(9), json!("#00ff00")));
    assert!(!a.state().modified);
    set(&a, "radius", json!(1));
    a.reset().unwrap();
    assert_eq!((value(&a, "radius"), value(&a, "accent")), (json!(9), json!("#ff0000")));
    a.apply(Some("glass-green"), false).unwrap();
    assert_eq!(value(&a, "accent"), "#ff0000");
    assert_ne!(value(&a, "surface"), surface);

    // Following again: a difference like any other, and with sync the preset's color at once.
    a.set_own_color("accent", false).unwrap();
    assert_eq!((value(&a, "accent"), a.state().modified), (json!("#ff0000"), true));
    a.apply(Some("graphite"), true).unwrap();
    assert_eq!(value(&a, "accent"), "#00ff00");
    a.set_own_color("accent", true).unwrap();
    set(&a, "accent", json!("#ff0000"));
    let undo = a.recorded(|| a.set_own_color("accent", false)).unwrap().unwrap();
    assert_eq!(value(&a, "accent"), "#00ff00");
    a.undo(undo).unwrap();
    assert_eq!((value(&a, "accent"), a.state().appearance.own_colors), (json!("#ff0000"), vec!["accent".to_string()]));
}

#[test]
fn a_color_of_its_own_keeps_the_value_it_has_in_each_mode() {
    let dirs = Dirs::new();
    dirs.write(
        "presets/two.toml",
        "schema = 3\n[settings]\naccent = \"#111111\"\n[settings.light.seeds]\naccent = \"#222222\"\n",
    );
    let store = Store::with_dirs(PLAIN, dirs.path("app"), dirs.path("presets")).unwrap();
    let light = || store.state().look.seeds_for("light").accent;
    store.apply(Some("two"), false).unwrap();
    store.set_own_color("accent", true).unwrap();
    assert_eq!(light(), "#222222");
    store.patch(&json!({"settings": {"accent": "#333333", "radius": 2}})).unwrap();
    assert_eq!(light(), "#333333");
    store.save_preset().unwrap();
    let preset = store.state().preset.unwrap().settings;
    assert_eq!((&preset.values["accent"], &preset.modes.light.seeds["accent"]), (&json!("#111111"), &json!("#222222")));
    store.apply(Some("graphite"), true).unwrap();
    assert_eq!(light(), "#333333");
}
