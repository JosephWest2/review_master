//! Offers an index once per project, builds it after a yes, and builds it again
//! after its code changed. Only in a repository that a window shows, once its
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
    /// The projects whose last build failed.
    failed: HashMap<Key, Failure>,
    /// The projects whose index is old and was built with what nobody gives now.
    held: HashSet<Key>,
    /// Somebody cancelled a build and has not asked for another.
    cancelled: bool,
    /// Builds in a row during which files changed, and the tree after the last one.
    /// Any other tree is somebody's edit.
    changed: u8,
    after: String,
    /// What the last build that somebody asked for got from its caller.
    environment: Vec<(String, String)>,
    /// The checkout whose settings hold here. Worktrees share those of the main one.
    owner: String,
    /// What the setting said when a window last looked.
    wish: String,
    /// The working tree that was last looked at for an offer.
    considered: String,
    /// When it was last [`Watches::due`].
    checked: Option<Instant>,
    /// Windows show the offer, and when one last did.
    offers: bool,
    offered: Option<Instant>,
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
        self.cancelled || self.gave_up()
    }
}

/// After this many tries, source that does not compile gets another one only so
/// long after the last. The person may be at work on it for hours.
const PAUSE: Duration = Duration::from_secs(600);

/// The code that a build failed for, what its packages lacked, and how many failed
/// in a row that nobody had asked for.
#[derive(Clone, Default)]
pub(super) struct Failure {
    /// When it was, if the source did not compile.
    unfinished: Option<Instant>,
    code: String,
    lacks: Option<String>,
    tries: u8,
}

/// What to build although nobody asks now, and the working tree that was still.
pub(super) struct Again {
    /// Built before, here or in the main checkout.
    pub built: HashSet<Key>,
    /// How many others may follow.
    pub more: usize,
    /// Somebody detached these.
    pub detached: HashSet<Key>,
    pub failed: HashMap<Key, Failure>,
    /// Somebody removed the indexers of these languages.
    pub without: HashSet<&'static str>,
    pub tree: String,
}

