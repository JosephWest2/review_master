//! One registry drives the file, both callers, discovery and runtime settings.
mod edit;
mod layers;
mod registry;
mod shortcuts;
use crate::operations::{self, Action, Operation};
pub(crate) use layers::agent_rules;
use layers::{Project, User, View};
use registry::*;
pub(crate) use registry::{COMPARE, declaration};
use rvw_core::{Error, Result, Settings, Store};
use rvw_git::{Budgets, Code, Configuration, Policy, ProjectRevision, Reader};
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
pub struct Snapshot(User, BTreeMap<String, BTreeMap<String, i64>>);
impl Snapshot {
    pub fn read(dir: &Path) -> Result<Self> {
        Ok(Self(User::read(dir)?, Default::default()))
    }
    pub fn configured_port(config: &Path, data: &Path) -> Result<Option<u16>> {
        let port = match Self::read(config) {
            Ok(settings) => at(&settings.0, "", "server.port").clone(),
            // Match Manager::open when the file cannot replace the saved snapshot.
            Err(_) => Store::saved_global_setting(&data.join("reviews.sqlite"), "server.port")?,
        };
        Ok(port.as_u64().map(|p| p as u16))
    }
    fn record(&mut self, changes: &Value, id: i64) {
        for change in changes.as_array().unwrap() {
            let scope = change["scope"].as_str().unwrap();
            let key = change["key"].as_str().unwrap();
            self.1
                .entry(scope.into())
                .or_default()
                .insert(key.into(), id);
        }
    }
    fn revision(&self, key: &str) -> i64 {
        self.1
            .get("")
            .and_then(|m| m.get(key))
            .copied()
            .unwrap_or(0)
    }
    fn view(&self) -> View<'_> {
        View::new(&self.0, "")
    }
    /// The value for a repository, and the layer it is from. This leaves out the
    /// repository's own file, so only for a setting that none may hold there.
    pub(crate) fn resolve(&self, scope: &str, key: &str) -> (Value, &'static str) {
        View::new(&self.0, scope).resolve(key)
    }
    pub fn number(&self, key: &str) -> usize {
        self.view().number(key)
    }
    pub(crate) fn editor(&self) -> Vec<String> {
        serde_json::from_value(self.view().value(EDITOR)).expect("validated editor command")
    }
    pub fn text(&self, key: &str) -> String {
        self.view().value(key).as_str().unwrap_or_default().into()
    }
    /// Whether the person wants pages in a browser and not in the desktop app.
    pub fn in_browser(&self) -> bool {
        self.view().value("browser.open") == true
    }
    // Placeholder for decoding an omitted mode. The kind resolves the
    // actual default after the store checks for a keyed replay.
    pub(crate) fn builtin_mode() -> Value {
        REGISTRY["review.default_mode"].default.clone()
    }
    pub(crate) fn value(&self, key: &str) -> Value {
        self.view().value(key)
    }
    /// The value in one repository, whose own files can set it.
    pub(crate) fn value_in(&self, reader: &Reader, key: &str) -> Result<Value> {
        let project = Project::load(reader, &self.0)?;
        Ok(View::project(&self.0, &project).resolve(key).0)
    }
    pub fn instructions(&self) -> String {
        let guidance = self.text("guidance.instructions");
        // First, because some clients cut long instructions short.
        match self.standing_instructions() {
            Some(standing) => format!("{standing}\n\n{guidance}"),
            None => guidance,
        }
    }
    /// The person's own instructions, worded the same wherever an agent gets them.
    pub fn standing_instructions(&self) -> Option<String> {
        let text = self.text(STANDING);
        let text = text.trim();
        (!text.is_empty()).then(|| {
            format!("Standing instructions from the person using Review Master, for every agent:\n{text}")
        })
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

// Looks for installed editors. A test replaces it with a slow search.
type Editors = Arc<dyn Fn() -> Vec<crate::editors::Suggestion> + Send + Sync>;

pub struct Manager {
    dir: PathBuf,
    current: Arc<RwLock<Snapshot>>,
    // One writer covers file reloads, compare-and-undo and the durable event.
    writer: tokio::sync::Mutex<Pending>,
    audit: tokio::sync::watch::Sender<()>,
    keyring: Arc<dyn Vault>,
    editors: Editors,
    pub(crate) store: Store,
    code: Arc<Code>,
    diagnostics: std::sync::Mutex<Diagnostics>,
}

/// What was wrong with the person's files at their last read.
#[derive(Clone, Default, PartialEq)]
struct Diagnostics {
    // The whole of config.toml could not be used.
    error: Option<String>,
    problems: Vec<layers::Problem>,
    stylesheet: Option<String>,
    // The address in use is the last one, and config.toml does not say it.
    address_kept: bool,
}
impl Diagnostics {
    fn rejected(&self) -> layers::Rejected {
        let mut rows = layers::rejected(&self.problems);
        if let Some(reason) = &self.stylesheet {
            rows.entry(STYLESHEET.into())
                .or_default()
                .push(json!({"file":layers::STYLESHEET_FILE, "reason":reason}));
        }
        rows
    }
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
        project.policy(reader, &s)
    }
}

