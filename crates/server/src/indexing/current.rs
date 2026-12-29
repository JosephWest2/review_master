//! Builds indexes again after their code changed, if a setting says so. Only
//! what somebody has built once in a repository that a window shows, once its
//! code has been still for a while.
use super::*;
use std::sync::Mutex;
use tokio::time::Instant;

/// So many builds in a row that failed are the last until somebody asks. So many
/// during which files changed are the last until the next edit: the build can be
/// what writes them.
const TRIES: u8 = 3;

#[derive(Default)]
struct Watch {
    /// The working tree when somebody last looked, and since when.
    tree: String,
    since: Option<Instant>,
    /// Somebody waits for it to be still, for this long.
    waits: bool,
    time: Duration,
    /// Builds in a row that failed since somebody last asked for one.
    failed: u8,
    /// Builds in a row during which files changed, and the tree after the last one.
    /// Any other tree is somebody's edit.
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
    fn gave_up(&self) -> bool {
        self.changed >= TRIES && self.tree == self.after
    }
    fn stopped(&self) -> bool {
        self.failed >= TRIES || self.gave_up()
    }
}

/// What to build although nobody asks now, and the working tree that was still.
pub(super) struct Again {
    pub only: HashSet<Key>,
    pub tree: String,
}

/// What follows from a look at the tree after a wait.
#[derive(Debug, PartialEq)]
pub(super) enum Next {
    Wait,
    Build,
    Nothing,
}

/// How the builds of one round ended.
#[derive(Default)]
pub(super) struct Round {
    pub attached: bool,
    pub failed: bool,
    pub cancelled: bool,
    /// Files changed during one of them.
    pub changed: bool,
}

/// Languages and projects by repository.
type Projects = HashMap<String, HashSet<(String, String)>>;

#[derive(Default)]
pub(crate) struct Watches {
    all: Mutex<HashMap<String, Watch>>,
    /// The time to wait is another one.
    time: tokio::sync::Notify,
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
    /// Notes the working tree that a window sees, and the time to wait. Whether
    /// somebody has to begin to.
    pub(super) fn looked(&self, repo: &str, tree: &str, time: Duration) -> bool {
        self.with(repo, |w| {
            if std::mem::replace(&mut w.time, time) != time {
                self.time.notify_waiters();
            }
            !time.is_zero() && w.saw(tree) && !w.stopped() && !std::mem::replace(&mut w.waits, true)
        })
    }
    /// Waits until the tree was the same for long enough, whoever looks meanwhile.
    pub(super) async fn still(&self, repo: &str) {
        loop {
            let other = self.time.notified();
            tokio::pin!(other);
            other.as_mut().enable();
            let end = self.with(repo, |w| *w.since.get_or_insert_with(Instant::now) + w.time);
            tokio::select! {
                biased;
                () = tokio::time::sleep_until(end) => {
                    if self.with(repo, |w| w.since.is_none_or(|s| s + w.time <= Instant::now())) {
                        return;
                    }
                }
                () = other => {}
            }
        }
    }
    /// The tree as it is after the wait. A window can report the files that a build
    /// wrote after its end, so only this look decides what an edit is.
    pub(super) fn next(&self, repo: &str, tree: &str) -> Next {
        self.with(repo, |w| {
            let moved = w.saw(tree);
            if w.after.is_empty() {
                // Nobody could read it after the last build.
                w.after = tree.into();
            }
            if w.stopped() {
                return Next::Nothing;
            }
            if moved {
                return Next::Wait;
            }
            if w.after != tree {
                w.changed = 0;
            }
            Next::Build
        })
    }
    /// The tree before and after a round of builds. Whether to wait for another.
    pub(super) fn ended(&self, repo: &str, [before, after]: [&str; 2], round: Round) -> bool {
        let ran = round.attached || round.failed;
        self.with(repo, |w| {
            w.saw(after);
            if ran {
                w.after = after.into();
            }
            // By somebody at work or by the build.
            let changed = round.changed || ran && before != after;
            if changed {
                w.changed = w.changed.saturating_add(1);
            } else if round.failed {
                w.failed = w.failed.saturating_add(1);
            } else if round.attached {
                (w.failed, w.changed) = (0, 0);
            }
            // One that failed waits for the next edit.
            (changed || round.cancelled) && !w.stopped()
        })
    }
    /// Begins a whole wait.
    pub(super) fn again(&self, repo: &str) {
        self.with(repo, |w| w.since = Some(Instant::now()));
    }
    /// Whether the wait is over with this tree. A window can have seen another one
    /// since.
    pub(super) fn over(&self, repo: &str, tree: &str) -> bool {
        self.with(repo, |w| {
            w.waits = w.tree != tree && !w.stopped();
            !w.waits
        })
    }

