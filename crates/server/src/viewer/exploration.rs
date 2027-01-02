use super::*;
use crate::operations::Action;
use rvw_core::{Anchor, Item, Kind, ReadingList, Target, Thread};
use serde_json::{Map, json};
use std::{
    collections::{BTreeSet, HashMap},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
};

#[derive(Serialize, Deserialize)]
pub(crate) struct Exploration {
    pub repo: String,
    pub payload: Value,
    pub git: bool,
    pub target: Option<Value>,
    /// Tells one with the first file alone from others with the same file, because each
    /// belongs to the files of its own time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    opened: Option<String>,
}

impl Exploration {
    /// Only standalone threads retain the saved exploration as their origin.
    /// Use its verified repository and both saved sides, never the current view.
    pub(crate) fn thread_target(self, id: String) -> (Target, Revision) {
        let mut payload = self.payload;
        payload["exploration_id"] = Value::String(id);
        (
            Target::Scope {
                scope: self.repo,
                kind: "code".into(),
            },
            Revision {
                payload,
                ..Default::default()
            },
        )
    }
}

/// How long an exploration counts as shown after a page last read it. A visible
/// page reads its own every few seconds. Going back to an older one offers the
/// current working tree at once.
const SHOWN: Duration = Duration::from_secs(24 * 60 * 60);

/// With more files than this a look at the working tree is work for seconds, and the page
/// takes longer until the next one.
const LARGE: usize = 100_000;

/// A page can start on a version with the first file alone. This names the one with all files
/// that belongs to it, which the first one to ask makes. The page, the command that opened it
/// and whatever is saved meanwhile get the same one, and it stays known.
#[derive(Default)]
pub(super) struct Whole(Mutex<HashMap<String, Arc<Listed>>>);
type Listed = OnceLock<std::result::Result<String, String>>;

impl Whole {
    fn known(directory: &Path, id: &str) -> Option<String> {
        let whole = std::fs::read_to_string(directory.join("listed").join(id)).ok()?;
        let there = directory.join("explorations").join(&whole).exists();
        there.then_some(whole)
    }
    fn get(
        &self,
        reader: &Reader,
        directory: &Path,
        id: &str,
        first: &Exploration,
    ) -> Result<String> {
        let listed = self.0.lock().unwrap().entry(id.into()).or_default().clone();
        let result = listed.get_or_init(|| {
            if let Some(whole) = Self::known(directory, id) {
                return Ok(whole);
            }
            let list = || {
                let mut payload = first.payload.clone();
                for side in ["head", "base"] {
                    if !payload[side].is_null() {
                        payload[side] = reader.capture_rest(&payload[side])?;
                    }
                }
                let whole = Exploration {
                    repo: first.repo.clone(),
                    payload,
                    git: first.git,
                    target: None,
                    opened: None,
                };
                let whole = save(&directory.join("explorations"), &whole)?;
                write(&directory.join("listed"), id, whole.as_bytes())?;
                Ok(whole)
            };
            list().map_err(|e: Error| e.to_string())
        });
        // Its name is on disk now. After an error the next one tries again.
        let mut all = self.0.lock().unwrap();
        if all.get(id).is_some_and(|l| Arc::ptr_eq(l, &listed)) {
            all.remove(id);
        }
        result.clone().map_err(Error::Invalid)
    }
}

pub(super) fn partial(payload: &Value) -> bool {
    payload["head"]["partial"].is_array()
}

/// Whether a version has this file, as far as it says so.
pub(super) fn has(payload: &Value, path: &str) -> bool {
    let files = payload["head"]["partial"].as_array();
    files.is_none_or(|files| files.iter().any(|file| file == path))
}

/// What to open first in a repository with very many files, before all are listed. Anything
/// unusual waits for the list, which can say what is wrong.
fn opens_first(
    reader: &Reader,
    open: &Open,
    path: &str,
    base: Option<&str>,
) -> Option<Exploration> {
    if !reader.lists_slowly() {
        return None;
    }
    let files = match &open.files {
        files if files.is_empty() => reader.first_files(path)?,
        files => files.clone(),
    };
    let named = files == open.files || files.len() == 1 && files.contains(path);
    if !named && (open.line.is_some() || base.is_some()) || open.line == Some(0) {
        return None;
    }
    let mut payload = json!({"head":null,"base":null});
    for (side, name) in [
        ("head", open.at.as_deref().or(Some("WORKTREE"))),
        ("base", base),
    ] {
        if let Some(name) = name {
            payload[side] = reader.capture_first(name, &files).ok()?;
        }
    }
    let rev = Revision {
        payload,
        ..Default::default()
    };
    let (head, base) = reader.saved(&rev).ok()?;
    let all = |shot: &rvw_git::Snapshot| shot.files().len() == files.len();
    // One that the base does not have can be a renamed one.
    if named && !all(&head) || base.is_some_and(|base| !all(&base)) {
        return None;
    }
    let mut target = json!({"path":tree::first(&head, path.is_empty())?});
    if let Some(n) = open.line {
        target["lines"] = json!([[n, n]]);
    }
    Some(Exploration {
        repo: String::new(),
        payload: rev.payload,
        git: true,
        target: Some(target),
        opened: Some(crate::api::random_key().ok()?),
    })
}

fn save(directory: &Path, shot: &Exploration) -> Result<String> {
    let bytes = json(shot)?;
    let id = blake3::hash(&bytes).to_hex().to_string();
    if !directory.join(&id).exists() {
        write(directory, &id, &bytes)?;
    }
    Ok(id)
}

fn write(directory: &Path, name: &str, bytes: &[u8]) -> Result<()> {
    std::fs::create_dir_all(directory)?;
    let mut file = tempfile::NamedTempFile::new_in(directory)?;
    file.write_all(bytes)?;
    let saved = file.persist(directory.join(name));
    saved.map(drop).map_err(|e| Error::Io(e.error))
}

/// Its time says when it was last read, to the hour.
fn read(path: &Path) -> std::io::Result<Vec<u8>> {
    let mut file = std::fs::File::open(path)?;
    if !recent(&file.metadata()?, Duration::from_secs(60 * 60)) {
        let _ = file.set_modified(std::time::SystemTime::now());
    }
    let mut bytes = vec![];
    file.read_to_end(&mut bytes)?;
    Ok(bytes)
}

