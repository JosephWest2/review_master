//! Builds indexes again after their code changed, if a setting says so. Only
//! what somebody has built once in a repository that a window shows, once its
//! code has been still for a while.
use super::*;
use std::sync::Mutex;
use tokio::time::Instant;

/// So many builds in a row that failed, or during which files changed that nobody
/// edits in between, are the last until somebody asks. The build can be what
/// writes them.
const TRIES: u8 = 3;

#[derive(Default)]
struct Watch {
    /// The working tree when somebody last looked, and since when.
    tree: String,
    since: Option<Instant>,
    /// Somebody waits for it to be still.
    waits: bool,
    /// Builds in a row that failed since somebody last asked for one.
    failed: u8,
    /// Builds in a row during which files changed, and the tree after the last one.
    changed: u8,
    after: String,
    /// What the last build that somebody asked for got from its caller.
    environment: Vec<(String, String)>,
}

impl Watch {
    fn saw(&mut self, tree: &str) -> bool {
        let new = self.tree != tree;
        if new {
            self.tree = tree.into();
            self.since = Some(Instant::now());
        }
        new
    }
    fn stopped(&self) -> bool {
        self.failed >= TRIES || self.changed >= TRIES
    }
}

/// What to build although nobody asks now, and the working tree that was still.
pub(super) struct Again {
    pub only: HashSet<Key>,
    pub tree: String,
}

/// Languages and projects by repository.
type Projects = HashMap<String, HashSet<(String, String)>>;

#[derive(Default)]
pub(crate) struct Watches {
    all: Mutex<HashMap<String, Watch>>,
    /// Held while the file of [`Watches::detached`] is written.
    file: Mutex<()>,
}

impl Watches {
    fn with<T>(&self, repo: &str, f: impl FnOnce(&mut Watch) -> T) -> T {
        let mut all = self.all.lock().unwrap_or_else(|e| e.into_inner());
        f(all.entry(repo.to_owned()).or_default())
    }
    /// Somebody asks for a build, so whatever stopped the others may be gone.
    pub(super) fn asked(&self, repo: &str, environment: &[(String, String)]) {
        self.with(repo, |w| {
            (w.failed, w.changed) = (0, 0);
            // A window has none to give.
            if !environment.is_empty() {
                w.environment = environment.to_vec();
            }
        });
    }
    /// Somebody does not want one now.
    pub(super) fn stop(&self, repo: &str) {
        self.with(repo, |w| w.failed = TRIES);
    }

    /// Whether somebody edits again, as far as a window has seen.
    pub(super) fn moved(&self, repo: &str, tree: &str) -> bool {
        self.with(repo, |w| w.tree != tree)
    }
    /// Notes the working tree. Whether somebody has to begin to wait for it.
    pub(super) fn looked(&self, repo: &str, tree: &str) -> bool {
        self.with(repo, |w| {
            w.saw(tree) && !w.stopped() && !std::mem::replace(&mut w.waits, true)
        })
    }
    /// Waits until the tree was the same for this long, whoever looks meanwhile.
    pub(super) async fn still(&self, repo: &str, time: Duration) {
        loop {
            let since = self.with(repo, |w| *w.since.get_or_insert_with(Instant::now));
            if since.elapsed() >= time {
                return;
            }
            tokio::time::sleep_until(since + time).await;
        }
    }

    /// What somebody detached is not built again by itself, also after a restart,
    /// until somebody asks for it. An older index of it can still be there.
    fn detached(directory: &Path) -> Projects {
        let file = std::fs::read(directory.join(DETACHED));
        let read = |bytes: Vec<u8>| serde_json::from_slice(&bytes).ok();
        file.ok().and_then(read).unwrap_or_default()
    }
    pub(crate) fn detach(
        &self,
        directory: &Path,
        repo: &str,
        language: Option<&str>,
        project: Option<&str>,
    ) {
        let left = crate::scip::built(directory, repo).into_iter();
        let these = left.filter(|(l, p)| {
            language.is_none_or(|language| language == l)
                && project.is_none_or(|project| project == p)
        });
        self.change(directory, repo, |all| all.extend(these));
    }
    /// Somebody asked for these.
    pub(super) fn allow(&self, directory: &Path, builds: &[build::Build]) {
        let Some(first) = builds.first() else {
            return;
        };
        self.change(directory, &first.repo, |all| {
            for b in builds {
                all.remove(&(b.language.to_owned(), b.project.clone()));
            }
        });
    }
    fn change(
        &self,
        directory: &Path,
        repo: &str,
        change: impl FnOnce(&mut HashSet<(String, String)>),
    ) {
        let _writes = self.file.lock().unwrap_or_else(|e| e.into_inner());
        let mut all = Self::detached(directory);
        let own = all.entry(repo.to_owned()).or_default();
        let before = own.clone();
        change(own);
        if *own == before {
            return;
        }
        all.retain(|_, projects| !projects.is_empty());
        let write = || -> std::io::Result<()> {
            let mut file = tempfile::NamedTempFile::new_in(directory)?;
            serde_json::to_writer(&mut file, &all)?;
            file.persist(directory.join(DETACHED))?;
            Ok(())
        };
        if let Err(e) = write() {
            eprintln!("Cannot remember which indexes were detached: {e}");
        }
    }
}

