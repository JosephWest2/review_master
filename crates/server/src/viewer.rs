//! Viewer reads resolve a saved review or exploration. Only explicit exploration
//! actions capture new snapshots from paths or revision names.
mod actions;
mod colours;
mod editor;
mod exploration;
mod markdown;
mod marks;
pub use colours::{COLOUR_HELPER, colour_helper};
pub(crate) use exploration::repository_name;
pub(crate) use markdown::note_events;
mod navigation;
use axum::{
    body::Body,
    response::{IntoResponse, Response},
};
use futures_util::{StreamExt, stream};
mod rows;
mod search;
mod tree;

use crate::Api;
use rvw_core::{Error, Result, Revision};
use rvw_git::{Comparison, Reader};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::HashSet, sync::Arc, time::Duration};

/// How long a file or a Markdown text may take to colour before it is shown
/// without colours. A test checks which colours arrive, not how fast.
const HIGHLIGHT_TIME: Duration = if cfg!(test) {
    Duration::from_secs(86_400)
} else {
    Duration::from_millis(500)
};

#[derive(Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Which {
    Base,
    Head,
}

pub(super) struct Viewer {
    actions: actions::Windows,
    searches: Arc<tokio::sync::Semaphore>,
    capacity: Arc<tokio::sync::Semaphore>,
    /// Text needs no snapshot, so it never holds up a file.
    text: Arc<tokio::sync::Semaphore>,
    /// Where drafts are now. Nobody waits for that to read a file.
    drafts: Arc<tokio::sync::Semaphore>,
    /// Helpers that colour. A few at once leave room to read other files.
    quick: tokio::sync::Semaphore,
    slow: tokio::sync::Semaphore,
    cache: rows::Cache,
    background: navigation::Background,
    pub(crate) importing: Arc<tokio::sync::Semaphore>,
    indexes: tokio::sync::watch::Sender<(u64, String)>,
    /// How often a mark on a changed file was set or taken back.
    marks: tokio::sync::watch::Sender<u64>,
    quotes: rows::Lru<(rows::FileKey, bool), String>,
    whole: exploration::Whole,
}

impl Viewer {
    /// Whether a window that is still there shows this repository.
    pub(crate) fn shows(&self, repo: &str) -> bool {
        self.actions.shows(repo)
    }
    #[cfg(test)]
    pub(crate) fn open(&self, repo: &str, snapshot: serde_json::Value) {
        self.actions.open(repo, snapshot);
    }

    pub(crate) fn index_changed(&self, scope: &str) {
        self.indexes.send_modify(|(version, repo)| {
            *version += 1;
            *repo = scope.into();
        });
    }

    /// Forgets the files read last. Their many small blocks also keep the
    /// freed memory between them from going back to the system.
    fn rest(&self) {
        self.cache.clear();
        self.quotes.clear();
    }

    #[cfg(test)]
    pub(crate) fn open_exploration(&self, id: &str) {
        self.actions.open_exploration(id);
    }
}

impl Default for Viewer {
    fn default() -> Self {
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
        Self {
            actions: Default::default(),
            searches: Arc::new(tokio::sync::Semaphore::new(2)),
            capacity: Arc::new(tokio::sync::Semaphore::new(2)),
            text: Arc::new(tokio::sync::Semaphore::new(1)),
            drafts: Arc::new(tokio::sync::Semaphore::new(1)),
            quick: tokio::sync::Semaphore::new(2),
            slow: tokio::sync::Semaphore::new((cores / 2).clamp(1, 4)),
            cache: Default::default(),
            background: Default::default(),
            importing: Arc::new(tokio::sync::Semaphore::new(1)),
            indexes: tokio::sync::watch::channel((0, String::new())).0,
            marks: tokio::sync::watch::channel(0).0,
            quotes: Default::default(),
            whole: Default::default(),
        }
    }
}

fn invalid(message: impl Into<String>) -> Error {
    Error::Invalid(message.into())
}
fn decode<T: for<'de> Deserialize<'de>>(v: Value) -> Result<T> {
    serde_json::from_value(v).map_err(|e| invalid(rvw_core::misfit(&e)))
}
/// Only the page asks for these, so what cannot be read comes from another version.
fn from_page<T: for<'de> Deserialize<'de>>(v: Value) -> Result<T> {
    decode(v)
        .map_err(|_| invalid("Review Master was updated. Reload this page to use the new version."))
}
fn json(value: impl Serialize) -> Result<Vec<u8>> {
    serde_json::to_vec(&value).map_err(|_| invalid("Cannot encode viewer data"))
}
fn read_error(e: anyhow::Error) -> Error {
    if rvw_git::exhausted(&e) {
        Error::Descriptors
    } else {
        invalid("Cannot read this snapshot. Check the local repository and reader limits.")
    }
}