impl Again {
    pub fn skips(&self, key: &Key) -> bool {
        self.detached.contains(key) || self.without.contains(key.0)
    }
    /// Whether this would fail as it did before. An edit can help three times, and
    /// so can installing packages. Source that did not compile can later.
    pub fn vain(&self, build: &build::Build) -> bool {
        self.failed.get(&build.key()).is_some_and(|f| {
            let rests = f.unfinished.is_none_or(|at| at.elapsed() < PAUSE);
            let often = f.tries >= TRIES && rests;
            f.lacks == build.lacks && (often || f.code == build.code)
        })
    }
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
    /// Held while one of the files of [`Watches::read`] is written.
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
            w.failed.clear();
            w.held.clear();
            (w.cancelled, w.changed) = (false, 0);
            // A window has none to give.
            if !environment.is_empty() {
                w.environment = environment.to_vec();
            }
        });
    }
    /// Somebody does not want one now.
    pub(super) fn stop(&self, repo: &str) {
        self.with(repo, |w| w.cancelled = true);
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
    /// Whether it is time to look for what changes no file that Git sees, such as
    /// installed packages. Then somebody has to begin.
    pub(super) fn due(&self, repo: &str, time: Duration) -> bool {
        const EVERY: Duration = Duration::from_secs(60);
        self.with(repo, |w| {
            let long = |at: Option<Instant>| at.is_none_or(|at| at.elapsed() >= EVERY);
            let due = !time.is_zero() && !w.waits && !w.stopped();
            let due = due && w.since.is_some() && long(w.since) && long(w.checked);
            if due {
                w.waits = true;
                w.checked = Some(Instant::now());
            }
            due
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
            } else if round.attached && !round.failed {
                w.changed = 0;
            }
            // One that failed waits for the next edit.
            (changed || round.cancelled) && !w.stopped()
        })
    }
    /// As if the pause after source that did not compile was over.
    #[cfg(test)]
    pub(super) fn rested(&self, repo: &str) {
        self.with(repo, |w| {
            for f in w.failed.values_mut() {
                f.unfinished = f.unfinished.map(|at| at - PAUSE);
            }
        });
    }
    /// The test waits itself, so a look starts nothing.
    #[cfg(test)]
    pub(super) fn waiting(&self, repo: &str) {
        self.with(repo, |w| w.waits = true);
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

    /// Notes whose settings hold here. When another repository has taken the place of
    /// this one, nothing that was known of the old one counts.
    fn belongs(&self, repo: &str, owner: &str) {
        self.with(repo, |w| {
            if w.owner != owner && !w.owner.is_empty() {
                *w = Watch {
                    waits: w.waits,
                    time: w.time,
                    ..Watch::default()
                };
            }
            w.owner = owner.into();
        });
    }
    /// What the last caller gave, in this run.
    pub(super) fn environment(&self, repo: &str) -> Vec<(String, String)> {
        self.with(repo, |w| w.environment.clone())
    }
    pub(super) fn hold(&self, repo: &str, key: Key) {
        self.with(repo, |w| w.held.insert(key));
    }
    /// Whether the project of this entry waits for a build from a shell.
    pub(crate) fn held(&self, repo: &str, entry: &Value) -> bool {
        self.with(repo, |w| {
            let mut held = w.held.iter();
            held.any(|(l, p)| entry["language"] == *l && entry["project"] == **p)
        })
    }
    /// Notes what the setting says. Another answer than before counts like an edit.
    fn wishes(&self, repo: &str, wish: &str) {
        self.with(repo, |w| {
            if w.wish != wish {
                w.wish = wish.into();
                w.tree.clear();
                w.failed.clear();
                w.cancelled = false;
            }
        });
    }
    /// Whether nobody has looked at this tree for an offer yet.
    fn considers(&self, repo: &str, tree: &str) -> bool {
        self.with(repo, |w| {
            !w.offers && std::mem::replace(&mut w.considered, tree.into()) != tree
        })
    }
    /// Whether a window shows the offer. It ends a while after the last window
    /// closed, so that a reload keeps it.
    fn offers(&self, repo: &str) -> bool {
        self.with(repo, |w| {
            let last = w.offered.replace(Instant::now());
            w.offers &= last.is_none_or(|last| last.elapsed() < Duration::from_secs(60));
            w.offers
        })
    }

    /// Remembers which builds failed, for as long as they do. Gives those that a window
    /// has to tell of: what nobody asked for only once, and source that does not
    /// compile only when it did not for several builds.
    pub(super) fn failures(
        &self,
        directory: &Path,
        repo: &str,
        ended: &[build::Build],
    ) -> HashSet<Key> {
        let mut early = HashSet::new();
        let of = |state| {
            ended
                .iter()
                .filter(move |b| b.state == state && !b.edited())
        };
        let name = |b: &build::Build| (b.language.to_owned(), b.project.clone());
        self.with(repo, |w| {
            for b in of("attached") {
                w.failed.remove(&b.key());
            }
            for b in of("failed") {
                let f = w.failed.entry(b.key()).or_default();
                let same = f.lacks == b.lacks;
                *f = Failure {
                    code: b.code.clone(),
                    lacks: b.lacks.clone(),
                    tries: if same { f.tries } else { 0 }.saturating_add(u8::from(b.unasked)),
                    unfinished: b.unfinished().then(Instant::now),
                };
                if b.unfinished() && f.tries < TRIES {
                    early.insert(b.key());
                }
            }
        });
        let mut news = HashSet::new();
        self.change(directory, FAILED, repo, |all| {
            for b in of("attached") {
                all.remove(&name(b));
            }
            for b in of("failed").filter(|b| !early.contains(&b.key())) {
                if all.insert(name(b)) || !b.unasked {
                    news.insert(b.key());
                }
            }
        });
        news
    }

    /// What one of the files says. It holds also after a restart.
    fn read(directory: &Path, name: &str) -> Projects {
        let file = std::fs::read(directory.join(name));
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
        self.change(directory, DETACHED, repo, |all| all.extend(these));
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
        self.change(directory, DETACHED, &first.repo, |all| {
            for b in builds {
                all.remove(&(b.language.to_owned(), b.project.clone()));
            }
        });
    }
    /// Whether somebody detached the project of this entry.
    pub(super) fn detached(&self, directory: &Path, repo: &str, entry: &Value) -> bool {
        let all = Self::read(directory, DETACHED);
        let mut own = all.get(repo).into_iter().flatten();
        own.any(|(language, project)| {
            entry["language"] == **language && entry["project"] == **project
        })
    }
    fn change(
        &self,
        directory: &Path,
        name: &str,
        repo: &str,
        change: impl FnOnce(&mut HashSet<(String, String)>),
    ) {
        let _writes = self.file.lock().unwrap_or_else(|e| e.into_inner());
        let mut all = Self::read(directory, name);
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
            file.persist(directory.join(name))?;
            Ok(())
        };
        if let Err(e) = write() {
            eprintln!("Cannot save {name}: {e}");
        }
    }
}

