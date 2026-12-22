//! The Models page's commands, `docs/INTERFACES.md` section 2.4.
use std::collections::HashSet;
use std::process::Stdio;
use std::time::Duration;

use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};

use super::store::{self, BUILTIN, Locked};
use super::{
    AnswerRequest, Error, Limits, Message, Models, ProviderId, Result, Role, claude, http, ollama,
    openrouter,
};

const SECRET_NAMES: [&str; 4] = ["key", "api_key", "token", "secret"];

#[derive(Deserialize)]
struct Provider {
    provider: String,
}

#[derive(Deserialize)]
struct Key {
    provider: String,
    key: Option<String>,
}

#[derive(Deserialize)]
struct SavePreset {
    id: Option<String>,
    name: String,
    provider: Option<String>,
    model: Option<String>,
    reasoning: Option<String>,
}

#[derive(Deserialize)]
struct Id {
    id: String,
}

#[derive(Deserialize)]
struct SetTask {
    task: String,
    preset: String,
}

#[derive(Deserialize)]
struct Test {
    preset: String,
}

#[derive(Deserialize)]
struct Undo {
    id: Option<String>,
}

fn parse<T: DeserializeOwned>(args: Value) -> Result<T> {
    serde_json::from_value(args)
        .map_err(|e| Error::Config(format!("The request is not complete: {e}")))
}

fn problem(e: &Error) -> Value {
    json!({"kind": e.kind(), "message": e.to_string()})
}