const DETACHED: &str = "detached-indexes.json";

impl crate::Api {
    /// A window looked at the working tree of this repository.
    pub(crate) fn looked(&self, repo: &str, tree: &str) {
        let still = self.settings().number("index.rebuild_seconds") as u64;
        if still > 0 && self.watches.looked(repo, tree) {
            let (api, repo) = (self.clone(), repo.to_owned());
            tokio::spawn(async move {
                loop {
                    let Some(tree) = api.keep(&repo, Duration::from_secs(still)).await else {
                        // Whatever it was, the wait is a whole one again.
                        api.watches.with(&repo, |w| w.since = Some(Instant::now()));
                        continue;
                    };
                    let ends = api.watches.with(&repo, |w| {
                        // A window can have looked since.
                        w.waits = w.tree != tree && !w.stopped();
                        !w.waits
                    });
                    if ends {
                        return;
                    }
                }
            });
        }
    }

    /// Waits until the tree was still, and builds. None to begin again, or else
    /// the tree that needs nothing more.
    pub(super) async fn keep(&self, repo: &str, still: Duration) -> Option<String> {
        self.watches.still(repo, still).await;
        if self.settings().number("index.rebuild_seconds") == 0 || !self.viewer.shows(repo) {
            // The next window that looks begins anew.
            return self.watches.with(repo, |w| {
                w.tree.clear();
                Some(String::new())
            });
        }
        let now = {
            let (api, repo) = (self.clone(), repo.to_owned());
            move || {
                let (api, repo) = (api.clone(), repo.clone());
                tokio::task::spawn_blocking(move || {
                    let reader = api.code.reader(&repo).ok()?;
                    let snapshot = reader.unsaved().snapshot("WORKTREE").ok()?;
                    Some(snapshot.tree().to_owned())
                })
            }
        };
        // It can fail while files come and go. Then look again.
        let tree = now().await.ok().flatten()?;
        let (moved, stopped, environment) = self.watches.with(repo, |w| {
            let moved = w.saw(&tree);
            // No build ran since the last one, so somebody else edited.
            if !moved && w.after != tree && !w.stopped() {
                w.changed = 0;
            }
            (moved, w.stopped(), w.environment.clone())
        });
        if stopped {
            return Some(tree);
        }
        if moved {
            return None;
        }
        let settings = self.settings();
        let data = self.directory.clone();
        let mut detached = Watches::detached(&data);
        let detached = detached.remove(repo).unwrap_or_default();
        let wanted = crate::scip::built(&data, repo).into_iter();
        let wanted = wanted.filter(|key| !detached.contains(key));
        let wanted = wanted.filter_map(|(language, project)| {
            let recipe = recipe(&language)?;
            // Not one whose indexer somebody removed.
            installed(recipe, &data, &settings.value(&recipe.setting()))?;
            Some((recipe.language, project))
        });
        let request = Request {
            scope: repo.to_owned(),
            named: None,
            project: None,
            environment,
            again: Some(Again {
                only: wanted.collect(),
                tree: tree.clone(),
            }),
            settings,
        };
        // It fails while somebody else's build runs here.
        let (.., ended) = self.build(request).await.ok()?;
        let ended = ended.await.ok()?;
        let is = |state| ended.iter().any(|b| b.state == state);
        let changed = ended.iter().filter_map(|b| b.error.as_deref());
        let changed = changed
            .into_iter()
            .any(|e| e.starts_with(crate::scip::CHANGED));
        let ran = ended.iter().any(|b| b.state != "cancelled");
        // By somebody at work or by the build.
        let after = now().await.ok().flatten().unwrap_or_default();
        let changed = changed || (ran && after != tree);
        self.watches.with(repo, |w| {
            w.saw(&after);
            if ran {
                w.after.clone_from(&after);
            }
            if is("failed") && !changed {
                w.failed += 1;
            } else if changed {
                w.changed += 1;
            } else if is("attached") {
                (w.failed, w.changed) = (0, 0);
            }
            // One that failed waits for the next edit.
            let more = changed || is("cancelled");
            (!more || w.stopped()).then_some(after)
        })
    }
}