fn recent(file: &std::fs::Metadata, limit: Duration) -> bool {
    // A time in the future counts as recent.
    let age = file.modified().map(|t| t.elapsed().unwrap_or_default());
    age.is_ok_and(|age| age < limit)
}

/// The saved trees on both sides of a review or an exploration.
pub(super) fn trees(payload: &Value) -> impl Iterator<Item = String> {
    ["head", "base"]
        .map(|side| payload[side]["tree"].as_str().map(str::to_owned))
        .into_iter()
        .flatten()
}

/// Trees of this repository's explorations: those in `held`, and those that a
/// page read lately.
pub(super) fn shown(
    directory: &Path,
    repo: &str,
    held: &HashSet<String>,
) -> std::io::Result<(HashSet<String>, HashSet<String>)> {
    let entries = match std::fs::read_dir(directory.join("explorations")) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Default::default()),
        entries => entries?,
    };
    let (mut now, mut lately) = (HashSet::new(), HashSet::new());
    for entry in entries {
        let entry = entry?;
        let named = entry.file_name().to_str().is_some_and(|n| held.contains(n));
        if (named || recent(&entry.metadata()?, SHOWN))
            && let Ok(mut shot) =
                serde_json::from_slice::<Exploration>(&std::fs::read(entry.path())?)
            && shot.repo == repo
        {
            let id = entry.file_name();
            if partial(&shot.payload)
                && let Some(whole) = Whole::known(directory, &id.to_string_lossy())
                && let Ok(bytes) = std::fs::read(directory.join("explorations").join(whole))
                && let Ok(whole) = serde_json::from_slice(&bytes)
            {
                shot = whole;
            }
            let found = if named { &mut now } else { &mut lately };
            found.extend(trees(&shot.payload));
        }
    }
    Ok((now, lately))
}

impl Api {
    /// The one with this name, or the one with all files that belongs to it, and its name.
    /// Everything that is saved or that is about other files goes by this one.
    pub(crate) async fn exploration(&self, id: &str) -> Result<(String, Exploration)> {
        let first = self.saved_exploration(id).await?;
        if !partial(&first.payload) {
            return Ok((id.into(), first));
        }
        let (api, name) = (self.clone(), id.to_owned());
        let whole = tokio::task::spawn_blocking(move || {
            let reader = api.code.reader(&first.repo).map_err(read_error)?;
            let whole = &api.viewer.whole;
            whole.get(&reader, &api.directory, &name, &first)
        });
        let whole = whole.await.map_err(|_| Error::Panic)??;
        let shot = self.saved_exploration(&whole).await?;
        Ok((whole, shot))
    }