enum IndexTarget {
    Named(String),
    Saved(Box<Revision>, Which),
}

impl IndexTarget {
    fn read(self, reader: &Reader) -> Result<rvw_git::Snapshot> {
        match self {
            Self::Named(at) => reader.snapshot(&at).map_err(|error| {
                if error.is::<rvw_git::ShallowRepository>() {
                    invalid(format!("{error}. WORKTREE attaches to the working tree."))
                } else {
                    read_error(error)
                }
            }),
            Self::Saved(revision, side) => {
                let (head, base) = reader.saved(&revision).map_err(read_error)?;
                match side {
                    Which::Head => Ok(head),
                    Which::Base => base.ok_or_else(|| invalid("No comparison base")),
                }
            }
        }
    }
}

impl Api {
    pub(super) async fn window_indexes(
        &self,
        action: crate::operations::Action,
        scope: String,
        revision: Revision,
        mut input: Value,
    ) -> Result<Value> {
        let side = decode(input["side"].take())?;
        let target = IndexTarget::Saved(Box::new(revision), side);
        if action == crate::operations::Action::DetachIndex {
            let language = match input["language"].as_str() {
                Some(name) => crate::indexing::slot(name)?,
                None => return Err(invalid("Choose an index to detach")),
            };
            return self
                .change_target(
                    scope,
                    target,
                    None,
                    (
                        Some(language),
                        Some(input["project"].as_str().unwrap_or(".").into()),
                    ),
                )
                .await;
        }
        let api = self.clone();
        tokio::task::spawn_blocking(move || {
            let reader = api.code.reader(&scope).map_err(read_error)?;
            let snapshot = target.read(&reader)?;
            let mut builds = api.builds.list(Some(&scope))?;
            crate::indexing::once(&mut builds);
            // While one runs, no other can start.
            let idle = builds.iter().all(|b| b.finished());
            let elsewhere = idle && snapshot.commit().is_some() && {
                let now = reader.clone().unsaved().snapshot("WORKTREE");
                now.is_ok_and(|now| now.tree() != snapshot.tree())
            };
            let mut indexes = api.snapshot_indexes(&scope, &snapshot);
            if snapshot.commit().is_none() || idle && !elsewhere {
                // The code changed since they were built.
                let earlier = crate::scip::built(&api.directory, &scope);
                let gave_up = api.gave_up(&scope);
                for entry in indexes.iter_mut().filter(|e| e["state"] == "parser") {
                    let same = |(language, project): &(String, String)| {
                        entry["language"] == **language && entry["project"] == **project
                    };
                    let same = earlier.iter().any(same);
                    entry["earlier"] = serde_json::json!(same);
                    if same && gave_up {
                        entry["warnings"] = serde_json::json!([crate::indexing::GAVE_UP]);
                    }
                }
                for entry in &mut indexes {
                    if entry["state"] != "attached" && api.watches.held(&scope, entry) {
                        entry["warnings"] = serde_json::json!([crate::indexing::HELD]);
                    }
                }
                // What a build by the button would lack. It has the daemon's environment.
                let without = |e: &Value| e["state"] == "parser";
                let at: Vec<_> = (0..indexes.len())
                    .filter(|i| without(&indexes[*i]))
                    .collect();
                let mut rows: Value = at.iter().map(|i| indexes[*i].take()).collect();
                let environment = |name: &str| std::env::var_os(name);
                crate::indexing::navigation_requirements(&mut rows, &scope, None, environment);
                for (i, row) in at
                    .into_iter()
                    .zip(rows.as_array_mut().into_iter().flatten())
                {
                    indexes[i] = row.take();
                }
            }
            let can_keep = api.settings().number("index.rebuild_seconds") > 0
                && reader.is_worktree_root().unwrap_or(false);
            Ok(serde_json::json!({
                "indexers":api.indexers(), "indexes":indexes, "builds":builds,
                "reused":api.reused(&reader, &scope)?,
                "languages":crate::indexing::sources(&snapshot), "elsewhere":elsewhere,
                "commit":snapshot.commit(), "tree":snapshot.tree(), "repo":scope,
            "keeps":can_keep.then(|| api.keeps(&reader, &scope)[0]),
                "stored":crate::scip::size(&api.directory, &scope)
            }))
        })
        .await
        .map_err(|_| Error::Panic)?
    }