mod vault;
pub use vault::keyring_helper;
use vault::{Keyring, Vault};

#[derive(Default)]
enum Cleanup {
    #[default]
    None,
    Scheduled,
    // A deletion may have failed. Only an explicit unset should prompt again.
    Retry,
}

#[derive(Default)]
struct Pending {
    reserved: BTreeSet<String>,
    cleanup: Cleanup,
    // A mixed batch must fit on disk before it can replace a credential.
    // Independent writers keep this unpublished file up to date.
    staged: Option<(Vec<Value>, Value, edit::Staged)>,
    source: Option<String>,
    // The next change writes the address also when it is the one in use.
    write_address: bool,
}
type Writer<'a> = tokio::sync::MutexGuard<'a, Pending>;

type Revisions = BTreeMap<String, [ProjectRevision; 2]>;

enum Source {
    File(Revisions),
    Caller(String),
}

fn capture_revisions(code: &Code, old: &User, next: &User, scopes: BTreeSet<String>) -> Revisions {
    let mut revisions = Revisions::new();
    for scope in scopes {
        let before = View::new(old, &scope).value(BRANCH);
        let after = View::new(next, &scope).value(BRANCH);
        let pair = code
            .reader(&scope)
            .and_then(|r| r.project_revisions(before.as_str().unwrap(), after.as_str().unwrap()))
            .unwrap_or_default();
        revisions.insert(scope, pair);
    }
    revisions
}

// History keeps a key the registry no longer declares, but the settings do not.
// Otherwise every later list, change and undo would fail on it.
fn apply_changes(user: &mut User, changes: &[Value]) {
    for c in changes {
        if declaration(c["key"].as_str().unwrap()).is_err() {
            continue;
        }
        put(
            user,
            c["scope"].as_str().unwrap(),
            c["key"].as_str().unwrap(),
            c["new"].clone(),
        );
    }
}