    /// The one that a page shows, which can have the first file alone.
    pub(crate) async fn saved_exploration(&self, id: &str) -> Result<Exploration> {
        if id.len() != 64 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(invalid("Invalid exploration id"));
        }
        let path = self.directory.join("explorations").join(id);
        let bytes = tokio::task::spawn_blocking(move || read(&path))
            .await
            .map_err(|_| Error::Panic)?
            .map_err(|_| invalid("Reopen this directory with rvw"))?;
        if blake3::hash(&bytes).to_hex().as_str() != id {
            return Err(invalid("Cannot verify this exploration"));
        }
        serde_json::from_slice(&bytes).map_err(|_| invalid("Cannot read this exploration"))
    }

    /// Resolve once before dispatching rows, tree, search or navigation. Reads never
    /// register a scope, resolve moving refs or capture a working tree, except to get all
    /// files of a version that a page started with.
    pub(crate) async fn viewer_subject(
        &self,
        fields: &mut Map<String, Value>,
    ) -> Result<(String, Revision)> {
        self.shown_subject(fields, false).await
    }

    /// With `first`, the version that is on screen may have the first file alone.
    pub(super) async fn shown_subject(
        &self,
        fields: &mut Map<String, Value>,
        first: bool,
    ) -> Result<(String, Revision)> {
        if let Some(value) = fields.remove("exploration_id") {
            let id: String = decode(value)?;
            let shot = if first {
                self.saved_exploration(&id).await?
            } else {
                self.exploration(&id).await?.1
            };
            let mut revision = if let Some(value) = fields.remove("review_id") {
                let id = crate::dispatch::review(&value)?;
                let n = decode(fields.remove("revision").unwrap_or_default())?;
                let (scope, revision) = self.store.subject(id, n).await?;
                if scope != shot.repo {
                    return Err(invalid("Choose a snapshot of this repository"));
                }
                // An exploration can use an earlier review head as its base.
                // The selector also names that revision for comment anchors.
                if let Some(base) = fields.remove("base_revision") {
                    let (_, earlier) = self.store.subject(id, decode(base)?).await?;
                    if shot.payload["base"] != earlier.payload["head"] {
                        return Err(invalid("The comparison does not match this revision"));
                    }
                }
                revision
            } else {
                // Only what shows the entries of a list names it.
                let items = match fields.remove("list_id").filter(|id| !id.is_null()) {
                    Some(id) => {
                        let list = crate::dispatch::list_target(shot.repo.clone(), Some(&id))?;
                        match self.store.list_view(list).await {
                            Ok(view) => view.list.items,
                            Err(Error::Missing(rvw_core::Missing::ReadingList)) => vec![],
                            Err(e) => return Err(e),
                        }
                    }
                    None => vec![],
                };
                Revision {
                    items,
                    ..Default::default()
                }
            };
            revision.payload = shot.payload;
            return Ok((shot.repo, revision));
        }
        let id = crate::dispatch::review(&fields.remove("review_id").unwrap_or_default())?;
        let number: u32 = decode(fields.remove("revision").unwrap_or_default())?;
        let (scope, mut revision) = self.store.subject(id, number).await?;
        if let Some(base) = fields.remove("base_revision") {
            revision.payload["base"] = match decode::<Option<u32>>(base)? {
                None => Value::Null,
                Some(n) => self.store.subject(id, n).await?.1.payload["head"].take(),
            };
        }
        Ok((scope, revision))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Open {
    repo: Option<String>,
    path: Option<PathBuf>,
    line: Option<u32>,
    at: Option<String>,
    compare: Option<String>,
    from: Option<Map<String, Value>>,
    restore: Option<Map<String, Value>>,
    #[serde(default)]
    refresh: bool,
    watching: Option<String>,
    // The first and last line of its new side that the page shows. The answer says where
    // they begin now, if those very lines are still there.
    seen: Option<[usize; 2]>,
    // The version that the page goes on to, which it got from a refresh.
    follows: Option<String>,
    // Whoever opened a version with some of the files asks how it went with all.
    #[serde(default)]
    report: bool,
    // An agent asks, so the person has not opened the repository.
    #[serde(default)]
    agent: bool,
    // The ones that it shows.
    #[serde(default)]
    files: BTreeSet<String>,
}

fn root(path: &Path) -> Result<(PathBuf, PathBuf)> {
    if !path.is_absolute() || path.is_symlink() {
        return Err(invalid("Choose an absolute directory or regular file"));
    }
    // The requested path may exist only in the chosen commit.
    let parent = path
        .ancestors()
        .find(|p| p.is_dir())
        .ok_or_else(|| invalid("Directory not found"))?;
    let relative = path
        .strip_prefix(parent)
        .map_err(|_| invalid("Cannot resolve path"))?;
    let directory = parent
        .canonicalize()
        .map_err(|_| invalid("Cannot open directory"))?;
    let absolute = directory.join(relative);
    Ok((directory, absolute))
}

impl Api {
    pub(crate) async fn explore(&self, input: Value) -> Result<Value> {
        let set_base = input.get("compare").is_some();
        let mut open: Open = decode(input)?;
        // A person types it on the start page, where no shell reads it first.
        if let Some(repo) = &mut open.repo
            && let Ok(rest) = Path::new(repo).strip_prefix("~")
            && let Some(home) = std::env::home_dir()
        {
            *repo = home.join(rest).to_string_lossy().into_owned();
        }
        if let (Some(from), Some(id)) = (&mut open.from, &open.follows) {
            return self.go_on(from, id).await;
        }
        if let (Some(from), true) = (&open.from, open.refresh)
            && let Some(id) = from.get("exploration_id").and_then(Value::as_str)
            && partial(&self.saved_exploration(id).await?.payload)
        {
            return self.all_files(id, open.report).await;
        }
        let report = open.path.is_some().then(|| self.clone());
        let permit = self
            .viewer
            .capacity
            .clone()
            .acquire_owned()
            .await
            .expect("viewer remains open");
        let (repo, previous, path) = if let Some(from) = &mut open.from {
            let (repo, rev) = self.viewer_subject(from).await?;
            (repo, Some(rev), None)
        } else {
            // One in the reader's list or typed there. Its parent would be opened and
            // listed instead.
            if let (None, Some(repo)) = (&open.path, &open.repo)
                && !Path::new(repo).exists()
            {
                return Err(invalid(format!(
                    "{repo} is not there. It was moved or deleted, or its disk is not mounted."
                )));
            }
            let path = open
                .path
                .take()
                .or_else(|| open.repo.take().map(PathBuf::from))
                .ok_or_else(|| invalid("Choose a path"))?;
            let (parent, absolute) = tokio::task::spawn_blocking(move || root(&path))
                .await
                .map_err(|_| Error::Panic)??;
            let repo = self
                .scope(
                    parent.to_str().ok_or_else(|| invalid("Expected UTF-8"))?,
                    Action::GetList,
                )
                .await?;
            if !open.agent {
                self.store.use_scope(repo.clone());
            }
            let relative = absolute
                .strip_prefix(&repo)
                .map_err(|_| invalid("Choose a path in this repository"))?;
            (repo, None, Some(relative.to_string_lossy().into_owned()))
        };
        let restored = if let Some(fields) = &mut open.restore {
            let (scope, mut rev) = self.viewer_subject(fields).await?;
            if scope != repo {
                return Err(invalid("Choose a comparison from this repository"));
            }
            Some(rev.payload["base"].take())
        } else {
            None
        };
        // A person opens a repository and names no version of it.
        let usual = !open.agent && previous.is_none() && open.at.is_none();
        let usual = (usual && !set_base && open.restore.is_none()).then_some(&self.settings);
        let usual = if let Some(settings) = usual {
            let _ = settings.reload().await;
            Some(settings.snapshot())
        } else {
            None
        };
        let code = self.code.clone();
        let directory = self.directory.join("explorations");
        let (watcher, scope) = (self.clone(), repo.clone());
        let runtime = tokio::runtime::Handle::current();
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            let reader = code.reader(&repo).map_err(read_error)?;
            let found = rvw_git::repository_at(Path::new(&repo)).map_err(Error::Io)?;
            let git = found.is_some();
            let bare = found == Some(rvw_git::Repository::Bare);
            if !git
                && (open.at.as_deref().is_some_and(|s| s != "WORKTREE") || open.compare.is_some())
            {
                return Err(invalid("Comparisons and commits need a Git repository"));
            }
            let name = usual.filter(|_| git).map(|settings| {
                // Settings of the repository that cannot be read do not keep it closed.
                let name = settings.value_in(&reader, crate::settings::COMPARE);
                name.unwrap_or_default()
            });
            let usual = name.as_ref().and_then(Value::as_str);
            let usual = usual.filter(|name| *name != "none");
            let waits = restored.is_some() || open.agent && open.files.is_empty();
            if let Some(path) = path.as_deref().filter(|_| !waits)
                && let base = open.compare.as_deref().or(usual)
                && let Some(mut shot) = opens_first(&reader, &open, path, base)
            {
                shot.repo = repo;
                let id = save(&directory, &shot)?;
                return Ok(json!({"changed":false,"partial":true,"exploration_id":id}));
            }
            let mut payload = previous
                .as_ref()
                .map(|r| r.payload.clone())
                .unwrap_or_else(|| json!({"head":null,"base":null}));
            if let Some(at) = open.at {
                payload["head"] = reader.capture(&at)?;
            } else if previous.is_none() || open.refresh && payload["head"]["live"] == true {
                payload["head"] = reader.capture(if bare { "HEAD" } else { "WORKTREE" })?;
            }
            if let Some(base) = restored {
                payload["base"] = base;
            } else if set_base {
                payload["base"] = match open.compare {
                    Some(name) => reader.capture(&name)?,
                    None => Value::Null,
                };
            } else if open.refresh && payload["base"]["live"] == true {
                payload["base"] = reader.capture("WORKTREE")?;
            }
            let mut notice = None;
            if let Some(name) = usual {
                match reader.capture(name) {
                    Ok(base) => payload["base"] = base,
                    Err(e) => {
                        notice = Some(format!("Opened without the comparison with {name}: {e}"))
                    }
                }
            }
            if open.refresh && git {
                let live = |side: &&str| payload[*side]["live"] == true;
                let tree = ["head", "base"].iter().find(|s| live(s));
                if let Some(tree) = tree.and_then(|s| payload[*s]["tree"].as_str()) {
                    let _runtime = runtime.enter();
                    let shown = Revision {
                        payload: payload.clone(),
                        ..Default::default()
                    };
                    watcher.looked(&reader, &scope, tree, || {
                        live(&"head")
                            .then(|| reader.saved(&shown).ok())
                            .flatten()
                            .map(|s| s.0)
                    });
                }
            }
            let large = open.refresh && {
                let payload = payload.clone();
                let rev = Revision {
                    payload,
                    ..Default::default()
                };
                let shot = reader.saved(&rev);
                shot.is_ok_and(|(head, _)| head.files().len() > LARGE)
            };
            if open.refresh && previous.as_ref().is_some_and(|r| r.payload == payload) {
                return Ok(json!({"unchanged":true,"large":large}));
            }
            if open.line.is_some() && path.as_deref().is_none_or(str::is_empty) {
                return Err(invalid("Choose a file for a line number"));
            }
            let mut target = None;
            let mut changed = false;
            let mut kept = None;
            if path.as_ref().is_some_and(|s| !s.is_empty())
                || open.watching.is_some()
                || open.line.is_some()
            {
                let rev = Revision {
                    payload: payload.clone(),
                    ..Default::default()
                };
                let (head, base) = reader.saved(&rev).map_err(read_error)?;
                if let Some(path) = path.filter(|p| !p.is_empty()) {
                    let is_base = !head.files().contains_key(&path)
                        && base.as_ref().is_some_and(|s| s.files().contains_key(&path));
                    let name = if is_base || head.files().contains_key(&path) {
                        path
                    } else {
                        let prefix = format!("{path}/");
                        let mut names = head.files().keys();
                        let Some(name) = names.find(|name| name.starts_with(&prefix)) else {
                            return Err(invalid(format!("{path} is not here, or Git ignores it")));
                        };
                        if open.line.is_some() {
                            return Err(invalid("Choose a file for a line number"));
                        }
                        name.clone()
                    };
                    let mut value = json!({"path":name});
                    if let Some(n) = open.line {
                        if n == 0 {
                            return Err(invalid("Use one-based lines"));
                        }
                        value[if is_base { "base_lines" } else { "lines" }] = json!([[n, n]]);
                    }
                    target = Some(value);
                }
                if let (Some(name), Some(old)) = (open.watching, previous) {
                    let (old_head, old_base) = reader.saved(&old).map_err(read_error)?;
                    changed = head.files().get(&name) != old_head.files().get(&name)
                        || base.as_ref().and_then(|s| s.files().get(&name))
                            != old_base.as_ref().and_then(|s| s.files().get(&name));
                    if let (true, Some(lines)) = (changed, open.seen) {
                        // Without an answer the page waits for its reader.
                        kept = reader
                            .kept_lines(&old_head, &head, &name, lines)
                            .unwrap_or_default();
                    }
                }
            }
            let fresh = payload["head"]["requested"] == "WORKTREE";
            let navigation =
                report.map(|api| api.navigation_status(&reader, &repo, &payload, fresh));
            let mut result = json!({"changed":changed});
            if large {
                result["large"] = json!(true);
            }
            if let Some(line) = kept {
                result["seen_at"] = json!(line);
            }
            if let Some(notice) = notice {
                result["notice"] = json!(notice);
            }
            if let Some(status) = navigation {
                result["repo"] = json!(repo);
                result["navigation"] = status;
            }
            let shot = Exploration {
                repo,
                git,
                payload,
                target,
                opened: None,
            };
            result["exploration_id"] = json!(save(&directory, &shot)?);
            Ok(result)
        })
        .await
        .map_err(|_| Error::Panic)?
    }

    /// The page goes on from the first file to all of them.
    async fn all_files(&self, id: &str, report: bool) -> Result<Value> {
        let (id, shot) = self.exploration(id).await?;
        let mut result = json!({"changed":false,"exploration_id":id});
        if report {
            let api = self.clone();
            let navigation = tokio::task::spawn_blocking(move || {
                let reader = api.code.reader(&shot.repo).map_err(read_error)?;
                let fresh = shot.payload["head"]["requested"] == "WORKTREE";
                let status = api.navigation_status(&reader, &shot.repo, &shot.payload, fresh);
                Ok::<_, Error>((shot.repo, status))
            });
            let (repo, status) = navigation.await.map_err(|_| Error::Panic)??;
            result["repo"] = json!(repo);
            result["navigation"] = status;
        }
        Ok(result)
    }

    /// Builds the index of a version from that of the one the page leaves.
    async fn go_on(&self, from: &mut Map<String, Value>, id: &str) -> Result<Value> {
        let (repo, old) = self.viewer_subject(from).await?;
        let (_, new) = self.exploration(id).await?;
        if new.repo != repo {
            return Err(invalid("Choose a version of this repository"));
        }
        let api = self.clone();
        tokio::task::spawn_blocking(move || {
            let reader = api.code.reader(&repo).map_err(read_error)?;
            let versions = [&old.payload, &new.payload];
            let owner = Arc::downgrade(&api.viewer);
            let background = &api.viewer.background;
            background.follow(&repo, &reader, versions, api.directory.clone(), owner);
            Ok(json!({}))
        })
        .await
        .map_err(|_| Error::Panic)?
    }

    /// With the list that the page has open, or the newest one.
    pub(crate) async fn get_exploration(&self, id: &str, list: Option<&Value>) -> Result<Value> {
        let shot = self.saved_exploration(id).await?;
        // The comments come with all files, which say where their code is now.
        let whole = match partial(&shot.payload) {
            true => Whole::known(&self.directory, id),
            false => Some(id.into()),
        };
        let mut revision = Revision {
            payload: shot.payload,
            title: Path::new(&shot.repo)
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            ..Default::default()
        };
        let (mut title, mut list_id) = (None, None);
        let mut checks = Default::default();
        let mut partial = Default::default();
        let open = list.filter(|id| !id.is_null());
        let open = crate::dispatch::list_target(shot.repo.clone(), open)?;
        let mut found = self.store.list_view(open.clone()).await;
        if matches!(open, Target::List { .. }) && matches!(found, Err(Error::Missing(_))) {
            // It was removed, or the page comes from another repository.
            let newest = crate::dispatch::list_target(shot.repo.clone(), None)?;
            found = self.store.list_view(newest).await;
        }
        match found {
            Ok(list) => {
                list_id = Some(rvw_core::list_id::format(list.list.id));
                title = Some(list.list.title);
                let payload = match &whole {
                    Some(whole) => self.saved_exploration(whole).await?.payload,
                    None => revision.payload.clone(),
                };
                let mut items = list.list.items;
                // The first file alone does not say where the lines of the others are.
                for item in &mut items {
                    let path = item.target["path"].as_str();
                    if path.is_none_or(|path| !has(&payload, path)) {
                        item.origin = None;
                    }
                }
                revision.items = self.mapped_items(&shot.repo, Some(&payload), items).await?;
                checks = list.checks;
                partial = list.partial;
            }
            Err(Error::Missing(rvw_core::Missing::ReadingList)) => {}
            Err(e) => return Err(e),
        }
        let threads = if let Some(whole) = whole {
            let threads = self.store.repository_threads(shot.repo.clone()).await?;
            let to = Revision {
                payload: self.saved_exploration(&whole).await?.payload,
                ..Default::default()
            };
            self.mapped_threads(&shot.repo, &to, threads, None).await?
        } else {
            vec![]
        };
        for side in ["head", "base"] {
            if let Some(obj) = revision.payload[side].as_object_mut() {
                obj.remove("manifest");
            }
        }
        let repository = repository_name(&shot.repo).await?;
        let mut view = json!({"repo":shot.repo,"repository":repository,"git":shot.git,"target":shot.target,"revision":revision,"list_id":list_id,"list_title":title,"checks":checks,"partial":partial,"threads":threads});
        note_events(&mut view["revision"]["items"]);
        Ok(view)
    }
}