    pub(crate) async fn change_index(
        &self,
        scope: String,
        at: String,
        file: Option<std::path::PathBuf>,
        only: (Option<&'static str>, Option<String>),
    ) -> Result<Value> {
        self.change_target(scope, IndexTarget::Named(at), file, only)
            .await
    }

    async fn change_target(
        &self,
        scope: String,
        at: IndexTarget,
        file: Option<std::path::PathBuf>,
        only: (Option<&'static str>, Option<String>),
    ) -> Result<Value> {
        // The rest of the request's budget is for the change itself.
        let limit = std::time::Duration::from_secs(60);
        let permit = self.viewer.importing.clone().acquire_owned();
        let permit = tokio::time::timeout(limit, permit).await.map_err(|_| {
            invalid("Another index is still being imported after 60 seconds, so nothing changed. Try again when it has ended.")
        })?;
        let permit = permit.map_err(|_| Error::Panic)?;
        self.import(permit, scope, at, file, only, None).await
    }

    /// Attach a built index to the working tree as it is now, after any
    /// import already running.
    pub(crate) async fn attach_built(
        &self,
        scope: String,
        file: std::path::PathBuf,
        inputs: crate::scip::Inputs,
    ) -> Result<Value> {
        let permit = self.viewer.importing.clone().acquire_owned().await;
        let permit = permit.map_err(|_| Error::Panic)?;
        let attached = self
            .import(
                permit,
                scope.clone(),
                IndexTarget::Named("WORKTREE".into()),
                Some(file),
                (None, None),
                Some(inputs),
            )
            .await?;
        if let Err(e) = self.remove_unused_indexes(scope, &attached).await {
            eprintln!("Cannot remove indexes of earlier working trees: {e}");
        }
        Ok(attached)
    }

    /// The working tree that a build just covered replaces the one before. An
    /// index of that goes, unless a review, a comment or a page still shows it.
    async fn remove_unused_indexes(&self, scope: String, attached: &Value) -> Result<()> {
        let permit = self.viewer.importing.clone().acquire_owned().await;
        let permit = permit.map_err(|_| Error::Panic)?;
        let payloads = self.store.payloads(scope.clone()).await?;
        let mut shown: HashSet<_> = payloads.iter().flat_map(exploration::trees).collect();
        shown.extend(attached["tree"].as_str().map(str::to_owned));
        let threads = self.store.repository_threads(scope.clone()).await?;
        // Comments and open windows hold on to theirs, commit or not.
        let held = threads
            .iter()
            .filter_map(|t| t.original.data["exploration_id"].as_str())
            .map(str::to_owned)
            .chain(self.viewer.actions.explorations())
            .collect();
        let (code, directory) = (self.code.clone(), self.directory.clone());
        let newest = self.settings().number("index.max_commits");
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            let (now, lately) = exploration::shown(&directory, &scope, &held)?;
            shown.extend(now);
            let reader = code.reader(&scope).map_err(read_error)?;
            let mut visited = reader.visited().unwrap_or_default();
            // Without a commit no state of the working tree has one.
            visited.insert(Default::default());
            crate::scip::remove_unused(&directory, &scope, [&shown, &lately], &visited, newest);
            Ok(())
        })
        .await
        .map_err(|_| Error::Panic)?
    }