fn cleaned(value: Option<String>) -> Option<String> {
    value
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

/// The reply of a changing command: its own fields and the history line it wrote, if any.
fn changed(mut reply: Value, change_id: Option<String>) -> Value {
    if let Some(id) = change_id {
        reply["change_id"] = json!(id);
    }
    reply
}

pub(super) async fn command(models: &Models, cmd: &str, args: Value) -> Result<Value> {
    match cmd {
        "get" => get(models),
        "provider_status" => status(models, &parse::<Provider>(args)?.provider).await,
        "set_key" => set_key(models, parse(args)?),
        "set_provider" => set_provider(models, parse(args)?),
        "save_preset" => save_preset(models, parse(args)?),
        "delete_preset" => delete_preset(models, &parse::<Id>(args)?.id),
        "set_task" => set_task(models, parse(args)?),
        "test" => Ok(test(models, &parse::<Test>(args)?.preset).await),
        "history" => Ok(json!(models.store.lock()?.history()?)),
        "undo" => undo(models, parse::<Undo>(args)?.id),
        _ => Err(Error::Config(format!("Unknown command: {cmd}."))),
    }
}

fn get(models: &Models) -> Result<Value> {
    let mut doc = models.store.read()?;
    if let Some(providers) = doc["providers"].as_object_mut() {
        for settings in providers.values_mut().filter_map(Value::as_object_mut) {
            settings.retain(|name, _| !SECRET_NAMES.contains(&name.as_str()));
        }
    }
    let has_key = models.secrets.get("openrouter")?.is_some();
    let ids: Vec<String> = store::tasks(&doc)
        .map(|t| t.keys().cloned().collect())
        .unwrap_or_default();
    for id in ids {
        let found = store::resolve(&doc, &id, None).and_then(|found| {
            if found.provider == ProviderId::Openrouter && !has_key {
                Err(Error::NotConnected("No OpenRouter key is saved.".into()))
            } else {
                Ok(found)
            }
        });
        doc["tasks"][&id]["resolved"] = match found {
            Ok(r) => json!({"provider": r.provider, "model": r.model, "reasoning": r.reasoning}),
            Err(e) => json!({"provider": null, "model": null, "reasoning": null,
                             "problem": problem(&e)}),
        };
    }
    Ok(doc)
}

async fn status(models: &Models, provider: &str) -> Result<Value> {
    let id = store::provider_id(provider)?;
    let doc = models.store.read()?;
    let settings = &doc["providers"][provider];
    let off = |detail: String| json!({"connected": false, "detail": detail});
    Ok(match id {
        ProviderId::Claude => {
            let program = settings["program"].as_str().filter(|p| !p.is_empty());
            match claude_status(program).await {
                Ok(detail) => json!({"connected": true, "detail": detail}),
                Err(e) => off(e.to_string()),
            }
        }
        ProviderId::Openrouter => {
            let key = models.secrets.get("openrouter")?;
            let saved = key.is_some();
            let mut reply = match key {
                None => off("No key is saved.".into()),
                Some(key) => openrouter_status(models, key).await?,
            };
            reply["key_saved"] = json!(saved);
            reply
        }
        ProviderId::Ollama => {
            let api = ollama::Ollama {
                client: http::client(false)?,
                base: settings["base_url"]
                    .as_str()
                    .filter(|u| !u.is_empty())
                    .unwrap_or(store::OLLAMA_URL)
                    .to_string(),
            };
            let names = match api.names().await {
                Ok(names) => names,
                Err(e) => return Ok(off(e.to_string())),
            };
            let chosen: HashSet<&str> = store::presets(&doc)
                .iter()
                .filter(|p| p["provider"] == "ollama")
                .filter_map(|p| p["model"].as_str())
                .collect();
            let mut detail = format!("Ollama is running at {}.", api.base);
            let mut entries = Vec::new();
            for name in names {
                // A model that cannot be described is still listed.
                let show = api.show(&name).await.ok();
                if chosen.contains(name.as_str())
                    && let Some(length) = show.as_ref().and_then(|s| s.context_length)
                {
                    detail.push_str(&format!(
                        " {name}: handles about {} tokens.",
                        grouped(length)
                    ));
                }
                let info = show.map(|s| s.info).unwrap_or_default();
                let mut found = entry(name, &info);
                found["supports"]["web_search"] = json!(false);
                entries.push(found);
            }
            json!({"connected": true, "detail": detail, "models": entries})
        }
    })
}

async fn openrouter_status(models: &Models, key: String) -> Result<Value> {
    let api = openrouter::OpenRouter {
        client: http::client(true)?,
        base: models.openrouter_url.clone(),
        key,
    };
    let listed = async {
        api.check_key().await?;
        api.models().await
    };
    Ok(match listed.await {
        Ok(list) => {
            let entries: Vec<Value> = list
                .into_iter()
                .map(|(id, info)| entry(id, &info))
                .collect();
            json!({"connected": true, "detail": "The key works.", "models": entries})
        }
        Err(e) => json!({"connected": false, "detail": e.to_string()}),
    })
}

/// `8192` as `8,192`.
fn grouped(number: u64) -> String {
    let digits = number.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn entry(id: String, info: &http::ModelInfo) -> Value {
    let mut supports = Map::new();
    for (name, value) in [("tools", info.tools), ("schema", info.schema)] {
        if let Some(value) = value {
            supports.insert(name.into(), json!(value));
        }
    }
    let mut entry = json!({"id": id, "supports": supports});
    if let Some(levels) = &info.reasoning_levels {
        entry["reasoning_levels"] = json!(levels);
    }
    entry
}

/// Asks the program whether it is there and signed in. No model is called.
async fn claude_status(program: Option<&str>) -> Result<String> {
    let program = claude::find_program(program.map(std::path::Path::new))?;
    let mut command = claude::command(&program);
    command
        .args(["auth", "status"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let output = tokio::time::timeout(Duration::from_secs(20), command.output())
        .await
        .map_err(|_| Error::NotConnected("Claude Code did not reply.".into()))?
        .map_err(|e| Error::NotConnected(format!("Claude Code could not be started: {e}")))?;
    // Only this one field is used; the reply also names the account.
    let reply: Value = serde_json::from_slice(&output.stdout).unwrap_or(Value::Null);
    match reply["loggedIn"].as_bool() {
        Some(true) => Ok("Claude Code is installed and signed in.".into()),
        Some(false) => Err(Error::NotConnected(
            "Claude Code is installed but not signed in.".into(),
        )),
        None => Err(Error::NotConnected(
            "Claude Code did not say whether it is signed in.".into(),
        )),
    }
}

fn set_key(models: &Models, args: Key) -> Result<Value> {
    if store::provider_id(&args.provider)? != ProviderId::Openrouter {
        return Err(Error::Config("This provider does not use a key.".into()));
    }
    match args.key {
        Some(key) if !key.trim().is_empty() => models.secrets.set("openrouter", key.trim())?,
        Some(_) => return Err(Error::Config("The key is empty.".into())),
        None => models.secrets.delete("openrouter")?,
    }
    Ok(json!({}))
}

/// The lock and the file as it is under it.
fn open(models: &Models) -> Result<(Locked, Value)> {
    let locked = models.store.lock()?;
    let doc = locked.read()?;
    Ok((locked, doc))
}

fn set_provider(models: &Models, mut args: Map<String, Value>) -> Result<Value> {
    let provider = args
        .remove("provider")
        .and_then(|p| p.as_str().map(str::to_string))
        .ok_or_else(|| Error::Config("No provider was named.".into()))?;
    let allowed: &[&str] = match store::provider_id(&provider)? {
        ProviderId::Claude => &["program"],
        ProviderId::Openrouter => &[],
        ProviderId::Ollama => &["base_url"],
    };
    for (name, value) in &args {
        if !allowed.contains(&name.as_str()) || !(value.is_string() || value.is_null()) {
            return Err(Error::Config(format!("{name} cannot be set here.")));
        }
    }
    let (locked, doc) = open(models)?;
    let target = format!("provider:{provider}");
    let mut settings = store::target_value(&doc, &target);
    for (name, value) in args {
        settings[name] = value;
    }
    let what = format!("Changed the {provider} settings");
    let id = locked.apply(&models.app, &what, None, doc, vec![(target, settings)])?;
    Ok(changed(json!({}), id))
}

fn save_preset(models: &Models, args: SavePreset) -> Result<Value> {
    let name = args.name.trim().to_string();
    if name.is_empty() {
        return Err(Error::Config("Give the preset a name.".into()));
    }
    let provider = cleaned(args.provider);
    if let Some(provider) = &provider {
        store::provider_id(provider)?;
    }
    let (locked, doc) = open(models)?;
    let (id, mut preset, verb) = match args.id {
        Some(id) => {
            let old = store::preset(&doc, &id)
                .cloned()
                .ok_or_else(|| Error::Conflict("That preset no longer exists.".into()))?;
            if old["builtin"] == true && old["name"] != name.as_str() {
                return Err(Error::Config("This preset cannot be renamed.".into()));
            }
            (id, old, "Changed")
        }
        None => {
            let id = store::slug(&doc, &name);
            let new = json!({"id": id, "builtin": false});
            (id, new, "Added")
        }
    };
    preset["name"] = json!(name);
    preset["provider"] = json!(provider);
    preset["model"] = json!(cleaned(args.model));
    preset["reasoning"] = json!(cleaned(args.reasoning));
    let what = format!("{verb} the preset {name}");
    let wanted = vec![(format!("preset:{id}"), preset)];
    let change = locked.apply(&models.app, &what, None, doc, wanted)?;
    Ok(changed(json!({"id": id}), change))
}

fn delete_preset(models: &Models, id: &str) -> Result<Value> {
    let (locked, doc) = open(models)?;
    let preset = store::preset(&doc, id)
        .ok_or_else(|| Error::Conflict("That preset no longer exists.".into()))?;
    if preset["builtin"] == true || BUILTIN.iter().any(|(b, _)| *b == id) {
        return Err(Error::Config("This preset cannot be deleted.".into()));
    }
    let what = format!(
        "Deleted the preset {}",
        preset["name"].as_str().unwrap_or(id)
    );
    let mut wanted = vec![(format!("preset:{id}"), Value::Null)];
    let mut reset = Vec::new();
    for (task, found) in store::tasks(&doc).into_iter().flatten() {
        if found["preset"] == id {
            wanted.push((format!("task:{task}"), found["starts_at"].clone()));
            reset.push(task.clone());
        }
    }
    let change = locked.apply(&models.app, &what, None, doc, wanted)?;
    Ok(changed(json!({"reset_tasks": reset}), change))
}

fn set_task(models: &Models, args: SetTask) -> Result<Value> {
    let (locked, doc) = open(models)?;
    let task = store::tasks(&doc)
        .and_then(|t| t.get(&args.task))
        .ok_or_else(|| Error::Config(format!("The task {} is not registered.", args.task)))?;
    if store::preset(&doc, &args.preset).is_none() {
        return Err(Error::Conflict("That preset no longer exists.".into()));
    }
    let what = format!(
        "Changed the preset of {}",
        task["name"].as_str().unwrap_or(&args.task)
    );
    let wanted = vec![(format!("task:{}", args.task), json!(args.preset))];
    let change = locked.apply(&models.app, &what, None, doc, wanted)?;
    Ok(changed(json!({}), change))
}

fn undo(models: &Models, id: Option<String>) -> Result<Value> {
    let (locked, doc) = open(models)?;
    let history = locked.history()?;
    // Newest first, so an undo that was itself undone does not count.
    let mut undone = HashSet::new();
    for entry in history.iter().rev() {
        if let Some(target) = &entry.undoes
            && !undone.contains(&entry.id)
        {
            undone.insert(target.clone());
        }
    }
    let entry = match &id {
        Some(id) => history.iter().find(|e| &e.id == id),
        None => history
            .iter()
            .rev()
            .find(|e| e.undoes.is_none() && !undone.contains(&e.id)),
    }
    .ok_or_else(|| Error::Config("There is no such change to undo.".into()))?;
    if undone.contains(&entry.id) {
        return Err(Error::Conflict("That change was already undone.".into()));
    }
    let mut wanted = Vec::new();
    for change in &entry.changes {
        if store::target_value(&doc, &change.target) != change.after {
            return Err(Error::Conflict(
                "It has been changed since, so it was left as it is.".into(),
            ));
        }
        wanted.push((change.target.clone(), change.before.clone()));
    }
    // Undoing must not leave a task pointing at a preset that is gone.
    let later = |target: &str| {
        wanted
            .iter()
            .find(|(t, _)| t == target)
            .map_or_else(|| store::target_value(&doc, target), |(_, v)| v.clone())
    };
    for (task, _) in store::tasks(&doc).into_iter().flatten() {
        if let Some(preset) = later(&format!("task:{task}")).as_str()
            && later(&format!("preset:{preset}")).is_null()
        {
            return Err(Error::Conflict(
                "A task uses that preset, so the change was left as it is.".into(),
            ));
        }
    }
    let what = format!("Undid: {}", entry.what);
    let change = locked.apply(&models.app, &what, Some(entry.id.clone()), doc, wanted)?;
    Ok(changed(json!({}), change))
}

async fn test(models: &Models, preset: &str) -> Value {
    let request = AnswerRequest {
        messages: vec![Message {
            role: Role::User,
            content: "Reply with the single word OK.".into(),
        }],
        limits: Limits {
            max_seconds: 120,
            ..Limits::default()
        },
        ..AnswerRequest::default()
    };
    let answered = async {
        let doc = models.store.read()?;
        let name = store::preset(&doc, preset)
            .and_then(|p| p["name"].as_str())
            .unwrap_or(preset)
            .to_string();
        let resolved = store::resolve_preset(&doc, preset, &name)?;
        let target = models.target(&doc, resolved, Vec::new())?;
        super::agent::answer(target, request).await
    };
    match answered.await {
        Ok(answer) => json!({"ok": true, "text": answer.text}),
        Err(e) => json!({"ok": false, "error": problem(&e)}),
    }
}
