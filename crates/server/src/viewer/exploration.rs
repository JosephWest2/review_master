use super::*;
use crate::operations::Action;
use rvw_core::{Anchor, Kind, Target, Thread};
use serde_json::{Map, json};
use std::{
    io::{Read, Write},
    path::{Path, PathBuf},
};

#[derive(Serialize, Deserialize)]
pub(crate) struct Exploration {
    pub repo: String,
    pub payload: Value,
    pub git: bool,
    pub target: Option<Value>,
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
            && let Ok(shot) = serde_json::from_slice::<Exploration>(&std::fs::read(entry.path())?)
            && shot.repo == repo
        {
            let found = if named { &mut now } else { &mut lately };
            found.extend(trees(&shot.payload));
        }
    }
    Ok((now, lately))
}

impl Api {
    pub(crate) async fn exploration(&self, id: &str) -> Result<Exploration> {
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

    /// Resolve once before dispatching rows, tree, search or navigation. Reads
    /// never register a scope, resolve moving refs or capture a working tree.
    pub(crate) async fn viewer_subject(
        &self,
        fields: &mut Map<String, Value>,
    ) -> Result<(String, Revision)> {
        if let Some(value) = fields.remove("exploration_id") {
            let shot = self.exploration(&decode::<String>(value)?).await?;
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
                let items = match self.store.reading_list(shot.repo.clone()).await {
                    Ok(list) => list.items,
                    Err(Error::Missing(rvw_core::Missing::ReadingList)) => vec![],
                    Err(e) => return Err(e),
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
    // An agent asks, so the person has not opened the repository.
    #[serde(default)]
    agent: bool,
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
                .or_else(|| open.repo.map(PathBuf::from))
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
            if let Some(settings) = usual.filter(|_| git) {
                // Settings of the repository that cannot be read do not keep it closed.
                let name = settings.value_in(&reader, crate::settings::COMPARE);
                let name = name.unwrap_or_default();
                if let Some(name) = name.as_str().filter(|name| *name != "none") {
                    match reader.capture(name) {
                        Ok(base) => payload["base"] = base,
                        Err(e) => {
                            notice = Some(format!("Opened without the comparison with {name}: {e}"))
                        }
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
            let bytes = json(Exploration {
                repo,
                git,
                payload,
                target,
            })?;
            let id = blake3::hash(&bytes).to_hex().to_string();
            std::fs::create_dir_all(&directory)?;
            let dest = directory.join(&id);
            if !dest.exists() {
                let mut file = tempfile::NamedTempFile::new_in(&directory)?;
                file.write_all(&bytes)?;
                file.persist(dest).map_err(|e| Error::Io(e.error))?;
            }
            result["exploration_id"] = json!(id);
            Ok(result)
        })
        .await
        .map_err(|_| Error::Panic)?
    }

    /// Builds the index of a version from that of the one the page leaves.
    async fn go_on(&self, from: &mut Map<String, Value>, id: &str) -> Result<Value> {
        let (repo, old) = self.viewer_subject(from).await?;
        let new = self.exploration(id).await?;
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

    pub(crate) async fn get_exploration(&self, id: &str) -> Result<Value> {
        let shot = self.exploration(id).await?;
        let mut revision = Revision {
            payload: shot.payload,
            title: Path::new(&shot.repo)
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            ..Default::default()
        };
        let mut title = None;
        let mut checks = Default::default();
        let mut partial = Default::default();
        match self.store.list_view(shot.repo.clone()).await {
            Ok(list) => {
                title = Some(list.list.title);
                revision.items = list.list.items;
                checks = list.checks;
                partial = list.partial;
            }
            Err(Error::Missing(rvw_core::Missing::ReadingList)) => {}
            Err(e) => return Err(e),
        }
        let threads = self.store.repository_threads(shot.repo.clone()).await?;
        let threads = self
            .mapped_threads(&shot.repo, &revision, threads, None)
            .await?;
        for side in ["head", "base"] {
            if let Some(obj) = revision.payload[side].as_object_mut() {
                obj.remove("manifest");
            }
        }
        let mut view = json!({"repo":shot.repo,"git":shot.git,"target":shot.target,"revision":revision,"list_title":title,"checks":checks,"partial":partial,"threads":threads});
        note_events(&mut view["revision"]["items"]);
        Ok(view)
    }
}

impl Api {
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
                    let shot = self.exploration(id).await?;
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
        let shot = self.exploration(&id).await?;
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
            .comment_on_snapshot(target, anchor, decode(v["body"].take())?, push)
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
}