fn put(user: &mut User, scope: &str, key: &str, value: Value) {
    let values = user.0.entry(scope.to_owned()).or_default();
    if value.is_null() || key == STYLESHEET && value == "" {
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

fn compare(change: &mut Value, old: &User, next: &User, projects: &[(&Project, &Project)]) {
    let scope = change["scope"].as_str().unwrap();
    let key = change["key"].as_str().unwrap();
    let pair = projects.iter().find(|(p, _)| p.scope == scope);
    let effective = |user: &User, project: Option<&Project>| {
        let view = project.map_or_else(|| View::new(user, scope), |p| View::project(user, p));
        let withheld = layers::withheld(key, view.resolve(key).1);
        (view.history_value(key), withheld)
    };
    let (before, before_withheld) = effective(old, pair.map(|p| p.0));
    let (after, after_withheld) = effective(next, pair.map(|p| p.1));
    let mut unavailable = Vec::new();
    if before.is_none() {
        unavailable.push("before");
    }
    if after.is_none() {
        unavailable.push("after");
    }
    change["before"] = before.unwrap_or_default();
    change["after"] = after.unwrap_or_default();
    for (side, why) in [("before", before_withheld), ("after", after_withheld)] {
        if let Some(why) = why {
            change["withheld"][side] = json!(why);
        }
    }
    if !unavailable.is_empty() {
        change["history_unavailable"] = json!(unavailable);
    }
}

// A search result for an agent. Naming the key gives the whole declaration.
fn brief(d: &Declaration, value: Value, layer: &str, rejected: Option<&Vec<Value>>) -> Value {
    const LONG: usize = 80;
    let mut row = json!({"key":d.key,"label":d.label});
    let text = value.as_str().map_or(value.to_string(), str::to_owned);
    // A cut text under "value" could be saved back as the whole one.
    if text.chars().count() > LONG {
        row["value_start"] = json!(text.chars().take(LONG).collect::<String>());
    } else {
        row["value"] = value;
    }
    if layer != "default" {
        row["layer"] = json!(layer);
    }
    if let Some(problems) = rejected {
        let reason = |p: &Value| {
            let reason = p["reason"].as_str().unwrap();
            match p["scope"].as_str().unwrap_or_default() {
                "" => json!(reason),
                repo => json!(format!("For the repository {repo}: {reason}")),
            }
        };
        row["rejected"] = problems.iter().map(reason).collect();
    }
    row
}

impl Manager {
    pub async fn open(
        dir: PathBuf,
        database: PathBuf,
        code: Arc<Code>,
        current: Arc<RwLock<Snapshot>>,
    ) -> Result<Arc<Self>> {
        let keyring = Arc::new(Keyring(
            blake3::hash(dir.as_os_str().as_encoded_bytes()).to_string(),
        ));
        let editors = Arc::new(crate::editors::suggestions);
        Self::open_with(dir, database, code, current, keyring, editors).await
    }

    fn restore(events: Vec<Value>) -> (Snapshot, Pending) {
        let mut saved = Snapshot::default();
        let mut pending = Pending::default();
        for event in events {
            saved.record(&event["changes"], event["id"].as_i64().unwrap());
            let changes = event["changes"].as_array().unwrap();
            apply_changes(&mut saved.0, changes);
            if changes.iter().any(|c| c["key"] == SECRET) {
                pending.cleanup = if event["by"] == "file" {
                    Cleanup::Retry
                } else {
                    Cleanup::None
                };
            }
        }
        (saved, pending)
    }

    async fn open_with(
        dir: PathBuf,
        database: PathBuf,
        code: Arc<Code>,
        current: Arc<RwLock<Snapshot>>,
        keyring: Arc<dyn Vault>,
        editors: Editors,
    ) -> Result<Arc<Self>> {
        let live = current.clone();
        let (store, (pending, resume)) =
            Store::open_with_settings(database, vec![code.clone()], move |events| {
                let resume = events.iter().any(|event| event["pending"] == true);
                let (saved, pending) = Self::restore(events);
                let runtime = saved.runtime();
                *live.write().unwrap() = saved;
                (runtime, (pending, resume))
            })
            .await?;
        let (audit, mut edits) = tokio::sync::watch::channel(());
        let manager = Arc::new(Self {
            audit,
            dir,
            store,
            code,
            current,
            writer: tokio::sync::Mutex::new(pending),
            keyring,
            editors,
            diagnostics: Default::default(),
        });
        let _ = manager.reload().await;
        // One reader handles file batches in order, even across a restart. The
        // database is the queue, so notifications and retries can coalesce.
        if resume {
            edits.mark_changed();
        }
        let weak = Arc::downgrade(&manager);
        tokio::spawn(async move {
            while edits.changed().await.is_ok() {
                let Some(manager) = weak.upgrade() else { break };
                if let Err(error) = manager.audit_files().await {
                    eprintln!("Cannot finish settings history: {error}");
                    tokio::time::sleep(Duration::from_millis(500)).await;
                    edits.mark_changed();
                }
            }
        });
        let weak = Arc::downgrade(&manager);
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_millis(500)).await;
                let Some(manager) = weak.upgrade() else { break };
                let _ = manager.reload().await;
                let lock = manager.writer.lock().await;
                if matches!(lock.cleanup, Cleanup::Scheduled) {
                    let _ = manager.cleanup_detached_key(lock).await;
                }
            }
        });
        Ok(manager)
    }
    pub fn snapshot(&self) -> Snapshot {
        self.current.read().unwrap().clone()
    }
    pub async fn reload(&self) -> Result<()> {
        self.refresh(self.writer.lock().await).await.map(drop)
    }
    // A file edit has already happened. Record the new address and detach the
    // key together, then let the watcher try deletion without blocking writes.
    async fn cleanup_detached_key(&self, mut lock: Writer<'_>) -> Result<()> {
        if !lock.reserved.is_empty() {
            return Err(Error::SettingsConflict(
                "A keyring update is in progress".into(),
            ));
        }
        lock.reserved.insert(SECRET.into());
        drop(lock);
        let result = self.keyring.replace(None, false).await.map(drop);
        let mut lock = self.writer.lock().await;
        lock.reserved.remove(SECRET);
        lock.cleanup = if result.is_ok() {
            Cleanup::None
        } else {
            Cleanup::Retry
        };
        result
    }

    async fn read_file(&self, old: &User, lock: &mut Pending) -> Result<User> {
        let dir = self.dir.clone();
        let (read, css) = tokio::task::spawn_blocking(move || {
            let read = layers::source(&dir, layers::CONFIG_FILE).and_then(|text| {
                let parsed = User::parse(&dir, text.as_deref().unwrap_or_default())
                    .map_err(|e| layers::refused(&dir, e))?;
                Ok((text, parsed))
            });
            // One that cannot be read leaves the other settings alone.
            (read, layers::stylesheet(&dir))
        })
        .await
        .map_err(|_| Error::Panic)?;
        // The last good values can be unchanged on both failure and recovery.
        // Signal only a transition. Keep rejected values out of durable events.
        let now = Diagnostics {
            error: read.as_ref().err().map(Error::to_string),
            problems: match &read {
                Ok((_, parsed)) => parsed.problems.clone(),
                Err(_) => vec![],
            },
            stylesheet: css.as_ref().err().map(Error::to_string),
            // Without its address the saved key is deleted, for good. Any line
            // without effect can be the one that was meant to say it.
            address_kept: matches!(&read, Ok((_, parsed)) if !parsed.problems.is_empty()
                && at(&parsed.user, "", ADDRESS).is_null())
                && at(old, "", SECRET) == true,
        };
        let address_kept = now.address_kept;
        if *self.diagnostics.lock().unwrap() != now {
            self.store
                .settings_warning(json!({"file_diagnostics":true}))
                .await?;
            let before = std::mem::replace(&mut *self.diagnostics.lock().unwrap(), now.clone());
            if let Some(error) = now.error.filter(|e| before.error.as_ref() != Some(e)) {
                eprintln!("{error}");
            }
            // A change above a line moves it, which is no news.
            let names = |all: &[layers::Problem]| {
                all.iter()
                    .map(|p| (p.scope.clone(), p.key.clone()))
                    .collect::<Vec<_>>()
            };
            if !now.problems.is_empty() && names(&before.problems) != names(&now.problems) {
                eprintln!("{}", layers::logged(&self.dir, &now.problems));
            }
        }
        let (source, parsed) = read?;
        lock.source = source;
        let mut file = parsed.user;
        put(&mut file, "", SECRET, at(old, "", SECRET).clone());
        if address_kept {
            put(&mut file, "", ADDRESS, at(old, "", ADDRESS).clone());
        }
        let css = css.unwrap_or_else(|_| at(old, "", STYLESHEET).clone());
        put(&mut file, "", STYLESHEET, css);
        Ok(file)
    }

    async fn refresh<'a>(&'a self, mut lock: Writer<'a>) -> Result<Writer<'a>> {
        loop {
            let Snapshot(old, versions) = self.snapshot();
            let file = self.read_file(&old, &mut lock).await?;
            if old == file {
                return Ok(lock);
            }
            let scopes = old
                .0
                .keys()
                .chain(file.0.keys())
                .filter(|s| !s.is_empty() && old.0.get(*s) != file.0.get(*s))
                .cloned()
                .collect::<BTreeSet<_>>();
            let (file, revisions) = if scopes.is_empty() {
                (file, Revisions::new())
            } else {
                // Even local ref metadata can be slow. Recheck both inputs
                // after releasing the writer, before recording the batch.
                drop(lock);
                let code = self.code.clone();
                let (old, file, captured) = tokio::task::spawn_blocking(move || {
                    let revisions = capture_revisions(&code, &old, &file, scopes);
                    (old, file, revisions)
                })
                .await
                .map_err(|_| Error::Panic)?;
                lock = self.writer.lock().await;
                if self.current.read().unwrap().1 != versions
                    || self.read_file(&old, &mut lock).await? != file
                {
                    continue;
                }
                (file, captured)
            };
            self.commit(lock, Source::File(revisions), file, None, &[], None)
                .await?;
            lock = self.writer.lock().await;
        }
    }

    // Apply the file before serving requests. Only the historical comparison
    // needs Git. Replay the exact layers surrounding each edit, never the
    // current file, which a later edit may already have replaced.
    async fn audit_files(&self) -> Result<()> {
        let mut user = User::default();
        for mut event in self.store.settings_batches().await? {
            let changes = event["changes"].as_array().unwrap();
            if event["pending"] != true {
                apply_changes(&mut user, changes);
                continue;
            }
            let old = user.clone();
            apply_changes(&mut user, changes);
            let scopes = changes
                .iter()
                .filter_map(|c| {
                    c["scope"]
                        .as_str()
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned)
                })
                .collect();
            // Older pending batches have no evidence. Never resolve them at today's tips.
            let revisions = serde_json::from_value(event["revisions"].take()).unwrap_or_default();
            let (next, projects) = self
                .project_changes(old.clone(), user, scopes, Some(revisions))
                .await?;
            user = next;
            let pairs = projects.iter().map(|(a, b)| (a, b)).collect::<Vec<_>>();
            for change in event["changes"].as_array_mut().unwrap() {
                if change["scope"] != "" {
                    compare(change, &old, &user, &pairs);
                }
            }
            let warnings = projects
                .iter()
                .filter(|(_, p)| !p.warnings.is_empty())
                .map(|(_, p)| json!({"repo":p.scope,"warnings":p.warnings}))
                .collect();
            self.store
                .publish_settings(
                    event["id"].as_i64().unwrap(),
                    event["changes"].take(),
                    warnings,
                )
                .await?;
        }
        Ok(())
    }

    // Both undo and a file edit can change several repository sections at once.
    // Resolve only the affected repositories, outside the settings writer.
    async fn project_changes(
        &self,
        old: User,
        next: User,
        scopes: BTreeSet<String>,
        revisions: Option<Revisions>,
    ) -> Result<(User, Vec<(Project, Project)>)> {
        let code = self.code.clone();
        // Runtime shutdown drops the waiting future. Finish at most the
        // current repository instead of draining the entire file on exit.
        let (cancelled, _guard) = tokio::sync::oneshot::channel::<()>();
        tokio::task::spawn_blocking(move || {
            let mut projects = Vec::new();
            for scope in scopes {
                if cancelled.is_closed() {
                    return Err(Error::Stopped);
                }
                // A repository may have been removed since the change.
                if revisions.is_none()
                    && matches!(rvw_git::repository_at(Path::new(&scope)), Ok(None))
                {
                    continue;
                }
                let pair = code
                    .reader(&scope)
                    .map_err(|e| {
                        if rvw_git::exhausted(&e) {
                            Error::Descriptors
                        } else {
                            invalid("Cannot open repository")
                        }
                    })
                    .and_then(|reader| {
                        if let Some(revisions) = &revisions {
                            let missing = Default::default();
                            let [before, after] = revisions.get(&scope).unwrap_or(&missing);
                            return Ok((
                                Project::historical(&reader, &scope, &old, before)?,
                                Project::historical(&reader, &scope, &next, after)?,
                            ));
                        }
                        Ok((
                            Project::load(&reader, &old)?,
                            Project::load(&reader, &next)?,
                        ))
                    });
                match pair {
                    Ok(projects_for_scope) => projects.push(projects_for_scope),
                    Err(Error::Descriptors) => return Err(Error::Descriptors),
                    Err(_) => {
                        let mut missing = Project::unavailable(scope);
                        missing.history_unavailable = revisions.is_some();
                        projects.push((missing.clone(), missing));
                    }
                }
            }
            Ok::<_, Error>((next, projects))
        })
        .await
        .map_err(|_| Error::Panic)?
    }

    async fn commit_scoped(
        &self,
        lock: Writer<'_>,
        by: String,
        next: User,
        projects: &[(Project, Project)],
        id: Option<(i64, Value)>,
    ) -> Result<Value> {
        let mut warnings = Vec::new();
        for (_, after) in projects {
            self.report_warnings(Some(after)).await?;
            warnings.extend_from_slice(&after.warnings);
        }
        let pairs = projects.iter().map(|(a, b)| (a, b)).collect::<Vec<_>>();
        let mut result = self
            .commit(lock, Source::Caller(by), next, None, &pairs, id)
            .await?;
        if !warnings.is_empty() {
            result["warnings"] = json!(warnings);
        }
        Ok(result)
    }

    async fn commit(
        &self,
        mut lock: Writer<'_>,
        source: Source,
        mut next: User,
        secret: Option<String>,
        projects: &[(&Project, &Project)],
        undo: Option<(i64, Value)>,
    ) -> Result<Value> {
        let (by, revisions) = match source {
            Source::File(revisions) => ("file".into(), Some(revisions)),
            Source::Caller(by) => (by, None),
        };
        let write_address = std::mem::take(&mut lock.write_address);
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

        let (undo, restore) = undo.unzip();
        let restore = restore.unwrap_or_default();
        let mut changes = vec![];
        let pending = revisions.as_ref().is_some_and(|r| !r.is_empty());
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
            if previous == new
                && !(key == SECRET && replacing)
                && !(key == ADDRESS && write_address)
                && restore[scope][key].is_null()
            {
                continue;
            }
            let d = declaration(key)?;
            restart |= d.restart;
            keyring |= d.secret;
            write |= !d.secret;
            let mut change = json!({"scope":scope,"key":key,"old":previous,"new":new,
                "restart":d.restart});
            if !pending || scope.is_empty() {
                compare(&mut change, &old, &next, projects);
            }
            changes.push(change);
        }
        if changes.is_empty() {
            return Ok(json!({"id":0,"changes":[],"restart":false}));
        }
        // The file and the keyring come first below. Do not leave a change in
        // them that the caller hears was refused.
        if by != "file" {
            self.store.check_writable().await?;
        }
        // A vault operation reserves just its batch and dependent keys.
        // Never hold the settings writer while waiting on the system service.
        let mut reserved = changes
            .iter()
            .map(|c| c["key"].as_str().unwrap().to_owned())
            .collect::<BTreeSet<_>>();
        if reserved.iter().any(|k| k.starts_with("options.")) {
            reserved.insert("options".into());
        }
        if keyring {
            reserved.insert(ADDRESS.into());
        }
        if !reserved.is_disjoint(&lock.reserved) {
            return Err(Error::SettingsConflict(
                "A keyring update is already changing these settings".into(),
            ));
        }
        let detached = keyring && by == "file";
        let write_file = by != "file" && write;
        let mut staged = if write_file {
            Some(
                self.stage(lock.source.clone(), &changes, &restore, next.clone())
                    .await?,
            )
        } else {
            None
        };
        let mut merged = None;
        let mut inverse = Value::Null;
        if keyring && !detached {
            lock.reserved = reserved;
            lock.staged = staged.take().map(|file| (changes.clone(), restore, file));
            drop(lock);
            let result = self
                .keyring
                .replace(
                    secret.as_deref().map(|k| (address.as_str().unwrap(), k)),
                    write_file,
                )
                .await;
            lock = self.writer.lock().await;
            let staged = lock.staged.take();
            lock.reserved.clear();
            let rollback = result?;
            if let Some((_, _, file)) = staged {
                match file.publish(&self.dir) {
                    Ok(saved) => inverse = saved,
                    Err(error) => {
                        lock.reserved.insert(SECRET.into());
                        lock.reserved.insert(ADDRESS.into());
                        drop(lock);
                        let restored = rollback.await;
                        self.writer.lock().await.reserved.clear();
                        restored?;
                        return Err(error);
                    }
                }
            }
            lock.cleanup = Cleanup::None;
            // Preserve independent writes completed while the prompt was open.
            next = self.snapshot().0;
            apply_changes(&mut next, &changes);
        } else if let Some((pending, restore, _)) = &lock.staged {
            let mut combined = next.clone();
            apply_changes(&mut combined, pending);
            let base = staged
                .as_ref()
                .map_or_else(|| lock.source.clone(), |f| f.text.clone());
            merged = Some(self.stage(base, pending, restore, combined).await?);
        }
        if let Some(file) = staged {
            inverse = file.publish(&self.dir)?;
        }
        if let (Some((_, _, file)), Some(merged)) = (&mut lock.staged, merged) {
            *file = merged;
        }
        let mut next = Snapshot(next, self.snapshot().1);
        let mut data = json!({"changes":changes,"restart":restart,"undo_of":undo});
        if pending {
            data["pending"] = json!(true);
            data["revisions"] = json!(revisions);
        }
        let mut event = data.clone();
        if !inverse.is_null() {
            event["toml"] = inverse;
        }
        let id = self
            .store
            .apply_settings(next.runtime(), Some((by, event)))
            .await?;
        if detached {
            lock.cleanup = Cleanup::Scheduled;
        }
        next.record(&data["changes"], id);
        *self.current.write().unwrap() = next;
        if pending {
            self.audit.send_replace(());
        }
        if restart {
            data["message"] =
                json!("Changes marked for restart take effect the next time the daemon starts.");
        }
        data["id"] = json!(id);
        Ok(data)
    }

    async fn stage(
        &self,
        base: Option<String>,
        changes: &[Value],
        restore: &Value,
        user: User,
    ) -> Result<edit::Staged> {
        let dir = self.dir.clone();
        let changes = changes.to_vec();
        let restore = restore.clone();
        tokio::task::spawn_blocking(move || edit::Staged::new(&dir, base, changes, &restore, user))
            .await
            .map_err(|_| Error::Panic)?
    }

    async fn undo_plan(
        &self,
        id: Option<i64>,
        mut next: User,
    ) -> Result<(i64, User, BTreeSet<String>, Value)> {
        let log = self.store.settings_batches().await?;
        let index = log
            .iter()
            .rposition(|e| id.is_none_or(|n| e["id"] == n))
            .ok_or_else(|| invalid("No such settings change"))?;
        let mut restore = log[index].get("toml").cloned().unwrap_or(json!({}));
        let mut scopes = BTreeSet::new();
        for change in log[index]["changes"].as_array().unwrap() {
            let key = change["key"].as_str().unwrap();
            let scope = change["scope"].as_str().unwrap();
            if declaration(key).is_err() {
                continue;
            }
            // Without the line, the address could be gone, and the key with it.
            if key == ADDRESS && change["old"] == change["new"] {
                return Err(Error::SettingsConflict(format!(
                    "Cannot undo this. It only wrote the {ADDRESS} in use to config.toml."
                )));
            }
            if !scope.is_empty() {
                scopes.insert(scope.to_owned());
            }
            if let Some(later) = log[index + 1..].iter().find(|e| {
                e["changes"].as_array().unwrap().iter().any(|c| {
                    (c["key"] == key || (key == ADDRESS && c["key"] == SECRET))
                        && c["scope"] == scope
                })
            }) {
                let reason = format!("{key} was changed again by change {}", later["id"]);
                if !restore[scope][key].is_null() {
                    return Err(edit::undo_conflict(key, &restore[scope][key], &reason));
                }
                return Err(Error::SettingsConflict(reason));
            }
            put(
                &mut next,
                scope,
                key,
                if key == SECRET {
                    Value::Null
                } else if let Some(value) = restore[scope][key]["value"].as_str() {
                    layers::saved_value(&self.dir, key, value)?
                } else {
                    change["old"].clone()
                },
            );
            // Whoever takes a yes back does not want an index built here. An offer
            // would go on with what was built meanwhile.
            let build = crate::indexing::BUILD;
            if key == build
                && !scope.is_empty()
                && change["new"] == "always"
                && View::new(&next, scope).value(build) == "offer"
            {
                put(&mut next, scope, key, json!("never"));
                if let Some(own) = restore.get_mut(scope).and_then(Value::as_object_mut) {
                    own.remove(key);
                }
            }
        }
        Ok((log[index]["id"].as_i64().unwrap(), next, scopes, restore))
    }

    async fn undo(&self, by: String, mut id: Option<i64>) -> Result<Value> {
        loop {
            let lock = self.refresh(self.writer.lock().await).await?;
            let Snapshot(old, versions) = self.snapshot();
            let (target, next, scopes, restore) = self.undo_plan(id, old.clone()).await?;
            id = Some(target);
            let undo = Some((target, restore));
            if scopes.is_empty() {
                return self
                    .commit(lock, Source::Caller(by), next, None, &[], undo)
                    .await;
            }
            drop(lock);
            let (next, projects) = self.project_changes(old, next, scopes, None).await?;
            let lock = self.refresh(self.writer.lock().await).await?;
            // Recheck conflicts for the original id and preserve intervening writes.
            if self.current.read().unwrap().1 != versions {
                continue;
            }
            return self.commit_scoped(lock, by, next, &projects, undo).await;
        }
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
    async fn report_warnings(&self, project: Option<&Project>) -> Result<()> {
        if let Some(p) = project
            && !p.warnings.is_empty()
        {
            self.store
                .settings_warning(json!({"repo":p.scope,"warnings":p.warnings}))
                .await?;
        }
        Ok(())
    }
    async fn run(
        &self,
        action: Action,
        by: String,
        reader: Option<Reader>,
        mut input: Value,
    ) -> Result<Value> {
        use Action::*;
        let error = self.reload().await.err();
        let snapshot = self.snapshot();
        // Taken with the values, because the file can change during the answer.
        let mut diagnostics = self.diagnostics.lock().unwrap().clone();
        let rejected = diagnostics.rejected();
        let project = if let Some(reader) = reader.clone() {
            let copy = snapshot.0.clone();
            Some(
                tokio::task::spawn_blocking(move || Project::load(&reader, &copy))
                    .await
                    .map_err(|_| Error::Panic)??,
            )
        } else {
            None
        };
        if !matches!(action, Change | Unset) {
            self.report_warnings(project.as_ref()).await?;
        }
        let mut replacement = None;
        let user = &snapshot.0;
        let scope = project.as_ref().map_or("", |p| p.scope.as_str());
        let view = project
            .as_ref()
            .map_or_else(|| View::new(user, ""), |p| View::project(user, p));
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
            Log => json!({"events":self.store.settings_changes().await?}),
            Undo => self.undo(by, input["id"].as_i64()).await?,
            Change | Unset => {
                if action == Unset {
                    input["changes"] = json!([{"key":input["setting"]}])
                }
                let changes = input["changes"]
                    .as_array_mut()
                    .filter(|a| !a.is_empty())
                    .ok_or_else(|| invalid("Supply a nonempty changes array"))?;
                let mut expected = BTreeMap::new();
                let mut batch = BTreeMap::new();
                let mut secret = None;
                for c in changes {
                    let fields = c
                        .as_object_mut()
                        .ok_or_else(|| invalid("Expected a change object"))?;
                    let mut value = fields.remove("value").unwrap_or_default();
                    let revision = fields.remove("if_revision");
                    let key = fields
                        .get("key")
                        .and_then(Value::as_str)
                        .ok_or_else(|| invalid("Expected a setting key"))?;
                    let d = declaration(key)?;
                    if let Some(revision) = revision {
                        let Some(id) = revision.as_i64().filter(|_| scope.is_empty()) else {
                            return Err(invalid("if_revision needs a global setting revision"));
                        };
                        expected.insert(key, id);
                    }
                    if fields.len() != 1 || batch.contains_key(key) {
                        return Err(invalid("Use each key once with an optional value"));
                    }
                    if d.scope == "global" && !scope.is_empty() {
                        return Err(invalid(format!("{key} is global")));
                    }
                    shortcuts::tidy(key, &mut value)?;
                    if !value.is_null() {
                        d.check(&value)?
                    }
                    if d.secret && !value.is_null() {
                        secret = Some(value.as_str().unwrap().to_owned());
                        batch.insert(key, json!(true));
                    } else {
                        batch.insert(key, value);
                    }
                }
                // Resolve the proposed branch before taking the writer. A scoped
                // unset can also reveal a different global branch.
                let apply = |mut user: User| {
                    for (key, value) in &batch {
                        put(&mut user, scope, key, value.clone());
                    }
                    user
                };
                let branch = |u: &User| View::new(u, scope).value(BRANCH);
                if let (Some(reader), Some(old)) = (reader, &project)
                    && batch.contains_key(BRANCH)
                {
                    let proposed = apply(user.clone());
                    let target = branch(&proposed);
                    if target != branch(user) {
                        let scope = old.scope.clone();
                        replacement = Some(
                            tokio::task::spawn_blocking(move || {
                                Project::read(&reader, scope, target.as_str().unwrap(), &proposed)
                            })
                            .await
                            .map_err(|_| Error::Panic)??,
                        );
                    }
                }
                let mut lock = self.refresh(self.writer.lock().await).await?;
                let current = self.snapshot();
                for (key, id) in expected {
                    if current.revision(key) != id {
                        return Err(Error::SettingsConflict(format!("{key} changed meanwhile.")));
                    }
                }
                // A detached key can still be in a previously unavailable vault.
                // An explicit unset retries deletion even after a restart.
                if batch.len() == 1
                    && batch.get(SECRET).is_some_and(Value::is_null)
                    && !matches!(lock.cleanup, Cleanup::None)
                {
                    self.cleanup_detached_key(lock).await?;
                    return Ok(json!({"id":0,"changes":[],"restart":false}));
                }
                let current = current.0;
                let previous = branch(&current);
                let next = apply(current);
                let projects = project
                    .as_ref()
                    .map(|old| (old, replacement.as_ref().unwrap_or(old)));
                if let Some((old, new)) = projects
                    && (previous != old.requested || branch(&next) != new.requested)
                {
                    return Err(Error::SettingsConflict(
                        "Default branch changed during repository read. Retry.".into(),
                    ));
                }
                self.report_warnings(projects.map(|(_, after)| after))
                    .await?;
                let kept = self.diagnostics.lock().unwrap().clone();
                if kept.address_kept {
                    let given = batch.get(ADDRESS).is_some_and(|v| !v.is_null());
                    if secret.is_some() && !given {
                        return Err(layers::address_missing(&kept.problems));
                    }
                    lock.write_address = given;
                }
                self.commit(
                    lock,
                    Source::Caller(by),
                    next,
                    secret,
                    projects.as_slice(),
                    None,
                )
                .await?
            }
            Find | GetSetting | SettingsList => {
                let query = shortcuts::Query::new(input["query"].as_str().unwrap_or(""));
                let named = action == GetSetting || input["keys"].is_array();
                // The settings window draws its fields from the declarations.
                let full = named || by.starts_with("browser:");
                let overview = !full && query.is_empty() && input["modified"] != true;
                let mut keys = view.searchable_keys();
                keys.extend(rejected.keys().map(String::as_str));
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
                let mut groups = BTreeMap::<String, usize>::new();
                let mut problems = vec![];
                let exact = keys.iter().any(|k| query.is_key(k, &view.value(k)));
                for key in keys {
                    let d = declaration(key)?;
                    let current = view.value(key);
                    if exact && !query.is_key(key, &current) {
                        continue;
                    }
                    let text = format!(
                        "{key} {} {} {} {} {}",
                        d.group, d.section, d.label, d.description, d.aliases
                    )
                    .to_lowercase();
                    if !exact && !query.finds(&text, key, &current) {
                        continue;
                    }
                    let modified = current != d.default;
                    if input["modified"] == true && !modified {
                        continue;
                    }
                    if overview {
                        *groups.entry(d.group).or_default() += 1;
                        if rejected.contains_key(key) {
                            problems.push(key);
                        }
                        continue;
                    }
                    let (value, layer) = view.public_value(key);
                    let withheld = layers::withheld(key, layer);
                    let overridden = user
                        .0
                        .iter()
                        .filter(|(s, v)| !s.is_empty() && v.contains_key(key))
                        .count();
                    if !full {
                        let mut row = brief(&d, value, layer, rejected.get(key));
                        if let Some(why) = withheld {
                            row.as_object_mut().unwrap().remove("value");
                            row["withheld"] = json!(why);
                        }
                        // A change to the global value does not reach these.
                        if scope.is_empty() && overridden > 0 {
                            row["overrides"] = json!(overridden);
                        }
                        values.push(row);
                        continue;
                    }
                    let mut row = serde_json::to_value(&d)?;
                    if let Some(hex) = d.color_hex(&value) {
                        row["color_hex"] = json!(hex);
                    }
                    if key == EDITOR {
                        // PATH can be long or on a slow disk.
                        let found = tokio::task::spawn_blocking({
                            let search = self.editors.clone();
                            move || search()
                        });
                        row["suggestions"] = json!(found.await.map_err(|_| Error::Panic)?);
                    }
                    if scope.is_empty() {
                        row["revision"] = json!(snapshot.revision(key));
                        row["overrides"] = json!(overridden);
                    }
                    row["modified"] = json!(modified);
                    if key == ADDRESS && diagnostics.address_kept {
                        row["kept"] = json!(true);
                    }
                    if let Some(problems) = rejected.get(key) {
                        row["rejected"] = Value::Array(problems.clone());
                    }
                    if let Some(why) = withheld {
                        row["withheld"] = json!(why);
                    }
                    row["value"] = value;
                    row["layer"] = json!(layer);
                    values.push(row);
                }
                if overview {
                    let mut result = json!({"groups":groups});
                    if !problems.is_empty() {
                        result["rejected"] = json!(problems);
                    }
                    result
                } else {
                    json!({"settings":values})
                }
            }
            _ => return Err(invalid("Unknown settings operation")),
        };
        if let Some(p) = replacement.or(project)
            && !p.warnings.is_empty()
            && !matches!(action, Guidance | Undo)
        {
            result["warnings"] = json!(p.warnings);
        }
        // The change can have corrected a line, or moved the others.
        if matches!(action, Change | Unset | Undo) && self.reload().await.is_ok() {
            diagnostics = self.diagnostics.lock().unwrap().clone();
        }
        if !diagnostics.problems.is_empty() && action != Guidance {
            let warnings = result["warnings"].as_array_mut();
            let mut list = warnings.map(std::mem::take).unwrap_or_default();
            list.extend(layers::warnings(&diagnostics.problems));
            result["warnings"] = json!(list);
        }
        if error.is_some() && !matches!(action, Guidance | Guidelines | Change | Unset | Undo) {
            result["file_error"] = json!(match error {
                Some(
                    error @ (Error::Invalid(_)
                    | Error::File(_)
                    | Error::SettingsConflict(_)
                    | Error::Locked(_)
                    | Error::Descriptors),
                ) => error.to_string(),
                // The file was read, and the store did not take it.
                _ => "The store could not complete the request".into(),
            })
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests;
