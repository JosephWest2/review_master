//! One registry drives the file, both callers, discovery and runtime settings.
mod layers;
mod registry;
use crate::operations::{self, Action, Operation};
use layers::{Project, User, View};
use registry::*;
use rvw_core::{Error, Result, Settings, Store};
use rvw_git::{Budgets, Configuration, Policy, Reader};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::{Arc, RwLock},
    time::Duration,
};

fn invalid(message: impl Into<String>) -> Error {
    Error::Invalid(message.into())
}

#[derive(Clone, Default)]
pub struct Snapshot(User);
impl Snapshot {
    pub fn read(dir: &Path) -> Result<Self> {
        Ok(Self(User::read(dir)?))
    }
    fn view(&self) -> View<'_> {
        View::new(&self.0, "")
    }
    pub fn number(&self, key: &str) -> usize {
        self.view().number(key)
    }
    pub fn text(&self, key: &str) -> String {
        self.view().value(key).as_str().unwrap_or_default().into()
    }
    // Placeholder for decoding an omitted mode. The kind resolves the
    // actual default after the store checks for a keyed replay.
    pub(crate) fn builtin_mode() -> Value {
        REGISTRY["review.default_mode"].default.clone()
    }
    pub fn instructions(&self) -> String {
        self.text("guidance.instructions")
    }
    pub fn description(&self, op: &Operation) -> String {
        self.text(&format!("guidance.tools.{}", op.name))
    }
    pub fn tool(&self, op: &Operation) -> Value {
        let mut v = op.tool();
        v["description"] = json!(self.description(op));
        v
    }
    pub(crate) fn runtime(&self) -> Settings {
        Settings {
            browser_idle_ms: self.number("browser.idle_days") as i64 * 86400000,
            undo_ms: self.number("review.undo_ms") as u32,
            claim_ms: self.number("review.claim_ms") as u32,
            effect_timeout_ms: self.number("effect_timeout_ms") as u32,
            hold_comments: self.view().value("review.hold_comments") == true,
            auto_resolve: self.view().value("review.auto_resolve") == true,
            ..Settings::default()
        }
    }
}

pub struct Manager {
    dir: PathBuf,
    current: Arc<RwLock<Snapshot>>,
    // One writer covers file reloads, compare-and-undo and the durable event.
    writer: tokio::sync::Mutex<()>,
    keyring: Arc<dyn Vault>,
    store: Store,
}

pub struct Live(pub Arc<RwLock<Snapshot>>);
impl Configuration for Live {
    fn budgets(&self) -> Budgets {
        let s = self.0.read().unwrap();
        Budgets {
            timeout_ms: s.number("git.timeout_ms"),
            bytes: s.number("git.bytes"),
            files: s.number("git.files"),
            diff_lines: s.number("git.diff_lines"),
            cache_days: s.number("git.cache_days"),
            file_bytes: s.number("git.file_bytes"),
            diff_bytes: s.number("git.diff_bytes"),
            untracked: s.number("git.untracked"),
            extra_bytes: s.number("git.extra_bytes"),
            stats_files: s.number("git.stats_files"),
            batch_bytes: s.number("git.batch_bytes"),
            rename_pairs: s.number("git.rename_pairs"),
            similarity: s.number("git.similarity"),
        }
    }
    fn policy(&self, reader: &Reader) -> Result<Policy> {
        let s = self.0.read().unwrap().clone();
        let project = Project::load(reader, &s.0)?;
        View::project(&s.0, &project).policy()
    }
}

trait Vault: Send + Sync {
    fn replace(&self, credential: Option<(&str, &str)>) -> Result<()>;
}
struct Keyring(String);
impl Vault for Keyring {
    fn replace(&self, credential: Option<(&str, &str)>) -> Result<()> {
        let unavailable =
            |_| invalid("Cannot update the system keyring. Check that it is unlocked.");
        let entry = keyring::Entry::new("review-master", &self.0).map_err(unavailable)?;
        match credential {
            Some((address, key)) => entry
                .set_password(&json!({"address":address,"key":key}).to_string())
                .map_err(unavailable),
            None => match entry.delete_credential() {
                Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
                Err(e) => Err(unavailable(e)),
            },
        }
    }
}

