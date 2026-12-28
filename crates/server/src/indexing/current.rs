//! Builds indexes again after their code changed, if a setting says so. Only
//! what somebody has built once in a repository that a window shows, once its
//! code has been still for a while.
use super::*;
use std::sync::Mutex;

/// So many builds in a row that failed or found files changed are the last until
/// somebody asks. A build script can be what writes them.
const TRIES: u8 = 3;

#[derive(Default)]
struct Watch {
    /// The working tree when a window last looked.
    tree: String,
    /// Somebody waits for it to be still.
    waits: bool,
    /// Builds in a row that failed or found files changed since somebody last asked for one.
    failed: u8,
    /// What the last build that somebody asked for got from its caller.
    environment: Vec<(String, String)>,
}

#[derive(Default)]
pub(crate) struct Watches(Mutex<HashMap<String, Watch>>);

impl Watches {
    fn with<T>(&self, repo: &str, f: impl FnOnce(&mut Watch) -> T) -> T {
        let mut all = self.0.lock().unwrap_or_else(|e| e.into_inner());
        f(all.entry(repo.to_owned()).or_default())
    }
    /// Somebody asks for a build, so whatever stopped the others may be gone.
    pub(super) fn asked(&self, repo: &str, environment: &[(String, String)]) {
        self.with(repo, |w| {
            w.failed = 0;
            // A window has none to give.
            if !environment.is_empty() {
                w.environment = environment.to_vec();
            }
        });
    }
    /// Somebody does not want this index, or not now.
    pub(crate) fn stop(&self, repo: &str) {
        self.with(repo, |w| w.failed = TRIES);
    }
}

impl crate::Api {
    /// A window looked at the working tree of this repository.
    pub(crate) fn looked(&self, repo: &str, tree: &str) {
        let still = self.settings().number("index.rebuild_seconds") as u64;
        let begins = still > 0
            && self.watches.with(repo, |w| {
                let changed = w.tree != tree;
                w.tree = tree.into();
                changed && w.failed < TRIES && !std::mem::replace(&mut w.waits, true)
            });
        if begins {
            let (api, repo) = (self.clone(), repo.to_owned());
            tokio::spawn(async move {
                loop {
                    let Some(tree) = api.keep(&repo, Duration::from_secs(still)).await else {
                        continue;
                    };
                    let ends = api.watches.with(&repo, |w| {
                        // A window can have looked since.
                        w.waits = w.tree != tree && w.failed < TRIES;
                        !w.waits
                    });
                    if ends {
                        return;
                    }
                }
            });
        }
    }

    /// Waits, and builds if the tree was still. None to begin again, or else the
    /// tree that needs nothing more.
    pub(super) async fn keep(&self, repo: &str, still: Duration) -> Option<String> {
        tokio::time::sleep(still).await;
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
        let Ok(Some(tree)) = now().await else {
            return Some(self.watches.with(repo, |w| w.tree.clone()));
        };
        let (moved, stopped, environment) = self.watches.with(repo, |w| {
            let moved = std::mem::replace(&mut w.tree, tree.clone()) != tree;
            (moved, w.failed >= TRIES, w.environment.clone())
        });
        if stopped {
            return Some(tree);
        }
        if moved {
            return None;
        }
        let settings = self.settings();
        let data = self.directory.clone();
        let wanted = crate::scip::built(&data, repo).into_iter();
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
            again: Some(wanted.collect()),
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
        // By somebody at work or by the build.
        let after = now().await.ok().flatten().unwrap_or_default();
        let changed = changed || (!ended.is_empty() && after != tree);
        self.watches.with(repo, |w| {
            w.tree.clone_from(&after);
            if changed || is("failed") {
                w.failed = w.failed.saturating_add(1);
            } else if is("attached") {
                w.failed = 0;
            }
            // One that failed waits for the next edit.
            let more = changed || is("cancelled");
            (!more || w.failed >= TRIES).then_some(after)
        })
    }
}