    pub(super) fn gave_up(&self, repo: &str) -> bool {
        self.with(repo, |w| w.gave_up())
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
    pub(super) fn allow<'a>(
        &self,
        directory: &Path,
        builds: impl Iterator<Item = &'a build::Build>,
    ) {
        let mut builds = builds.peekable();
        let Some(first) = builds.peek().copied() else {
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

pub(crate) const GAVE_UP: &str = "Files changed during each of the last three builds, so it is not built again by itself before the next edit. The build itself may write them. Rebuild builds it now.";
const DETACHED: &str = "detached-indexes.json";

impl crate::Api {
    fn rebuilds(&self, repo: &str) -> bool {
        self.settings().number("index.rebuild_seconds") > 0 && self.viewer.shows(repo)
    }
    /// Whether it builds nothing more before the next edit. Somebody who edited
    /// during the last build, and not since, is told: it looks as if the build
    /// had written the files.
    pub(crate) fn gave_up(&self, repo: &str) -> bool {
        self.settings().number("index.rebuild_seconds") > 0 && self.watches.gave_up(repo)
    }
    /// Whether a build that nobody asked for may still begin when its turn comes.
    /// That can be long after the wait.
    pub(super) fn wanted(&self, build: &build::Build, again: &Again) -> bool {
        self.rebuilds(&build.repo)
            && !self.watches.moved(&build.repo, &again.tree)
            && !self.builds.detached(&build.repo, &build.key())
    }

    /// A window looked at the working tree of this repository.
    pub(crate) fn looked(&self, repo: &str, tree: &str) {
        let time = self.settings().number("index.rebuild_seconds") as u64;
        if self.watches.looked(repo, tree, Duration::from_secs(time)) {
            let (api, repo) = (self.clone(), repo.to_owned());
            tokio::spawn(async move {
                loop {
                    match api.keep(&repo).await {
                        None => api.watches.again(&repo),
                        Some(tree) if api.watches.over(&repo, &tree) => return,
                        Some(_) => {}
                    }
                }
            });
        }
    }

    /// Waits until the tree was still, and builds. None to begin again, or else
    /// the tree that needs nothing more.
    pub(super) async fn keep(&self, repo: &str) -> Option<String> {
        self.watches.still(repo).await;
        if !self.rebuilds(repo) {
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
        match self.watches.next(repo, &tree) {
            Next::Wait => return None,
            Next::Nothing => return Some(tree),
            Next::Build => {}
        }
        let environment = self.watches.with(repo, |w| w.environment.clone());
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
        let mut errors = ended.iter().filter_map(|b| b.error.as_deref());
        let round = Round {
            attached: is("attached"),
            failed: ended.iter().any(|b| b.state == "failed" && !b.unfinished()),
            cancelled: is("cancelled"),
            changed: errors.any(|e| e.starts_with(crate::scip::CHANGED)),
        };
        let after = now().await.ok().flatten().unwrap_or_default();
        if self.watches.ended(repo, [&tree, &after], round) {
            return None;
        }
        if self.gave_up(repo) {
            self.viewer.index_changed(repo);
        }
        Some(after)
    }
}