fn put(user: &mut User, scope: &str, key: &str, value: Value) {
    let values = user.0.entry(scope.to_owned()).or_default();
    if value.is_null() {
        values.remove(key);
        if values.is_empty() {
            user.0.remove(scope);
        }
    } else {
        values.insert(key.into(), value);
    }
}
fn at<'a>(user: &'a User, scope: &str, key: &str) -> &'a Value {
    user.0
        .get(scope)
        .and_then(|m| m.get(key))
        .unwrap_or(&Value::Null)
}

impl Manager {
    pub async fn open(
        dir: PathBuf,
        store: Store,
        current: Arc<RwLock<Snapshot>>,
    ) -> Result<Arc<Self>> {
        let mut saved = User::default();
        for event in store.settings_events(0, Duration::ZERO).await? {
            for c in event["changes"].as_array().unwrap() {
                put(
                    &mut saved,
                    c["scope"].as_str().unwrap(),
                    c["key"].as_str().unwrap(),
                    c["new"].clone(),
                );
            }
        }
        *current.write().unwrap() = Snapshot(saved);
        let keyring = Arc::new(Keyring(
            blake3::hash(dir.as_os_str().as_encoded_bytes()).to_string(),
        ));
        let manager = Arc::new(Self {
            dir,
            store,
            current,
            writer: Default::default(),
            keyring,
        });
        manager
            .store
            .update_settings(manager.snapshot().runtime())
            .await?;
        let _ = manager.reload().await;
        let weak = Arc::downgrade(&manager);
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_millis(500)).await;
                let Some(manager) = weak.upgrade() else { break };
                let _ = manager.reload().await;
            }
        });
        Ok(manager)
    }
    pub fn snapshot(&self) -> Snapshot {
        self.current.read().unwrap().clone()
    }
    pub async fn reload(&self) -> Result<()> {
        let _lock = self.writer.lock().await;
        self.refresh().await
    }
    async fn refresh(&self) -> Result<()> {
        let dir = self.dir.clone();
        let mut file = tokio::task::spawn_blocking(move || User::read(&dir))
            .await
            .map_err(|_| Error::Panic)??;
        let old = self.snapshot().0;
        put(&mut file, "", SECRET, at(&old, "", SECRET).clone());
        if old != file {
            self.commit("file".into(), file, None, None, None).await?;
        }
        Ok(())
    }
    async fn commit(
        &self,
        by: String,
        mut next: User,
        secret: Option<String>,
        project: Option<Project>,
        undo: Option<i64>,
    ) -> Result<Value> {
        let old = self.snapshot().0;
        let address = View::new(&next, "").value(ADDRESS);
        let replacing = secret.is_some();
        if replacing && address.as_str().unwrap().trim().is_empty() {
            return Err(invalid("Set assistant.address with the key"));
        }
        if !replacing && address != View::new(&old, "").value(ADDRESS) {
            put(&mut next, "", SECRET, Value::Null)
        }
        next.validate()?;
        if let Some(p) = &project {
            View::project(&next, p).policy()?;
        }
        let mut changes = vec![];
        let mut restart = false;
        let mut keyring = false;
        let mut write = false;
        let keys = |user: &User| {
            user.0
                .iter()
                .flat_map(|(s, v)| v.keys().map(move |k| (s.clone(), k.clone())))
                .collect::<BTreeSet<_>>()
        };
        for (scope, key) in keys(&old).union(&keys(&next)) {
            let previous = at(&old, scope, key);
            let new = at(&next, scope, key);
            if previous == new && !(key == SECRET && replacing) {
                continue;
            }
            let d = declaration(key)?;
            restart |= d.restart;
            keyring |= d.secret;
            write |= !d.secret;
            let effective = |u: &User| {
                let view = if let Some(p) = &project
                    && p.scope == *scope
                {
                    View::project(u, p)
                } else {
                    View::new(u, scope)
                };
                let (value, source) = view.resolve(key);
                if source == "repository"
                    && (key == GUIDELINES || key == RUBRIC || key.starts_with(SET))
                {
                    Value::Null
                } else {
                    value
                }
            };
            changes.push(json!({"scope":scope,"key":key,"old":previous,"new":new,"before":effective(&old),"after":effective(&next),"restart":d.restart}));
        }
        if changes.is_empty() {
            return Ok(json!({"id":0,"changes":[],"restart":false}));
        }
        let dir = self.dir.clone();
        let vault = self.keyring.clone();
        let edit_file = by != "file" && write;
        let next = tokio::task::spawn_blocking(move || {
            if edit_file {
                next.write(&dir)?
            }
            if keyring
                && let Err(e) =
                    vault.replace(secret.as_deref().map(|k| (address.as_str().unwrap(), k)))
            {
                if edit_file {
                    old.write(&dir)?
                }
                return Err(e);
            }
            Ok::<_, Error>(Snapshot(next))
        })
        .await
        .map_err(|_| Error::Panic)??;
        let mut data = json!({"changes":changes,"restart":restart,"undo_of":undo});
        let id = self
            .store
            .apply_settings(next.runtime(), Some((by, data.clone())))
            .await?;
        *self.current.write().unwrap() = next;
        data["id"] = json!(id);
        Ok(data)
    }

    async fn undo(&self, by: String, id: Option<i64>) -> Result<Value> {
        let log = self.store.settings_events(0, Duration::ZERO).await?;
        let index = log
            .iter()
            .rposition(|e| id.is_none_or(|n| e["id"] == n))
            .ok_or_else(|| invalid("No such settings change"))?;
        let mut next = self.snapshot().0;
        for change in log[index]["changes"].as_array().unwrap() {
            let key = change["key"].as_str().unwrap();
            let scope = change["scope"].as_str().unwrap();
            if let Some(later) = log[index + 1..].iter().find(|e| {
                e["changes"].as_array().unwrap().iter().any(|c| {
                    (c["key"] == key || (key == ADDRESS && c["key"] == SECRET))
                        && c["scope"] == scope
                })
            }) {
                return Err(Error::SettingsConflict(format!(
                    "{key} was changed again by change {}",
                    later["id"]
                )));
            }
            put(
                &mut next,
                scope,
                key,
                if key == SECRET {
                    Value::Null
                } else {
                    change["old"].clone()
                },
            );
        }
        self.commit(by, next, None, None, log[index]["id"].as_i64())
            .await
    }

    pub async fn execute(
        self: &Arc<Self>,
        action: Action,
        by: String,
        reader: Option<Reader>,
        input: Value,
    ) -> Result<Value> {
        // Finish a started write even if its caller disconnects.
        let manager = self.clone();
        tokio::spawn(async move { manager.run(action, by, reader, input).await })
            .await
            .map_err(|_| Error::Panic)?
    }
    async fn run(
        &self,
        action: Action,
        by: String,
        reader: Option<Reader>,
        mut input: Value,
    ) -> Result<Value> {
        use Action::*;
        let _lock = self.writer.lock().await;
        let error = self.refresh().await.err();
        if matches!(action, Change | Undo | Unset)
            && let Some(e) = error
        {
            return Err(e);
        }
        let snapshot = self.snapshot();
        let mut user = snapshot.0.clone();
        let project = if let Some(reader) = reader {
            let copy = user.clone();
            Some(
                tokio::task::spawn_blocking(move || Project::load(&reader, &copy))
                    .await
                    .map_err(|_| Error::Panic)??,
            )
        } else {
            None
        };
        let scope = project.as_ref().map_or("", |p| p.scope.as_str());
        let view = project
            .as_ref()
            .map_or_else(|| View::new(&user, ""), |p| View::project(&user, p));
        let mut result = match action {
            Schema => {
                let mut entries = REGISTRY.clone();
                for key in user.0.values().flat_map(|values| values.keys()) {
                    if key.starts_with(SET) {
                        entries.insert(key.clone(), declaration(key)?);
                    }
                }
                json!({"settings":entries.into_values().collect::<Vec<_>>()})
            }
            Guidelines => view.guidelines()?,
            Guidance => {
                json!({"instructions":snapshot.instructions(),"tools":operations::OPERATIONS.iter().filter(|o|o.mcp()).map(|o|(o.name,snapshot.description(o))).collect::<BTreeMap<_,_>>(),"guidelines":view.guidelines()?})
            }
            Log => json!({"events":self.store.settings_events(0,Duration::ZERO).await?}),
            Undo => return self.undo(by, input["id"].as_i64()).await,
            Change | Unset => {
                if action == Unset {
                    input["changes"] = json!([{"key":input["setting"]}])
                }
                let changes = input["changes"]
                    .as_array_mut()
                    .filter(|a| !a.is_empty())
                    .ok_or_else(|| invalid("Supply a nonempty changes array"))?;
                let mut seen = BTreeSet::new();
                let mut secret = None;
                for c in changes {
                    let fields = c
                        .as_object_mut()
                        .ok_or_else(|| invalid("Expected a change object"))?;
                    let value = fields.remove("value").unwrap_or_default();
                    let key = fields
                        .get("key")
                        .and_then(Value::as_str)
                        .ok_or_else(|| invalid("Expected a setting key"))?;
                    let d = declaration(key)?;
                    if fields.len() != 1 || !seen.insert(key.to_owned()) {
                        return Err(invalid("Use each key once with an optional value"));
                    }
                    if d.scope == "global" && !scope.is_empty() {
                        return Err(invalid(format!("{key} is global")));
                    }
                    if !value.is_null() {
                        d.check(&value)?
                    }
                    if d.secret && !value.is_null() {
                        secret = Some(value.as_str().unwrap().to_owned());
                        put(&mut user, scope, key, json!(true))
                    } else {
                        put(&mut user, scope, key, value)
                    }
                }
                return self.commit(by, user, secret, project, None).await;
            }
            Find | GetSetting | SettingsList => {
                let words = input["query"].as_str().unwrap_or("").to_lowercase();
                let mut keys = view.keys();
                if let Some(k) = input["setting"].as_str() {
                    keys = BTreeSet::from([k]);
                }
                if let Some(list) = input["keys"].as_array() {
                    keys = list
                        .iter()
                        .map(|v| v.as_str().ok_or_else(|| invalid("Expected setting names")))
                        .collect::<Result<_>>()?;
                }
                let mut values = vec![];
                for key in keys {
                    let d = declaration(key)?;
                    let text = format!("{} {} {}", key, d.description, d.aliases).to_lowercase();
                    if !words.split_whitespace().all(|w| text.contains(w)) {
                        continue;
                    }
                    let (mut value, layer) = view.resolve(key);
                    if input["modified"] == true && value == d.default {
                        continue;
                    }
                    if layer == "repository"
                        && (key == GUIDELINES || key == RUBRIC || key.starts_with(SET))
                    {
                        value = Value::Null;
                    }
                    let mut row = serde_json::to_value(d)?;
                    row["value"] = value;
                    row["layer"] = json!(layer);
                    values.push(row);
                }
                json!({"settings":values})
            }
            _ => return Err(invalid("Unknown settings operation")),
        };
        if error.is_some() && !matches!(action, Guidance | Guidelines) {
            result["file_error"] = json!("Invalid settings file. Keeping the last valid settings.")
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests;