pub(crate) const GAVE_UP: &str = "Files changed during each of the last three builds, so it is not built again by itself before the next edit. The build itself may write them. Rebuild builds it now.";
pub(crate) const HELD: &str = "This index was built with the settings of a shell, which Review Master no longer has. So it is not built again by itself. Run rvw index build in the shell that you build this project in.";
/// What somebody detached. It is not built again by itself until somebody asks for
/// it. An older index of it can still be there.
const DETACHED: &str = "detached-indexes.json";
/// What could not be built, and somebody was told.
const FAILED: &str = "failed-indexes.json";
/// What an index was offered for.
const OFFERED: &str = "offered-indexes.json";
/// Whether to build without being asked: offer, always or never.
pub(crate) const BUILD: &str = "index.build";

/// The checkout whose settings hold for this one.
fn owner(reader: &rvw_git::Reader) -> Option<String> {
    reader
        .settings_scope()
        .ok()?
        .into_os_string()
        .into_string()
        .ok()
}

impl crate::Api {
    /// What the person wants for the repository with these settings, and which
    /// layer says so.
    fn wish(&self, owner: &str) -> (String, &'static str) {
        let (value, layer) = self.settings().resolve(owner, BUILD);
        (value.as_str().unwrap_or_default().to_owned(), layer)
    }
    fn rebuilds(&self, repo: &str) -> bool {
        let owner = self.watches.with(repo, |w| w.owner.clone());
        self.settings().number("index.rebuild_seconds") > 0
            && self.viewer.shows(repo)
            && self.wish(&owner).0 != "never"
    }

    /// Whether what was built here is kept up to date by itself, and whether the
    /// rest is built as well.
    pub(crate) fn keeps(&self, reader: &rvw_git::Reader, repo: &str) -> [bool; 2] {
        let on = self.settings().number("index.rebuild_seconds") > 0;
        let Some(owner) = owner(reader).filter(|_| on) else {
            return [false; 2];
        };
        match &*self.wish(&owner).0 {
            "always" => [true; 2],
            "never" => [false; 2],
            _ => [!self.built(repo, &owner).is_empty(), false],
        }
    }
    /// Whether the person does not want an index here.
    pub(crate) fn declined(&self, reader: &rvw_git::Reader) -> bool {
        owner(reader).is_some_and(|owner| self.wish(&owner).0 == "never")
    }
    /// What was built here once, or in the main checkout of this worktree. Not for
    /// another repository that was at this path.
    pub(super) fn built(&self, repo: &str, owner: &str) -> Vec<crate::scip::Built> {
        let mut all = crate::scip::builds(&self.directory, repo);
        if owner != repo {
            all.extend(crate::scip::builds(&self.directory, owner));
        }
        all.retain(|b| b.owner.is_empty() || b.owner == owner);
        all
    }
    /// The checkout whose settings hold for this one now.
    pub(super) async fn settings_owner(&self, repo: &str) -> Option<String> {
        let (api, repo) = (self.clone(), repo.to_owned());
        let found = tokio::task::spawn_blocking(move || {
            let owner = owner(&api.code.reader(&repo).ok()?)?;
            api.watches.belongs(&repo, &owner);
            Some(owner)
        });
        found.await.ok().flatten()
    }
    /// Whether the repository of this request is still the one at its path.
    pub(super) async fn owned(&self, request: &Request) -> bool {
        self.settings_owner(&request.scope).await.as_ref() == Some(&request.owner)
    }