    async fn import(
        &self,
        permit: tokio::sync::OwnedSemaphorePermit,
        scope: String,
        at: IndexTarget,
        file: Option<std::path::PathBuf>,
        (language, project): (Option<&'static str>, Option<String>),
        inputs: Option<crate::scip::Inputs>,
    ) -> Result<Value> {
        let viewer = self.viewer.clone();
        let code = self.code.clone();
        let directory = self.directory.clone();
        let settings = self.settings();
        let builds = self.builds.clone();
        let watches = self.watches.clone();
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            let reader = code.reader(&scope).map_err(read_error)?;
            let snapshot = at.read(&reader)?;
            let mut result = crate::scip::change(
                &directory,
                &scope,
                &reader,
                &snapshot,
                file.as_deref(),
                inputs.as_ref(),
                (language, project.as_deref()),
                &settings,
            )
            .map_err(|e| invalid(format!("{e:#}")));
            if let Ok(value) = &mut result
                && file.is_none()
            {
                watches.detach(&directory, &scope, language, project.as_deref());
                if builds.withdraw(&scope, language, project.as_deref()) {
                    value["removed"] = true.into();
                }
            }
            if let Ok(value) = &result
                && value["removed"] != false
            {
                if file.is_none() {
                    builds.detach(&scope, language, project.as_deref());
                }
                viewer.background.invalidate(&scope);
                viewer.index_changed(&scope);
            }
            trim();
            result
        })
        .await
        .map_err(|_| Error::Panic)?
    }

    fn rows_index(
        &self,
        (scope, revision): (String, Revision),
        shot: actions::Shot,
    ) -> Result<Arc<navigation::Subject>> {
        let reader = self.code.reader(&scope).map_err(read_error)?;
        let (directory, owner) = (self.directory.clone(), Arc::downgrade(&self.viewer));
        let ask = navigation::Ask::Rows;
        let background = &self.viewer.background;
        let job = background.schedule(scope, &reader, &revision, ask, directory, owner)?;
        job.called_by(shot);
        Ok(job)
    }

    pub(super) async fn viewer_request(&self, name: &str, mut input: Value) -> Result<Response> {
        let shot = actions::shot(&input);
        let fields = input
            .as_object_mut()
            .ok_or_else(|| invalid("Expected a JSON object"))?;
        let document = name == "markdown";
        let text = document && fields.contains_key("text");
        // Reading the file that a page starts with does not wait for all others.
        let mut subject = None;
        let mut some = None;
        if !text {
            let all = fields.clone();
            let path = all.get("path").and_then(Value::as_str).unwrap_or("");
            let reads = matches!(
                name,
                "file_rows" | "markdown" | "editor_status" | "open_editor"
            );
            let shown = self.shown_subject(fields, true).await?;
            subject = Some(if !exploration::partial(&shown.1.payload) {
                shown
            } else if reads && exploration::has(&shown.1.payload, path) {
                some = Some(all);
                shown
            } else {
                self.viewer_subject(&mut all.clone()).await?
            });
        }
        let (scope, revision) = subject.unwrap_or_default();
        if name == "file_rows" && fields.remove("colour") == Some(Value::Bool(true)) {
            let path = decode(fields.get("path").cloned().unwrap_or_default())?;
            self.colour(scope.clone(), revision.clone(), path).await?;
        }
        // Keep the permit in the blocking task even on disconnect.
        let permit = if text {
            &self.viewer.text
        } else {
            &self.viewer.capacity
        };
        let permit = permit
            .clone()
            .acquire_owned()
            .await
            .expect("viewer remains open");
        if document && let Some(text) = fields.remove("text") {
            if !fields.is_empty() {
                return Err(invalid("Send Markdown text or a saved file"));
            }
            let text: String = decode(text)?;
            return tokio::task::spawn_blocking(move || {
                let _permit = permit;
                markdown::render(&text).map(reply)
            })
            .await
            .map_err(|_| invalid("Cannot render Markdown"))?;
        }
        let directory = self.directory.clone();
        let editor = matches!(name, "editor_status" | "open_editor");
        let command = (name == "open_editor").then(|| self.settings.snapshot().editor());
        let tree = name == "file_tree";
        let lookup = name == "navigation";
        let symbols = name == "symbols";
        let texts = name == "source_lines";
        let index = (tree || name == "file_rows")
            && decode::<bool>(fields.remove("navigation").unwrap_or(Value::Bool(false)))?;
        let code = self.code.clone();
        let viewer = self.viewer.clone();
        let api = self.clone();
        tokio::task::spawn_blocking(move || {
            let reader = code.reader(&scope).map_err(read_error)?;
            if editor {
                let _permit = permit;
                let request: editor::Request = from_page(input)?;
                let path = viewer.cache.file_path(&reader, &revision, &request.path)?;
                return editor::handle(&scope, &path, request.line, command);
            }
            if document {
                let _permit = permit;
                return viewer
                    .cache
                    .document(&reader, &revision, from_page(input)?)
                    .map(reply);
            }
            if texts {
                let _permit = permit;
                return search::source_lines(&reader, &revision, from_page(input)?).map(reply);
            }
            let owner = Arc::downgrade(&viewer);
            if tree {
                // Who looks for a file in a version that is not on screen needs
                // no index of it, and the one on screen may be waited for.
                if index {
                    let ask = navigation::Ask::Tree;
                    let background = &viewer.background;
                    background
                        .schedule(scope, &reader, &revision, ask, directory, owner)?
                        .called_by(shot);
                }
                let _permit = permit;
                return with_view(&reader, &revision, |view| {
                    tree::page(&reader, view, &revision, from_page(input)?).map(reply)
                });
            }
            if lookup && input["action"] == "attached" {
                let _permit = permit;
                let job = navigation::Subject::new(
                    owner,
                    scope,
                    directory,
                    reader,
                    revision,
                    Arc::default(),
                );
                return job.attached_ids().map(reply);
            }
            let ask = match input["action"].as_str() {
                _ if symbols => navigation::Ask::Point,
                _ if !lookup => navigation::Ask::Rows,
                Some("links") => navigation::Ask::Links,
                _ => navigation::Ask::Point,
            };
            let job = if some.is_some() {
                // No index is of the first file alone.
                let (revision, known) = (revision.clone(), Arc::default());
                navigation::Subject::new(owner, scope, directory, reader.clone(), revision, known)
                    .into()
            } else {
                viewer
                    .background
                    .schedule(scope, &reader, &revision, ask, directory, owner)?
            };
            job.called_by(shot.clone());
            if symbols {
                let _permit = permit;
                return job.symbols(&from_page(input)?).map(reply);
            }
            if lookup {
                let _permit = permit;
                job.request(from_page(input)?).map(reply)
            } else {
                let (mut bytes, head, base) =
                    viewer
                        .cache
                        .page(&reader, &revision, from_page(input)?, &job)?;
                if !index {
                    return Ok(reply(bytes));
                }
                // Yield the complete row page before starting resolution, even
                // on a warm index. The second record can be consumed later.
                bytes.push(b'\n');
                let first = stream::once(async move { Ok::<_, std::io::Error>(bytes) });
                let tail = stream::once(async move {
                    let mut permit = Some(permit);
                    let mut whole = None;
                    if let Some(mut fields) = some {
                        // What its names mean is known when all files are.
                        permit = None;
                        let subject = api.viewer_subject(&mut fields).await;
                        whole = Some(subject.map_err(std::io::Error::other)?);
                    }
                    tokio::task::spawn_blocking(move || {
                        let _permit = permit;
                        let job = match whole {
                            Some(subject) => api.rows_index(subject, shot)?,
                            None => job,
                        };
                        job.both(&head, &base)
                    })
                    .await
                    .map_err(std::io::Error::other)?
                    .map_err(std::io::Error::other)
                });
                Ok(records(first.chain(tail)))
            }
        })
        .await
        .map_err(|_| invalid("Cannot prepare viewer data"))?
    }
}

fn reply(bytes: Vec<u8>) -> Response {
    (
        [
            ("content-type", "application/json"),
            ("cache-control", "no-store"),
        ],
        bytes,
    )
        .into_response()
}

fn records(
    lines: impl futures_util::Stream<Item = std::io::Result<Vec<u8>>> + Send + 'static,
) -> Response {
    (
        [
            ("content-type", "application/x-ndjson"),
            ("cache-control", "no-store"),
        ],
        Body::from_stream(lines),
    )
        .into_response()
}

fn with_view<T>(
    reader: &Reader,
    revision: &Revision,
    f: impl FnOnce(&Comparison<'_>) -> Result<T>,
) -> Result<T> {
    let result = {
        let (at, base) = reader.saved(revision).map_err(read_error)?;
        let view = reader.compare(&at, base.as_ref()).map_err(read_error)?;
        f(&view)
    };
    trim();
    result
}
pub(crate) fn trim() {
    // Large manifests and parser trees leave tens of MiB in glibc's worker
    // arenas even after drop. Return free pages after a cold load, never
    // on a row cache hit. Other allocators manage this themselves.
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    // SAFETY: malloc_trim takes no pointers and is thread safe.
    unsafe {
        libc::malloc_trim(0);
    }
}