/// What the top bar calls a repository.
pub(crate) async fn repository_name(scope: &str) -> Result<String> {
    let root = PathBuf::from(scope);
    tokio::task::spawn_blocking(move || rvw_git::repository_name(&root))
        .await
        .map_err(|_| Error::Panic)
}

impl Api {
    /// The entries of a repository's list with the lines that their code has in this
    /// version, or in the repository as it is now.
    pub(crate) async fn mapped_items(
        &self,
        repo: &str,
        to: Option<&Value>,
        mut items: Vec<Item>,
    ) -> Result<Vec<Item>> {
        if items.iter().all(|i| i.origin.is_none()) {
            return Ok(items);
        }
        let (code, repo) = (self.code.clone(), repo.to_owned());
        let to = to.map(|payload| Revision {
            payload: payload.clone(),
            ..Default::default()
        });
        let permit = self.viewer.capacity.clone().acquire_owned().await;
        let permit = permit.expect("viewer remains open");
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            code.follow(&repo, to.as_ref(), &mut items)?;
            for item in &mut items {
                item.origin = None;
            }
            Ok(items)
        })
        .await
        .map_err(|_| Error::Panic)?
    }

    pub(crate) async fn items_now(&self, mut list: ReadingList) -> Result<ReadingList> {
        list.items = self.mapped_items(&list.scope, None, list.items).await?;
        Ok(list)
    }

    /// What the store has for the target that a page shows, whose lines can have moved.
    pub(crate) async fn stored_target(
        &self,
        list: Target,
        exploration: Option<String>,
        id: &str,
        shown: Value,
    ) -> Result<Value> {
        let ReadingList { items, scope, .. } = self.store.list_view(list).await?.list;
        let Some(item) = items.into_iter().find(|i| i.id == id) else {
            return Ok(shown);
        };
        let stored = item.target.clone();
        let to = match exploration {
            Some(id) => Some(self.exploration(&id).await?.1.payload),
            None => None,
        };
        let now = self.mapped_items(&scope, to.as_ref(), vec![item]).await?;
        if now[0].target != shown {
            return Err(rvw_core::Conflict::StaleItem.into());
        }
        Ok(stored)
    }

    pub(crate) async fn mapped_threads(
        &self,
        repo: &str,
        to: &Revision,
        mut threads: Vec<Thread>,
        submitted: Option<&Revision>,
    ) -> Result<Vec<Thread>> {
        let mut sources = std::collections::HashMap::new();
        let mut work = vec![];
        for (i, t) in threads.iter_mut().enumerate() {
            if t.outdated || t.anchor.data.is_null() {
                continue;
            }
            let source = if let Some(rev) = submitted {
                &rev.payload
            } else {
                let Some(id) = t.original.data["exploration_id"].as_str() else {
                    continue;
                };
                if !sources.contains_key(id) {
                    let (_, shot) = self.exploration(id).await?;
                    if shot.repo != repo {
                        return Err(invalid("Wrong repository for thread"));
                    }
                    sources.insert(id.to_owned(), shot.payload);
                }
                &sources[id]
            };
            if ["head", "base"]
                .iter()
                .any(|side| source[side]["manifest"] != to.payload[side]["manifest"])
            {
                work.push((
                    i,
                    Revision {
                        payload: source.clone(),
                        ..Default::default()
                    },
                ));
            }
        }
        if work.is_empty() {
            return Ok(threads);
        }
        let to = Revision {
            payload: to.payload.clone(),
            ..Default::default()
        };
        let code = self.code.clone();
        let repo = repo.to_owned();
        let permit = self
            .viewer
            .capacity
            .clone()
            .acquire_owned()
            .await
            .expect("viewer remains open");
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            for (index, from) in work {
                let t = &mut threads[index];
                if let Some(mapped) = relocate(&code, &repo, &from, &to, &t.anchor)? {
                    t.anchor = mapped;
                } else {
                    t.outdated = true;
                }
            }
            Ok(threads)
        })
        .await
        .map_err(|_| Error::Panic)?
    }

    /// Where the code of each draft is in the snapshot on screen. A draft keeps
    /// the snapshot it was written on. It is found by the rule for posted
    /// comments, so it never moves to other code. `gone` is a draft whose code is
    /// not here, and null one of another repository.
    pub(crate) async fn place_drafts(&self, mut v: Value) -> Result<Value> {
        let drafts: Vec<Map<String, Value>> = decode(v["drafts"].take())?;
        let fields = v
            .as_object_mut()
            .ok_or_else(|| invalid("Expected a JSON object"))?;
        let (repo, to) = self.viewer_subject(fields).await?;
        let mut work = vec![];
        for mut draft in drafts {
            let anchor = draft.remove("anchor").unwrap_or_default();
            // What cannot be read any more is not here either.
            work.push(match self.viewer_subject(&mut draft).await {
                Ok((scope, _)) if scope != repo => None,
                Ok((_, from)) => Some(Some((from, anchor))),
                Err(_) => Some(None),
            });
        }
        let code = self.code.clone();
        let permit = self
            .viewer
            .drafts
            .clone()
            .acquire_owned()
            .await
            .expect("viewer remains open");
        // Dropped with the request, when nobody waits for the answer any more.
        let asked = Arc::new(());
        let asks = Arc::downgrade(&asked);
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            let place = |(from, data)| -> Result<_> {
                let Ok(anchor) = code.anchor(&repo, Some(&from), data) else {
                    return Ok(None);
                };
                relocate(&code, &repo, &from, &to, &anchor)
            };
            let mut places = vec![];
            for draft in work {
                if asks.strong_count() == 0 {
                    break;
                }
                places.push(match draft {
                    None => Value::Null,
                    Some(draft) => match draft.map(place).transpose()?.flatten() {
                        Some(anchor) => json!({"anchor":anchor.data}),
                        None => json!({"gone":true}),
                    },
                });
            }
            Ok(json!(places))
        })
        .await
        .map_err(|_| Error::Panic)?
    }

    pub(crate) async fn exploration_comment(&self, mut v: Value) -> Result<Value> {
        let id: String = decode(v["exploration_id"].take())?;
        let (id, shot) = self.exploration(&id).await?;
        let (target, repo, rev, submitted) = if let Some(review) = v.get("review_id") {
            let review = crate::dispatch::review(review)?;
            let revision = decode(v["revision"].take())?;
            let (scope, rev) = self.store.subject(review, revision).await?;
            if scope != shot.repo {
                return Err(invalid("Choose this review's repository"));
            }
            (
                Target::Review { review, revision },
                scope,
                Revision {
                    payload: shot.payload,
                    ..Default::default()
                },
                Some(rev),
            )
        } else {
            if !v["anchor"].is_object() {
                return Err(invalid("Choose a file or line"));
            }
            let repo = shot.repo.clone();
            let (target, rev) = shot.thread_target(id);
            (target, repo, rev, None)
        };
        let code = self.code.clone();
        let data = v["anchor"].take();
        let push = decode::<Option<bool>>(v["push"].take())?.unwrap_or(false);
        let anchor = tokio::task::spawn_blocking(move || {
            let mut anchor = code.anchor(&repo, Some(&rev), data)?;
            if let Some(submitted) = submitted {
                if let Some(mut mapped) = relocate(&code, &repo, &rev, &submitted, &anchor)? {
                    mapped.source = anchor.source;
                    return Ok(mapped);
                }
                if push {
                    return Err(invalid(
                        "Push lines from the submitted review. This selection is outside it.",
                    ));
                }
                // Keep the comment on the review as a whole. Its source says
                // where the reader wrote it, without a place the review lacks.
                anchor.data = Value::Null;
                anchor.summary = "Outside the review".into();
            }
            Ok::<_, Error>(anchor)
        })
        .await
        .map_err(|_| Error::Panic)??;
        let thread = self
            .store
            .comment_on_snapshot(
                decode(v["key"].take())?,
                target,
                anchor,
                decode(v["body"].take())?,
                push,
            )
            .await?;
        Ok(json!({"thread_id":rvw_core::thread_id::format(thread)}))
    }
}