    /// Whether a window shows the offer of an index.
    pub(crate) fn offers(&self, repo: &str) -> bool {
        let owner = self.watches.with(repo, |w| w.owner.clone());
        self.watches.offers(repo)
            && self.settings().number("index.rebuild_seconds") > 0
            && self.wish(&owner).0 == "offer"
    }
    /// Offers an index if nobody has here, there is none, and this machine can
    /// build one. Remembers that at once, because an offer comes only once.
    fn offer(&self, repo: &str, owner: &str, reader: &rvw_git::Reader, code: &rvw_git::Snapshot) {
        let data = &self.directory;
        let known = |name| Watches::read(data, name).contains_key(owner);
        // One that somebody attached by hand.
        let has = |repo| crate::scip::size(data, repo).0 > crate::scip::builds(data, repo).len();
        if known(OFFERED)
            || known(DETACHED)
            || has(repo)
            || has(owner)
            || !self.built(repo, owner).is_empty()
            || !reader.is_worktree_root().unwrap_or(false)
        {
            return;
        }
        let indexers = self.indexers();
        let path = std::env::var_os("PATH").unwrap_or_default();
        let can = |p: &Project| {
            let mut own = indexers
                .iter()
                .filter(|i| i["language"] == p.recipe.language);
            own.any(|i| i["available"] == true)
                && (p.recipe.needs.iter()).all(|n| build::find(n.program, n.homes, &path).is_some())
                && !(p.recipe.language == "java" && java::lacks_jdk(|name| std::env::var_os(name)))
        };
        let found = projects(code, None).into_iter().filter(can);
        let found: HashSet<_> = found
            .map(|p| (p.recipe.language.to_owned(), p.directory))
            .collect();
        if !found.is_empty() {
            self.watches
                .change(data, OFFERED, owner, |all| all.extend(found));
            self.watches.with(repo, |w| {
                (w.offers, w.offered) = (true, None);
            });
        }
    }
    /// Somebody asked for a build here, so there is nothing to offer. If it was for
    /// the `whole` repository, it is a yes to building without being asked. After
    /// a no, only the person can say that, in a `window`.
    pub(crate) async fn agreed(&self, repo: &str, by: String, whole: bool, window: bool) {
        let (api, scope) = (self.clone(), repo.to_owned());
        let found = tokio::task::spawn_blocking(move || {
            let reader = api.code.reader(&scope).ok()?;
            let owner = owner(&reader)?;
            let root = (".".to_owned(), ".".to_owned());
            api.watches.belongs(&scope, &owner);
            api.watches.with(&scope, |w| w.offers = false);
            api.watches.change(&api.directory, OFFERED, &owner, |all| {
                if all.is_empty() {
                    all.insert(root);
                }
            });
            Some((reader, owner))
        });
        let Some((reader, owner)) = found.await.ok().flatten() else {
            return;
        };
        let (wish, layer) = self.wish(&owner);
        let no = wish == "never" && layer == "repository_override";
        if !whole || wish != "offer" && !(no && window) {
            return;
        }
        // It begins now, so the answer is no reason for another build.
        self.watches.with(repo, |w| w.wish = "always".into());
        let change = json!({"changes":[{"key":BUILD,"value":"always"}]});
        let action = crate::operations::Action::Change;
        let saved = self.settings.execute(action, by, Some(reader), change);
        if let Err(e) = saved.await {
            eprintln!("Cannot save that an index is wanted: {e}");
        }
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

    /// A window shows other code than before. Unless it follows the working tree, it
    /// does not look at that by itself.
    pub(crate) fn shown(&self, repo: String, revision: rvw_core::Revision) {
        let api = self.clone();
        let runtime = tokio::runtime::Handle::current();
        tokio::task::spawn_blocking(move || {
            let _runtime = runtime.enter();
            let reader = api.code.reader(&repo).ok()?;
            if api.settings().number("index.rebuild_seconds") == 0 || api.declined(&reader) {
                return None;
            }
            let now = reader.clone().unsaved().snapshot("WORKTREE").ok()?;
            // An index would not answer for other code.
            let shown = || {
                let (head, _) = reader.saved(&revision).ok()?;
                (head.tree() == now.tree()).then_some(head)
            };
            api.looked(&reader, &repo, now.tree(), shown);
            Some(())
        });
    }

    /// A window looked at the working tree of this repository. `code` reads it if it
    /// is what the window shows.
    pub(crate) fn looked(
        &self,
        reader: &rvw_git::Reader,
        repo: &str,
        tree: &str,
        code: impl FnOnce() -> Option<rvw_git::Snapshot>,
    ) {
        let mut time = self.settings().number("index.rebuild_seconds") as u64;
        // Another repository can have come to this path since the last look.
        let Some(owner) = owner(reader) else {
            return;
        };
        self.watches.belongs(repo, &owner);
        let (wish, _) = self.wish(&owner);
        self.watches.wishes(repo, &wish);
        if wish == "never" {
            time = 0;
            self.builds.withdraw(repo, None, None);
        }
        if time > 0
            && wish == "offer"
            && self.watches.considers(repo, tree)
            && let Some(code) = code()
        {
            self.offer(repo, &owner, reader, &code);
        }
        let time = Duration::from_secs(time);
        if self.watches.looked(repo, tree, time) || self.watches.due(repo, time) {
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
        let (environment, owner) = self
            .watches
            .with(repo, |w| (w.environment.clone(), w.owner.clone()));
        let settings = self.settings();
        let last = self.built(repo, &owner);
        let built = last.iter();
        let built = built.filter_map(|b| Some((recipe(&b.language)?.language, b.project.clone())));
        let built: HashSet<Key> = built.collect();
        let more = match &*self.wish(&owner).0 {
            "always" => settings
                .number("index.max_projects")
                .saturating_sub(built.len()),
            // The others wait for an answer to the offer.
            _ => 0,
        };
        if built.is_empty() && more == 0 {
            return Some(tree);
        }
        let mut detached = Watches::read(&self.directory, DETACHED);
        let detached = detached.remove(repo).unwrap_or_default().into_iter();
        let detached = detached.filter_map(|(l, p)| Some((recipe(&l)?.language, p)));
        let detached = detached.collect();
        let failed = self.watches.with(repo, |w| w.failed.clone());
        let languages = built.iter().map(|(language, _)| *language);
        let without = languages.filter(|l| !recipe(l).unwrap().home(&self.directory).exists());
        let without = without.collect();
        let request = Request {
            scope: repo.to_owned(),
            named: None,
            project: None,
            environment,
            last: Some(last),
            owner,
            again: Some(Again {
                built,
                more,
                detached,
                failed,
                without,
                tree: tree.clone(),
            }),
            settings,
        };
        let before = self.watches.with(repo, |w| std::mem::take(&mut w.held));
        // It fails while somebody else's build runs here.
        let request = self.build(request).await;
        if self.watches.with(repo, |w| w.held != before) {
            self.viewer.index_changed(repo);
        }
        let (.., ended) = request.ok()?;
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