// Reuse review mapping, first on the original side and then on the other
// side. A successful move must still quote the original bytes.
fn relocate(
    code: &rvw_git::Code,
    repo: &str,
    from: &Revision,
    to: &Revision,
    anchor: &Anchor,
) -> Result<Option<Anchor>> {
    if anchor.data.is_null() {
        return Ok(Some(anchor.clone()));
    }
    let mut bare = anchor.clone();
    let data = bare
        .data
        .as_object_mut()
        .ok_or_else(|| invalid("Expected a code location"))?;
    data.remove("exploration_id");
    data.remove("content_id");
    code.remap_exploration(repo, from, to, &bare)
}

#[cfg(test)]
mod tests {
    use crate::operations::Action;
    use serde_json::json;

    #[tokio::test]
    async fn a_mistyped_path_is_named() {
        let root = tempfile::tempdir().unwrap();
        let repo = root.path().join("repo");
        std::fs::create_dir(&repo).unwrap();
        std::fs::write(repo.join("lib.rs"), "").unwrap();
        let api = crate::Api::open(root.path(), 0, "a".repeat(64)).await;
        let api = api.unwrap();
        for line in [None, Some(3)] {
            let open = json!({"path":repo.join("lob.rs"),"line":line});
            let error = api.explore(open).await.unwrap_err().to_string();
            assert_eq!(error, "lob.rs is not here, or Git ignores it");
        }
        api.shutdown().await;
    }

    /// With very many files a page starts on a version that has only the first one.
    #[tokio::test]
    async fn the_first_file_does_not_wait_for_all() {
        let root = tempfile::tempdir().unwrap();
        let repo = root.path().join("repo");
        std::fs::create_dir(&repo).unwrap();
        let git = |args: &[&str], input: &str| {
            let list = root.path().join("input");
            std::fs::write(&list, input).unwrap();
            let mut git = std::process::Command::new("git");
            let git = git.arg("-C").arg(&repo).args(args);
            let git = git.stdin(std::fs::File::open(list).unwrap());
            let out = git.output().unwrap();
            assert!(out.status.success(), "{out:?}");
            String::from_utf8(out.stdout).unwrap().trim().to_owned()
        };
        git(&["init", "-q"], "");
        let blob = git(&["hash-object", "-w", "--stdin"], "needle\n");
        // None of these is on disk, as in a sparse checkout.
        let names: Vec<_> = (0..60_001).map(|i| format!("many/{i}")).collect();
        let list = |entry: &dyn Fn(&String) -> String| names.iter().map(entry).collect::<String>();
        let entries = list(&|name| format!("100644 {blob}\t{name}\n"));
        git(&["update-index", "--index-info"], &entries);
        let paths = list(&|name| format!("{name}\n"));
        git(&["update-index", "--skip-worktree", "--stdin"], &paths);
        let (a, uses) = (
            "fn a() {}\n",
            "import { helper } from './lib';\nhelper();\n",
        );
        let lib = "export function helper() {}\n";
        for (name, text) in [
            ("README.md", "one\n"),
            ("a.rs", a),
            ("copy.rs", a),
            ("lib.ts", lib),
            ("use.ts", uses),
        ] {
            std::fs::write(repo.join(name), text).unwrap();
        }
        git(
            &["add", "README.md", "a.rs", "copy.rs", "lib.ts", "use.ts"],
            "",
        );
        std::fs::write(repo.join("new.rs"), "fn new() {}\n").unwrap();

        let api = crate::Api::open(root.path(), 0, "a".repeat(64)).await;
        let api = api.unwrap();
        let view = async |name, input| {
            let page = api.viewer_request(name, input).await?;
            let page = axum::body::to_bytes(page.into_body(), 1 << 24).await;
            let page = page.unwrap();
            let line = page.split(|b| *b == b'\n').next().unwrap();
            rvw_core::Result::Ok(serde_json::from_slice::<serde_json::Value>(line).unwrap())
        };
        // A folder opens with the file that it would open with otherwise.
        for (path, first) in [("", "README.md"), ("a.rs", "a.rs"), ("new.rs", "new.rs")] {
            let shot = api.explore(json!({"path":repo.join(path)})).await.unwrap();
            assert_eq!(shot["partial"], true);
            let id = shot["exploration_id"].as_str().unwrap();
            let shown = api.get_exploration(id, None).await.unwrap();
            assert_eq!(shown["target"]["path"], first);
            assert_eq!(shown["revision"]["payload"]["head"]["tree"], json!(null));
        }
        // An agent and what is unusual wait for all files.
        let shot = api.explore(json!({"repo":repo,"agent":true})).await;
        assert_eq!(shot.unwrap()["partial"], json!(null));
        // One that shows files has a version with those at once.
        let mut views = vec![];
        for (path, status) in [("a.rs", "found"), ("b.rs", "unverified")] {
            let mut place = json!({"path":path,"lines":[1,1]});
            place["reason"] = json!("Start here");
            let show = json!({"repo":repo,"locations":[place]});
            let show = api.viewer_action(Action::Show, format!("agent {path}"), show);
            let shown = show.await.unwrap();
            assert_eq!(shown["locations"][0]["status"], status);
            views.push(shown["snapshot"]["exploration_id"].clone());
            api.viewer.actions.forget();
        }
        for (id, whole) in views.iter().zip([false, true]) {
            let shot = api
                .get_exploration(id.as_str().unwrap(), None)
                .await
                .unwrap();
            assert_eq!(
                shot["revision"]["payload"]["head"]["tree"].is_string(),
                whole
            );
        }
        let error = api.explore(json!({"path":repo.join("b.rs")})).await;
        let error = error.unwrap_err().to_string();
        assert_eq!(error, "b.rs is not here, or Git ignores it");

        let open = json!({"path":repo.join("a.rs"),"line":1});
        let shot = api.explore(open.clone()).await.unwrap();
        let first = &shot["exploration_id"];
        let rows = json!({"exploration_id":first,"path":"a.rs"});
        assert_eq!(view("file_rows", rows).await.unwrap()["total"], 1);
        // What a name means is known when all files are.
        let uses = json!({"path":repo.join("use.ts")});
        let uses = api.explore(uses).await.unwrap()["exploration_id"].clone();
        let rows = json!({"exploration_id":uses,"path":"use.ts","navigation":true});
        let rows = api.viewer_request("file_rows", rows).await.unwrap();
        let rows = axum::body::to_bytes(rows.into_body(), 1 << 24)
            .await
            .unwrap();
        let names = String::from_utf8(rows.to_vec()).unwrap();
        let names = names.lines().nth(1).unwrap().to_owned();
        let waits = names.contains("\"pending\":true");
        assert!(waits || names.contains("lib.ts"), "{names}");
        // Nothing says that these are all files, or that another one is not there.
        let tree = json!({"exploration_id":first,"limit":1});
        assert_eq!(view("file_tree", tree).await.unwrap()["total"], 60_007);
        for (path, there) in [("many/7", true), ("many/no", false)] {
            let other = json!({"exploration_id":first,"path":path});
            assert_eq!(view("editor_status", other).await.is_ok(), there);
        }
        // Another comparison is one of all files.
        let compare = json!({"from":{"exploration_id":first},"compare":null});
        let whole = api.explore(compare).await.unwrap();
        let whole = whole["exploration_id"].as_str().unwrap();
        let whole = api.get_exploration(whole, None).await.unwrap();
        assert!(whole["revision"]["payload"]["head"]["tree"].is_string());

        // The file changes before all are listed. The version with all files has it as it is
        // on screen, and the next look finds the change.
        let shot = api.explore(open.clone()).await.unwrap();
        let first = shot["exploration_id"].clone();
        std::fs::write(repo.join("a.rs"), "\nfn a() {}\n").unwrap();
        let refresh = |id: &serde_json::Value| {
            let from = json!({"exploration_id":id});
            json!({"from":from,"refresh":true,"watching":"a.rs","seen":[1,1]})
        };
        let whole = api.explore(refresh(&first)).await.unwrap();
        assert_eq!(whole["changed"], false);
        let whole = whole["exploration_id"].clone();
        let rows = json!({"exploration_id":whole,"path":"a.rs"});
        assert_eq!(view("file_rows", rows).await.unwrap()["total"], 1);
        let next = api.explore(refresh(&whole)).await.unwrap();
        assert_eq!(
            (&next["changed"], &next["seen_at"]),
            (&json!(true), &json!(2))
        );

        // What is saved from the first file on belongs to all files, for an agent too.
        let start =
            json!({"exploration_id":first,"body":"Why?","anchor":{"path":"copy.rs","lines":[1,1]}});
        let mut op = crate::operations::OPERATIONS.iter();
        let op = op.find(|op| op.name == "start_thread").unwrap();
        let agent = rvw_core::AgentSession::new("agent".into()).unwrap();
        let thread = api.dispatch(op, agent, start);
        thread.await.unwrap();
        let comment = json!({"exploration_id":first,"body":"Here","anchor":{"path":"a.rs","side":"head","lines":[1,1]}});
        api.exploration_comment(comment).await.unwrap();
        let shown = api
            .get_exploration(first.as_str().unwrap(), None)
            .await
            .unwrap();
        for thread in shown["threads"].as_array().unwrap() {
            assert_eq!(thread["original"]["data"]["exploration_id"], whole);
            assert_eq!(thread["outdated"], false);
        }
        assert_eq!(shown["threads"].as_array().unwrap().len(), 2);
        // A draft from then finds its line, also after another start of the daemon.
        let draft =
            json!({"exploration_id":first,"anchor":{"path":"a.rs","side":"head","lines":[1,1]}});
        let now = next["exploration_id"].clone();
        let place = json!({"exploration_id":now,"drafts":[draft]});
        api.viewer.whole.0.lock().unwrap().clear();
        let places = api.place_drafts(place).await.unwrap();
        assert_eq!(places[0]["anchor"]["lines"], json!([2, 2]), "{places}");
        // A file with the same text that was always there is not where it went.
        std::fs::remove_file(repo.join("a.rs")).unwrap();
        let gone = api
            .explore(json!({"repo":repo,"agent":true}))
            .await
            .unwrap();
        let gone = gone["exploration_id"].as_str().unwrap().to_owned();
        let gone = api.get_exploration(&gone, None).await.unwrap();
        let threads = gone["threads"].as_array().unwrap();
        let on = |path| {
            threads
                .iter()
                .find(|t| t["original"]["data"]["path"] == path)
        };
        assert_eq!(on("a.rs").unwrap()["outdated"], true);
        assert_eq!(on("copy.rs").unwrap()["outdated"], false);
        // One that the base does not have can be a renamed one, so it waits.
        std::fs::write(repo.join("a.rs"), "fn a() {}\n").unwrap();
        git(
            &[
                "-c",
                "user.name=T",
                "-c",
                "user.email=t@example.com",
                "commit",
                "-qm",
                "one",
            ],
            "",
        );
        for (path, partial) in [("a.rs", json!(true)), ("new.rs", json!(null))] {
            let open = json!({"path":repo.join(path),"compare":"HEAD"});
            assert_eq!(
                api.explore(open).await.unwrap()["partial"],
                partial,
                "{path}"
            );
        }

        // What a person saves meanwhile is saved once, also when its page is closed.
        std::fs::write(repo.join("a.rs"), "fn a() {}\nfn b() {}\n").unwrap();
        let open_changed = json!({"path":repo.join("a.rs"),"compare":"HEAD"});
        let shot = api.explore(open_changed).await.unwrap();
        assert_eq!(shot["partial"], true);
        let id = shot["exploration_id"].clone();
        let browser = api.store.pair_browser([7; 32]).await.unwrap();
        let owner = async |action, input| {
            let known = api.store.authenticate_browser(browser, [7; 32], false);
            let browser = known.await.unwrap().unwrap();
            api.owner(browser, action, input).await
        };
        let (listing, held) = (api.viewer.clone(), std::sync::mpsc::channel::<()>());
        let (locked, waits) = std::sync::mpsc::channel();
        let list = std::thread::spawn(move || {
            let _list = listing.whole.0.lock().unwrap();
            locked.send(()).unwrap();
            held.1.recv().unwrap();
        });
        waits.recv().unwrap();
        let anchor = json!({"path":"a.rs","side":"head","lines":[2,2]});
        let comment = json!({"exploration_id":id,"key":"one","body":"Closed","anchor":anchor});
        let mark = json!({"exploration_id":id,"mark":{"path":"a.rs","read":true}});
        let item = json!({"repo":repo,"exploration_id":id,"key":"two","items":[{"path":"copy.rs","note":""}]});
        for (action, input) in [
            ("comment", &comment),
            ("read_files", &mark),
            ("add_items", &item),
        ] {
            let request = owner(action, input.clone());
            let gone = tokio::time::timeout(std::time::Duration::from_millis(100), request).await;
            assert!(gone.is_err(), "{action} did not wait");
        }
        let scope = repo.canonicalize().unwrap().to_str().unwrap().to_owned();
        let closed = async || {
            let threads = api.store.repository_threads(scope.clone()).await.unwrap();
            threads
                .iter()
                .filter(|t| t.comments[0].body == "Closed")
                .count()
        };
        assert_eq!(closed().await, 0);
        held.0.send(()).unwrap();
        list.join().unwrap();
        let start = std::time::Instant::now();
        let saved = async || {
            let read = owner("read_files", json!({"exploration_id":id}))
                .await
                .unwrap();
            let list = api.store.reading_list(scope.clone()).await;
            let listed = list.is_ok_and(|l| l.items.len() == 1);
            closed().await == 1 && listed && read["files"] == json!(["a.rs"])
        };
        while !saved().await {
            assert!(start.elapsed().as_secs() < 30, "something was lost");
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        // A page that was reloaded sends it again.
        let first = owner("comment", comment.clone()).await.unwrap();
        assert_eq!(owner("comment", comment).await.unwrap(), first);
        assert_eq!(closed().await, 1);

        // What is wrong with the others is said when they are read, and again until it is not.
        let conflict = format!("100644 {blob} 1\tconflict\n");
        git(&["update-index", "--index-info"], &conflict);
        let shot = api.explore(open).await.unwrap();
        let from = json!({"exploration_id":shot["exploration_id"]});
        let all = json!({"from":from,"refresh":true,"report":true});
        for _ in 0..2 {
            let error = api.explore(all.clone()).await.unwrap_err().to_string();
            assert_eq!(error, "unmerged index entry conflict");
        }
        git(&["update-index", "--force-remove", "conflict"], "");
        let whole = api.explore(all).await.unwrap();
        assert!(whole["navigation"].is_array() && whole["repo"].is_string());
    }
}
