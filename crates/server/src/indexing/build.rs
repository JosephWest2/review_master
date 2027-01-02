//! One index build at a time, in the daemon's background. The indexer runs
//! in its own session so that cancelling, a bound or stopping the daemon ends
//! the processes still in that session.
use super::{Cause, Format, Recipe, copy, csharp, install::Transfer, java};
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    collections::{HashSet, VecDeque},
    path::{Path, PathBuf},
    process::Stdio,
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime},
};
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    sync::{Notify, watch},
};

#[derive(Clone, Serialize)]
pub(crate) struct Build {
    pub id: u64,
    pub repo: String,
    pub language: &'static str,
    /// Its directory in the repository, "." for the root.
    pub project: String,
    pub indexer: &'static str,
    pub version: String,
    /// installing, running, attaching, attached, failed or cancelled.
    pub state: &'static str,
    pub progress: String,
    pub seconds: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub missing: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub supply: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attached: Option<Value>,
    #[serde(rename = "settings", serialize_with = "settings")]
    pub(super) resolution: super::Resolution,
    #[serde(skip)]
    started: Option<Instant>,
    /// What it was built from. See [`super::code`].
    #[serde(skip)]
    pub code: String,
    /// What an index would lack, as known when this was chosen.
    #[serde(skip)]
    pub lacks: Option<String>,
    /// The index that answered this request without a build.
    #[serde(skip)]
    pub(super) reuses: Option<u64>,
    /// It has a place within index.max_projects.
    #[serde(skip)]
    pub counted: bool,
    /// Nobody named it, and an index of a project around it would cover it.
    #[serde(skip)]
    pub automatic: bool,
    /// The attempt before this one lacked something too.
    #[serde(skip)]
    again: bool,
    /// Nobody asked for it now. See [`super::current`].
    #[serde(skip)]
    pub unasked: bool,
    /// The caller's values for the names in ENVIRONMENT, for this project.
    #[serde(skip)]
    pub environment: Vec<(String, String)>,
    /// Those that its index keeps for later builds.
    #[serde(skip)]
    pub given: Vec<(String, String)>,
    /// What was there for the last build and is gone, in a sentence for each.
    #[serde(skip)]
    pub without: Vec<String>,
}

fn settings<S: serde::Serializer>(r: &super::Resolution, serializer: S) -> Result<S::Ok, S::Error> {
    r.settings.serialize(serializer)
}

impl Build {
    pub(crate) fn new(repo: String, recipe: &'static Recipe, version: String) -> Self {
        Self {
            id: 0,
            repo,
            language: recipe.language,
            project: ".".into(),
            indexer: recipe.indexer,
            version,
            state: "installing",
            progress: String::new(),
            seconds: 0,
            error: None,
            missing: None,
            supply: None,
            warnings: vec![],
            attached: None,
            resolution: Default::default(),
            started: Some(Instant::now()),
            code: String::new(),
            lacks: None,
            reuses: None,
            counted: false,
            automatic: false,
            again: false,
            unasked: false,
            environment: vec![],
            given: vec![],
            without: vec![],
        }
    }
    pub(super) fn key(&self) -> super::Key {
        (self.language, self.project.clone())
    }
    /// Java needs source that compiles, which an edit half done is not. Another
    /// edit ends that, so of a build that nobody asked for it is no failure at once.
    pub(super) fn unfinished(&self) -> bool {
        self.unasked && self.missing.as_deref() == Some(java::COMPILES.missing)
    }
    fn same(&self, other: &Self) -> bool {
        self.repo == other.repo && self.language == other.language && self.project == other.project
    }
    pub(crate) fn finished(&self) -> bool {
        matches!(self.state, "reused" | "attached" | "failed" | "cancelled")
    }
    /// It failed because files changed during it.
    pub(super) fn edited(&self) -> bool {
        let mut error = self.error.iter();
        self.state == "failed" && error.any(|e| e.starts_with(crate::scip::CHANGED))
    }
    pub(crate) fn fail(&mut self, error: impl Into<String>) {
        self.state = "failed";
        self.error = Some(error.into());
    }
    fn lack(&mut self, missing: &str, supply: &str) {
        self.fail(format!("Missing {missing}. {supply}"));
        self.missing = Some(missing.into());
        self.supply = Some(supply.into());
    }
}

/// Say once what several builds lacked, with the first of them.
pub(crate) fn once(builds: &mut [Build]) {
    for i in 0..builds.len() {
        let (first, rest) = builds[i..].split_first_mut().unwrap();
        let (Some(missing), Some(supply)) = (&first.missing, &first.supply) else {
            continue;
        };
        let mut others = vec![];
        for b in rest {
            if b.repo == first.repo && b.missing == first.missing && b.supply == first.supply {
                let said = b.error.take().unwrap_or_default();
                let own = said.strip_prefix(&format!("Missing {missing}. {supply}"));
                let own = own.unwrap_or_default();
                b.error = Some(format!(
                    "Missing {missing}, as for {}.{own}",
                    super::place(&first.project)
                ));
                b.supply = None;
                others.push(super::place(&b.project).to_owned());
            }
        }
        if !others.is_empty() {
            let known = format!("Missing {missing}. {supply}");
            let named = format!("{known} The same stopped {}.", others.join(", "));
            first.error = first.error.take().map(|e| e.replacen(&known, &named, 1));
        }
    }
}

#[derive(Default)]
struct State {
    next: u64,
    stopping: bool,
    downloads: Vec<std::sync::Weak<Transfer>>,
    /// Failed or cancelled attempts. Successful builds live in the attachment.
    builds: Vec<Build>,
    // Last build outcomes for the window. Only Api::reused knows whether the
    // working tree still has those indexes.
    reused: Vec<Build>,
    running: VecDeque<Job>,
    /// Repository, language and project of what was detached since the
    /// running request began. It does not build them again.
    detached: Vec<(String, Option<String>, Option<String>)>,
    /// How the last request of a repository ended, for its windows.
    ended: std::collections::HashMap<String, Value>,
}

type Job = (Build, Arc<Transfer>);

impl State {
    fn transfer(&mut self) -> rvw_core::Result<Arc<Transfer>> {
        if self.stopping {
            return Err(rvw_core::Error::Invalid("The daemon is stopping".into()));
        }
        let transfer = Arc::new(Transfer::default());
        self.downloads.retain(|d| d.strong_count() > 0);
        self.downloads.push(Arc::downgrade(&transfer));
        Ok(transfer)
    }

    fn detached(&self, repo: &str, (language, project): &super::Key) -> bool {
        self.detached.iter().any(|(r, l, p)| {
            r == repo
                && l.as_ref().is_none_or(|l| l == language)
                && p.as_ref().is_none_or(|p| p == project)
        })
    }

    /// What the builds of a repository wait for, if that is another one's.
    fn waits(&self, repo: &str) -> Option<String> {
        let (first, _) = self.running.front().filter(|(b, _)| b.repo != repo)?;
        Some(format!("Waiting for the index build of {}", first.repo))
    }

    fn forget(&mut self, build: &Build) {
        self.builds.retain(|b| !b.same(build));
        self.reused.retain(|b| !b.same(build));
    }

    fn reserve(&mut self, build: &mut Build) -> rvw_core::Result<Job> {
        let mut earlier = self.builds.iter().filter(|b| b.same(build));
        build.again = earlier.any(|b| b.missing.is_some());
        self.forget(build);
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default();
        self.next = (self.next + 1).max(now.as_micros() as u64);
        build.id = self.next;
        if !self.running.is_empty() {
            build.state = "queued";
            build.started = None;
            build.progress = self.waits(&build.repo).unwrap_or_default();
        }
        let job = (build.clone(), self.transfer()?);
        self.running.push_back(job.clone());
        Ok(job)
    }
}

pub(crate) struct Builds {
    state: Mutex<State>,
    pub(super) changed: watch::Sender<u64>,
    /// Tells the machine's memory, and how much of it is left.
    pub(super) memory: Mutex<fn() -> Option<[u64; 2]>>,
}

impl Default for Builds {
    fn default() -> Self {
        Self {
            state: Default::default(),
            changed: watch::channel(0).0,
            memory: Mutex::new(machine),
        }
    }
}

/// Everything a build needs, chosen before it starts.
pub(crate) struct Plan {
    pub recheck: bool,
    /// Whether the request may still build this when it cannot be reused.
    pub allowed: bool,
    pub project: String,
    /// The request names the project.
    pub named: bool,
    pub automatic: bool,
    pub recipe: &'static Recipe,
    pub release: Value,
    pub data: PathBuf,
    pub root: PathBuf,
    pub reader: rvw_git::Reader,
    pub environment: Vec<(String, String)>,
    pub given: Vec<(String, String)>,
    pub without: Vec<String>,
    /// A shell gave the environment, just now.
    pub shell: bool,
    /// The checkout whose settings hold.
    pub owner: String,
    /// Nobody asks for this build now.
    pub unasked: bool,
    /// The environment is that of a shell, so Go may download what it says.
    pub fetch: bool,
    pub memory: u64,
    pub time: Duration,
}

/// Go's settings for asking no server: for modules, for a newer Go and for
/// checksums, which it takes from their server even with GOPROXY=off.
const OFFLINE: [(&str, &str); 4] = [
    ("GOPROXY", "off"),
    ("GONOPROXY", "none"),
    ("GOTOOLCHAIN", "local"),
    ("GOSUMDB", "off"),
];

/// Where an indexer runs.
struct Place {
    directory: PathBuf,
    /// The directory without links, as it was when the build began.
    expected: PathBuf,
    repo: PathBuf,
    /// TypeScript projects below it that its index leaves out.
    separate: Vec<PathBuf>,
    /// The Python files that Git saves in it.
    files: Vec<String>,
    /// Other worktrees in the repository.
    worktrees: Vec<String>,
    /// The private copy it is in, for a build that writes beside its sources.
    copy: Option<copy::Copy>,
}

impl Place {
    /// The other worktrees that a directory is in. One can be inside another.
    fn around(&self, directory: &Path) -> Vec<String> {
        let real = |path: &Path| path.canonicalize().ok();
        let Some((directory, repo)) = real(directory).zip(real(&self.repo)) else {
            return vec![];
        };
        let all = self.worktrees.iter();
        all.filter(|w| directory.starts_with(repo.join(w)))
            .cloned()
            .collect()
    }
}

impl Builds {
    pub(super) fn transfer(&self) -> rvw_core::Result<Arc<Transfer>> {
        self.state
            .lock()
            .map_err(|_| rvw_core::Error::Panic)?
            .transfer()
    }

    pub(crate) fn stop(&self) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        state.stopping = true;
        let downloads = std::mem::take(&mut state.downloads);
        drop(state);
        for transfer in downloads.into_iter().filter_map(|d| d.upgrade()) {
            transfer.cancel();
        }
    }

    pub(crate) fn list(&self, repo: Option<&str>) -> rvw_core::Result<Vec<Build>> {
        let state = self.state.lock().map_err(|_| rvw_core::Error::Panic)?;
        Ok(state
            .builds
            .iter()
            .chain(state.running.iter().map(|(build, _)| build))
            .filter(|b| repo.is_none_or(|r| b.repo == r))
            .cloned()
            .map(|mut b| {
                if let Some(start) = b.started.filter(|_| !b.finished()) {
                    b.seconds = start.elapsed().as_secs();
                }
                b
            })
            .collect())
    }
    pub(super) fn reused(&self, repo: &str) -> rvw_core::Result<Vec<Build>> {
        let state = self.state.lock().map_err(|_| rvw_core::Error::Panic)?;
        let reused = state.reused.iter().filter(|b| b.repo == repo);
        Ok(reused.cloned().collect())
    }

    pub(super) fn retire(&self, obsolete: &[Build]) {
        if let Ok(mut state) = self.state.lock() {
            let gone = |b: &Build| obsolete.iter().any(|o| o.reuses == b.reuses);
            state.reused.retain(|b| !gone(b));
        }
    }

    /// Drops the failure of a project that the index of another one now holds.
    pub(super) fn repaired(&self, repo: &str, key: &super::Key) {
        if let Ok(mut state) = self.state.lock() {
            let gone = |b: &Build| b.state == "failed" && b.repo == repo && b.key() == *key;
            state.builds.retain(|b| !gone(b));
        }
    }

    /// Failed projects. A higher number was tried later.
    pub(super) fn failed(&self, repo: &str) -> std::collections::HashMap<super::Key, u64> {
        let builds = self.list(Some(repo)).unwrap_or_default();
        let failed = builds.iter().filter(|b| b.state == "failed");
        failed.map(|b| (b.key(), b.id)).collect()
    }

    /// Those of the failed that go first, as what they lacked may be there now.
    /// Only once, so that the others get their turn.
    pub(super) fn first(&self, repo: &str) -> std::collections::HashSet<super::Key> {
        let builds = self.list(Some(repo)).unwrap_or_default();
        let first = |b: &&Build| b.state == "failed" && b.missing.is_some() && !b.again;
        builds.iter().filter(first).map(Build::key).collect()
    }

    pub(crate) fn detach(&self, repo: &str, language: Option<&str>, project: Option<&str>) {
        if let Ok(mut state) = self.state.lock() {
            let [language, project] = [language, project].map(|v| v.map(str::to_owned));
            state.detached.push((repo.into(), language, project));
        }
    }

    /// Ends what is built although nobody asked, of what somebody detached. Whether
    /// there was any.
    pub(crate) fn withdraw(
        &self,
        repo: &str,
        language: Option<&str>,
        project: Option<&str>,
    ) -> bool {
        let Ok(state) = self.state.lock() else {
            return false;
        };
        let these = state.running.iter().filter(|(b, _)| {
            b.unasked
                && b.repo == repo
                && language.is_none_or(|l| l == b.language)
                && project.is_none_or(|p| p == b.project)
        });
        these.fold(false, |any, (_, transfer)| transfer.cancel() || any)
    }

    pub(super) fn detached(&self, repo: &str, key: &super::Key) -> bool {
        self.state
            .lock()
            .is_ok_and(|state| state.detached(repo, key))
    }

    /// Wait until no build for these repositories is running, or the deadline.
    pub(crate) async fn settle(&self, repo: Option<&str>, limit: Duration) {
        let mut changed = self.changed.subscribe();
        let _ = tokio::time::timeout(limit, async {
            while self
                .list(repo)
                .is_ok_and(|list| list.iter().any(|b| !b.finished()))
            {
                if changed.changed().await.is_err() {
                    break;
                }
            }
        })
        .await;
    }

    #[cfg(test)]
    pub(super) fn start_one(
        &self,
        mut build: Build,
    ) -> rvw_core::Result<(Build, Option<Arc<Transfer>>)> {
        let transfer = self
            .start(std::slice::from_mut(&mut build))?
            .pop()
            .map(|(_, t)| t);
        Ok((build, transfer))
    }

    // Reserve the entire batch so waiters never see a gap between projects.
    pub(super) fn start(&self, requests: &mut [Build]) -> rvw_core::Result<Vec<Job>> {
        let mut state = self.state.lock().map_err(|_| rvw_core::Error::Panic)?;
        // What somebody asks for goes before what nobody did.
        if requests.iter().any(|b| !b.finished() && !b.unasked) {
            for (_, transfer) in state.running.iter().filter(|(b, _)| b.unasked) {
                transfer.cancel();
            }
        }
        let mut jobs = vec![];
        let repo = requests.first().map(|b| b.repo.clone()).unwrap_or_default();
        // Those of other repositories take turns with these.
        let own = |(b, transfer): &&Job| b.repo == repo && !(b.unasked && transfer.cancelled());
        let existing: Vec<_> = state.running.iter().filter(own).cloned().collect();
        if existing.is_empty() {
            state.detached.retain(|(r, ..)| *r != repo);
        }
        for build in requests {
            if !build.finished() && !existing.is_empty() {
                if let Some((running, _)) = existing.iter().find(|(b, _)| b.same(build)) {
                    *build = running.clone();
                    continue;
                }
                return Err(rvw_core::Error::Invalid(format!(
                    "An index build is running for {repo}. Wait for it or cancel it."
                )));
            }
            if build.finished() {
                state.forget(build);
                if build.state == "attached" {
                    state.reused.push(build.clone());
                }
                continue;
            }
            jobs.push(state.reserve(build)?);
        }
        Ok(jobs)
    }

    /// Keeps what a window says about these. Of a build that nobody asked for it
    /// says only that it failed, if that is one of the `news`.
    pub(super) fn tell(&self, ended: &[Build], news: &std::collections::HashSet<super::Key>) {
        let count = |state| ended.iter().filter(|b| b.state == state).count();
        let quiet = |b: &&Build| b.unasked && b.state == "failed" && !news.contains(&b.key());
        let attached = count("attached");
        let failed = count("failed") - ended.iter().filter(quiet).count();
        let unasked = ended.iter().all(|b| b.unasked);
        let asked = !unasked && attached > 0;
        if let (Some(last), Ok(mut state), true) =
            (ended.last(), self.state.lock(), asked || failed > 0)
        {
            let told = json!({"id":last.id,"attached":attached,"failed":failed,"unasked":unasked});
            state.ended.insert(last.repo.clone(), told);
        }
    }

    /// Whether a build runs for this repository or waits for one of another, and
    /// how the last request ended.
    pub(crate) fn told(&self, repo: &str) -> Value {
        let Ok(state) = self.state.lock() else {
            return Value::Null;
        };
        let any = state.running.iter().any(|(b, _)| b.repo == repo);
        let waits = any && state.waits(repo).is_some();
        json!({"repo":repo,"running":any && !waits,"waits":waits,"ended":state.ended.get(repo)})
    }

    /// Waits for the builds before this one, unless it is cancelled.
    pub(super) async fn turn(&self, id: u64, cancel: &Transfer) {
        let mut changed = self.changed.subscribe();
        while !cancel.cancelled() {
            if let Ok(mut state) = self.state.lock() {
                let Some((front, _)) = state.running.front().filter(|(b, _)| b.id != id) else {
                    return;
                };
                let progress = match state.running.iter().find(|(b, _)| b.id == id) {
                    Some((b, _)) if b.repo != front.repo => state.waits(&b.repo),
                    _ => None,
                };
                // The next one before this can be of a third repository.
                for (b, _) in state.running.iter_mut().filter(|(b, _)| b.id == id) {
                    b.progress = progress.clone().unwrap_or_default();
                }
            }
            tokio::select! {
                _ = cancel.notify.notified() => return,
                changed = changed.changed() => if changed.is_err() { return },
            }
        }
    }

    /// Record how a build ended and queue what follows from it.
    pub(super) fn finish(&self, done: Build, more: Vec<Build>) -> Vec<Job> {
        let mut jobs = vec![];
        if let Ok(mut state) = self.state.lock()
            && let Some(at) = state.running.iter().position(|(b, _)| b.id == done.id)
            && let Some((_, transfer)) = state.running.remove(at)
        {
            if !transfer.cancelled() {
                jobs.extend(
                    more.into_iter()
                        .filter_map(|mut b| state.reserve(&mut b).ok()),
                );
            }
            match done.state {
                "attached" => {}
                "reused" => state.reused.push(done),
                // It made way for one that somebody asked for.
                "cancelled" if done.unasked => {}
                _ => state.builds.push(done),
            }
        }
        self.changed.send_modify(|v| *v += 1);
        jobs
    }

    fn update(&self, id: u64, change: impl FnOnce(&mut Build)) {
        let Ok(mut state) = self.state.lock() else {
            return;
        };
        if let Some((build, _)) = state.running.iter_mut().find(|(b, _)| b.id == id) {
            change(build);
            if let Some(start) = build.started {
                build.seconds = start.elapsed().as_secs();
            }
        }
        drop(state);
        self.changed.send_modify(|v| *v += 1);
    }

    /// The running build as it ends. It keeps its place until `finish`.
    fn end(&self, id: u64, change: impl FnOnce(&mut Build)) -> Option<Build> {
        let state = self.state.lock().ok()?;
        let mut build = state.running.iter().find(|(b, _)| b.id == id)?.0.clone();
        change(&mut build);
        if let Some(start) = build.started.take() {
            build.seconds = start.elapsed().as_secs();
        }
        Some(build)
    }

    /// Cancel the running build for a repository. Returns it if there was one,
    /// as attached if the cancel came too late to stop that and nothing has
    /// detached it since.
    pub(crate) fn cancel(&self, repo: &str) -> rvw_core::Result<Option<Build>> {
        let state = self.state.lock().map_err(|_| rvw_core::Error::Panic)?;
        let (mut first, mut late) = (None, None);
        for (b, transfer) in state.running.iter().filter(|(b, _)| b.repo == repo) {
            if transfer.cancel() {
                first.get_or_insert_with(|| b.clone());
            } else if !state.detached(repo, &b.key()) {
                late = Some(Build {
                    state: "attached",
                    ..b.clone()
                });
            }
        }
        Ok(first.or(late))
    }

    #[cfg(test)]
    pub(super) async fn run<F, Fut>(
        self: Arc<Self>,
        id: u64,
        cancel: Arc<Transfer>,
        plan: Plan,
        attach: F,
    ) where
        F: FnOnce(PathBuf, crate::scip::Inputs) -> Fut,
        Fut: Future<Output = Result<Value, String>>,
    {
        let done = self.attempt(id, &cancel, plan, attach).await.unwrap();
        self.finish(done, vec![]);
    }

    /// Install if needed, run the indexer, then hand its output to `attach`.
    pub(super) async fn attempt<F, Fut>(
        &self,
        id: u64,
        cancel: &Arc<Transfer>,
        plan: Plan,
        attach: F,
    ) -> Option<Build>
    where
        F: FnOnce(PathBuf, crate::scip::Inputs) -> Fut,
        Fut: Future<Output = Result<Value, String>>,
    {
        if cancel.cancelled() {
            return self.end(id, |b| b.state = "cancelled");
        }
        self.update(id, |b| {
            b.started = Some(Instant::now());
            b.state = "installing";
        });
        let Plan {
            recheck,
            allowed,
            project,
            named,
            automatic,
            reader,
            recipe,
            release,
            data,
            root,
            environment,
            given,
            without,
            shell,
            owner,
            unasked,
            fetch,
            memory,
            time,
        } = plan;
        // The person can have it where this build does not look.
        let advice = |supply: &str| match shell {
            true => supply.to_owned(),
            false => format!("{supply} {}", super::kept::SHELL),
        };
        let below = project.clone();
        let within = |root: &Path| match below.as_str() {
            "." => root.to_owned(),
            project => root.join(project),
        };
        let directory = within(&root);
        let mut place = Place {
            expected: within(&root.canonicalize().unwrap_or_default()),
            repo: root.clone(),
            directory: directory.clone(),
            separate: vec![],
            files: vec![],
            worktrees: vec![],
            copy: None,
        };
        let installing = tokio::task::spawn_blocking({
            let data = data.clone();
            let transfer = cancel.clone();
            let env = environment.clone();
            let root = root.clone();
            move || {
                if recheck {
                    let snapshot = reader.snapshot("WORKTREE")?;
                    let scope = root.to_str().unwrap();
                    let all = crate::scip::Database::all(&data, scope, &snapshot, None);
                    let mut own = all
                        .iter()
                        .filter(|db| db.language == recipe.language && db.project() == project);
                    if let Some(built) = own
                        .find_map(|db| super::reusable(db, scope, &snapshot, &env, named, unasked))
                    {
                        return Ok(Err(("reused", Some(built.id))));
                    }
                }
                if !allowed {
                    return Ok(Err(("cancelled", None)));
                }
                let program = super::install(&transfer, recipe, &release, &data, &env)?;
                let snapshot = reader.snapshot("WORKTREE")?;
                let code = super::codes(&snapshot)
                    .remove(recipe.language)
                    .unwrap_or_default();
                let (mut separate, mut files) = (vec![], vec![]);
                if recipe.language == "typescript" {
                    let below = super::projects::separate(&snapshot, &project);
                    separate.extend(below.iter().map(|d| root.join(d)));
                }
                if recipe.language == "python" {
                    files = super::projects::sources(&snapshot, "python", &project);
                }
                let mut inputs = crate::scip::Inputs::capture(
                    &root,
                    snapshot,
                    transfer.clone(),
                    recipe.language,
                )?;
                inputs.built.project = project;
                inputs.built.automatic = automatic;
                inputs.built.id = id;
                (inputs.built.owner, inputs.built.given) = (owner, given);
                inputs.built.named = super::resolution::unkept(recipe.language, &env);
                inputs.built.version = release["version"].as_str().unwrap_or_default().into();
                inputs
                    .built
                    .resolution
                    .capture(&root, &directory, recipe.language, &env)?;
                let mut copy = None;
                if recipe.copy {
                    let home = recipe.home(&data);
                    let home = match recipe.language {
                        "java" => java::home(home, super::resolution::from(&env))?,
                        _ => home.canonicalize()?,
                    };
                    copy = Some(copy::copy(&reader, &root, &inputs, &home, &transfer)?);
                }
                anyhow::Ok(Ok((program, inputs, separate, files, code, copy)))
            }
        });
        let (program, mut inputs, separate, files, code, copy) = tokio::select! {
            biased;
            _ = cancel.notify.notified() => return self.end(id, |b| b.state = "cancelled"),
            result = installing => match result {
                Ok(Ok(Ok(program))) => program,
                Ok(Ok(Err((state, index)))) => return self.end(id, |b| {
                    b.state = state;
                    b.reuses = index;
                    if state == "cancelled" {
                        b.error = Some("An earlier build changed the working tree, and this request reached index.max_projects. Build again to continue.".into());
                    }
                }),
                Ok(Err(e)) => return self.end(id, |b| b.fail(format!("{e:#}"))),
                Err(_) => return self.end(id, |b| b.fail("The install stopped")),
            },
        };
        place.separate = separate;
        place.files = files;
        place.worktrees = inputs.worktrees.iter().cloned().collect();
        if let Some(copy) = copy {
            place.directory.clone_from(&copy.directory);
            place.expected.clone_from(&place.directory);
            place.repo.clone_from(&copy.root);
            place.copy = Some(copy);
        }
        self.update(id, |b| b.code = code);
        let given = |name: &str| environment.iter().find(|(k, _)| k == name).map(|(_, v)| v);
        let mut path = given("PATH")
            .map(Into::into)
            .or_else(|| std::env::var_os("PATH"))
            .unwrap_or_default();
        for need in recipe.needs {
            match find(need.program, need.homes, &path) {
                Some(dir) => {
                    let mut dirs = vec![dir];
                    dirs.extend(std::env::split_paths(&path));
                    path = std::env::join_paths(dirs).unwrap_or(path);
                }
                None => return self.end(id, |b| b.lack(need.missing, &advice(need.supply))),
            }
        }
        self.update(id, |b| {
            b.state = "running";
            // It may have been installed while this build was queued.
            b.warnings.clear();
            b.warnings.extend(super::lacking(
                &mut super::reads::Reads::default(),
                recipe.language,
                &place.directory,
                &place.repo,
                &environment,
            ));
            b.warnings.extend(without);
            b.progress = format!("Starting {}", recipe.indexer);
        });
        if let Some(copy) = place.copy.as_ref().filter(|c| !c.broken.is_empty()) {
            let more = match copy.broken.len() {
                n @ 4.. => format!(" and {} more", n - 3),
                _ => String::new(),
            };
            let names = copy.broken[..copy.broken.len().min(3)].join(", ");
            self.update(id, |b| b.warnings.push(format!("The build could not follow {names}{more}. A link that leads out of the repository or to an ignored file is left out, which can change the sources a build picks.")));
        }
        let output = data.join("indexers").join(format!(".build-{id}.scip"));
        let mut environment = environment;
        environment.retain(|(k, _)| k != "PATH");
        environment.push(("PATH".into(), path.to_string_lossy().into_owned()));
        let result = self
            .index(
                id,
                &cancel.notify,
                &program,
                &mut inputs.built.resolution,
                recipe,
                &place,
                &output,
                &environment,
                fetch,
                memory,
                time,
            )
            .await;
        let _ = tokio::task::spawn_blocking(move || drop(place)).await;
        let result = match result {
            Ok(warnings) => {
                self.update(id, |b| {
                    b.resolution = inputs.built.resolution.clone();
                    b.state = "attaching";
                    b.progress = "Attaching the index".into();
                    b.warnings.extend(warnings);
                    inputs.built.warnings = b.warnings.clone();
                    inputs.built.seconds = b.started.map_or(0, |s| s.elapsed().as_secs());
                });
                match attach(output.clone(), inputs).await {
                    Err(_) if cancel.cancelled() => Err(Outcome::Cancelled),
                    result => result.map_err(Outcome::Failed),
                }
            }
            Err(outcome) => Err(outcome),
        };
        let dir = output.parent().unwrap().display();
        let _ = std::fs::remove_file(&output);
        self.end(id, |b| match result {
            Ok(_) => b.state = "attached",
            Err(Outcome::Cancelled) => b.state = "cancelled",
            Err(Outcome::Failed(e)) if e.ends_with("No documents in this SCIP index") => {
                b.fail(format!("{} found no file to index here. The project's configuration leaves all of them out.", recipe.indexer));
            }
            Err(Outcome::Failed(e)) => b.fail(e),
            Err(Outcome::Io(e)) => b.fail(format!("Cannot prepare index files in {dir}. {e}")),
            Err(Outcome::Needs(missing, supply)) => b.lack(&missing, &advice(&supply)),
            Err(Outcome::Lacks(cause, line)) => {
                b.lack(cause.missing, cause.supply);
                b.error = Some(format!(
                    "{} The indexer said: {line}",
                    b.error.take().unwrap_or_default()
                ));
            }
        })
    }

    pub(super) async fn measure(
        &self,
        id: u64,
        sample: impl Future<Output = Option<u64>>,
    ) -> Option<u64> {
        let used = tokio::time::timeout(Duration::from_millis(500), sample)
            .await
            .ok()
            .flatten();
        if used.is_none() {
            // An indexer that is ending has no memory left to measure. The
            // caller drops this as soon as it has ended.
            tokio::time::sleep(Duration::from_secs(2)).await;
            self.update(id, |b| b.warnings.push("Cannot measure memory. The memory limit is not enforced. The time limit still applies.".into()));
        }
        used
    }

    #[allow(clippy::too_many_arguments)]
    async fn index(
        &self,
        id: u64,
        cancel: &Notify,
        program: &Path,
        resolution: &mut super::Resolution,
        recipe: &'static Recipe,
        place: &Place,
        output: &Path,
        environment: &[(String, String)],
        fetch: bool,
        memory: u64,
        time: Duration,
    ) -> Result<Vec<String>, Outcome> {
        let root = &place.directory;
        let start = Instant::now();
        let mut command = tokio::process::Command::new(program);
        let mut warnings = vec![];
        let mut configs = vec![];
        let mut trace = None;
        let mut restore = None;
        // Node stops at 2 to 4 GB by itself, long before the setting.
        let mut options = format!("--max-old-space-size={}", heap(memory) >> 20);
        let hook = match recipe.language {
            "typescript" => Some(include_str!("configs.cjs")),
            "python" => Some(include_str!("python.cjs")),
            _ => None,
        };
        if let Some(text) = hook {
            let hook = tempfile::NamedTempFile::new_in(output.parent().unwrap())?;
            let text = [include_str!("worktrees.cjs"), text].concat();
            std::fs::write(hook.path(), text)?;
            let repo = place.repo.canonicalize()?;
            let worktrees: Vec<_> = place.worktrees.iter().map(|w| repo.join(w)).collect();
            command.env("RVW_WORKTREES", json!(worktrees).to_string());
            if recipe.language == "python" {
                // In quotes, these two are the characters Node unescapes.
                let path = hook.path().to_string_lossy();
                let path = path.replace('\\', r"\\").replace('"', "\\\"");
                options.push_str(&format!(" \"--require={path}\""));
            } else {
                command.arg("--require").arg(hook.path());
            }
            configs.push(hook);
        }
        let mut config = |value| {
            let file = private_config(output, value)?;
            let path = file.path().to_owned();
            configs.push(file);
            Ok::<_, Outcome>(path)
        };
        if let Format::Node(script) = recipe.format {
            command.env("NODE_OPTIONS", options);
            command.arg(program.parent().unwrap().join("package").join(script));
        }
        command.args((recipe.args)(root, output));
        let configure = |cmd: &mut tokio::process::Command| {
            cmd.current_dir(root)
                .envs(environment.iter().map(|(k, v)| (k, v)));
        };
        configure(&mut command);
        let setup = |role, path, e| Outcome::Failed(format!("Cannot prepare {role} {path:?}. {e}"));
        let work;
        match recipe.language {
            "go" => {
                // scip-go can exit successfully with unresolved packages.
                // Check the same package set. With the settings of a shell this
                // downloads missing modules, as go build does. Without them it
                // asks no server, which could learn the names of private modules.
                let remaining = || time.saturating_sub(start.elapsed());
                let configure = |cmd: &mut tokio::process::Command| {
                    configure(cmd);
                    if !fetch {
                        cmd.envs(OFFLINE);
                    }
                };
                let go = async |args: &[&str]| -> Result<Value, Outcome> {
                    let out = tempfile::NamedTempFile::new_in(output.parent().unwrap())?;
                    let mut cmd = tokio::process::Command::new("go");
                    configure(&mut cmd);
                    cmd.args(args).stdout(out.reopen()?);
                    let (ok, log) = self
                        .run_command(id, cancel, recipe, place, cmd, memory, remaining())
                        .await?;
                    if !ok {
                        return Err(Outcome::Failed(format!("Go setup failed. {}", log.tail())));
                    }
                    if !args.contains(&"-json") {
                        return Ok(Value::Null);
                    }
                    serde_json::from_reader(out.reopen()?).map_err(|e| Outcome::Io(e.into()))
                };
                let query = "env -json GOENV GOWORK GOFLAGS GOOS GOARCH CGO_ENABLED GOVERSION";
                let info = go(&query.split_whitespace().collect::<Vec<_>>()).await?;
                resolution.settings = info.clone();
                for name in ["GOENV", "GOWORK"] {
                    if let Some(file) = info[name].as_str().filter(|s| !s.is_empty() && *s != "off")
                    {
                        resolution.record(file.into())?;
                    }
                }
                let [mut check, mut names] = [(); 2].map(|()| tokio::process::Command::new("go"));
                for cmd in [&mut check, &mut names, &mut command] {
                    configure(cmd);
                }
                // Even readonly go list writes go.work.sum beside the workspace.
                let file = info["GOWORK"].as_str().unwrap_or_default();
                let mut spec = Value::Null;
                if !file.is_empty() && file != "off" {
                    std::fs::metadata(file).map_err(|e| Outcome::Failed(format!("Cannot read Go workspace {file}. Restore it, correct GOWORK or unset it. {e}")))?;
                    spec = go(&["work", "edit", "-json", file]).await?;
                }
                // Go refuses a module that go.work does not list, so that one
                // stands alone.
                if listed(&spec, Path::new(file), root) {
                    work = tempfile::tempdir_in(output.parent().unwrap())?;
                    let copy = work.path().join("go.work");
                    let dest = copy
                        .to_str()
                        .ok_or_else(|| Outcome::Failed("Expected UTF-8".into()))?;
                    let base = Path::new(file).parent().unwrap();
                    std::fs::copy(file, &copy)?;
                    let sum = PathBuf::from(format!("{file}.sum"));
                    resolution.record(sum.clone())?;
                    if sum.exists() {
                        std::fs::copy(&sum, work.path().join("go.work.sum"))
                            .map_err(|e| setup("workspace checksums", &sum, e))?;
                    }
                    let vendor = base.join("vendor");
                    resolution.record(vendor.join("modules.txt"))?;
                    if vendor.is_dir() {
                        std::os::unix::fs::symlink(&vendor, work.path().join("vendor"))
                            .map_err(|e| setup("vendored Go modules", &vendor, e))?;
                    }
                    let edits =
                        relocate(&spec, base, file).map_err(|e| Outcome::Failed(e.to_string()))?;
                    if !edits.is_empty() {
                        let mut args = vec!["work", "edit"];
                        args.extend(edits.iter().map(String::as_str));
                        args.push(dest);
                        go(&args).await?;
                    }
                    for cmd in [&mut check, &mut names, &mut command] {
                        cmd.env("GOWORK", dest);
                    }
                } else {
                    resolution.settings["GOWORK"] = json!("off");
                    let flags = info["GOFLAGS"]
                        .as_str()
                        .unwrap_or_default()
                        .replace("-mod=mod", "-mod=readonly");
                    for cmd in [&mut check, &mut names, &mut command] {
                        cmd.env("GOWORK", "off").env("GOFLAGS", &flags);
                    }
                }
                let packages = tempfile::NamedTempFile::new_in(output.parent().unwrap())?;
                check
                    .args(["list", "-deps", "-test", "-f", "{{.Dir}}", "./..."])
                    .stdout(packages.reopen()?);
                let (ok, log) = self
                    .run_command(id, cancel, recipe, place, check, memory, remaining())
                    .await?;
                if !ok {
                    if let Some((cause, line)) = log.causes(recipe.causes, false).into_iter().next()
                    {
                        let offline = super::languages::GO_OFFLINE;
                        let offline = offline.iter().find(|c| !fetch && c.text == cause.text);
                        let Some(cause) = offline else {
                            return Err(Outcome::Lacks(cause, line));
                        };
                        // Go says where they are imported, and not always what they are.
                        let missing = tempfile::NamedTempFile::new_in(output.parent().unwrap())?;
                        let errors = "{{if .Error}}{{.ImportPath}}{{end}}";
                        names
                            .args(["list", "-e", "-deps", "-test", "-f", errors, "./..."])
                            .stdout(missing.reopen()?);
                        self.run_command(id, cancel, recipe, place, names, memory, remaining())
                            .await?;
                        let missing = std::fs::read_to_string(missing.path())?;
                        let missing: Vec<_> = missing.lines().filter(|l| !l.is_empty()).collect();
                        let more = missing.len().saturating_sub(5);
                        let mut line = line;
                        if !missing.is_empty() {
                            line.push_str(&format!(
                                " · Not loaded: {}",
                                missing[..missing.len() - more].join(", ")
                            ));
                        }
                        if more > 0 {
                            line.push_str(&format!(" and {more} more"));
                        }
                        return Err(Outcome::Lacks(cause, line));
                    }
                    return Err(Outcome::Failed(format!(
                        "Go cannot load the packages of this module:\n{}\nCorrect that, check go list -deps -test ./... and build again.",
                        log.tail()
                    )));
                }
                if !place.worktrees.is_empty() {
                    let read = std::fs::read_to_string(packages.path())?;
                    let mut read: std::collections::BTreeSet<_> =
                        read.lines().map(PathBuf::from).collect();
                    // Their go.mod counts even if nothing imports them.
                    let base = Path::new(file).parent().unwrap_or(root);
                    let all = |key: &str| spec[key].as_array().cloned().unwrap_or_default();
                    let used = all("Use").into_iter().map(|e| e["DiskPath"].clone());
                    let new = all("Replace").into_iter().map(|e| e["New"]["Path"].clone());
                    read.extend(used.chain(new).filter_map(|p| Some(base.join(p.as_str()?))));
                    let read = read.iter().flat_map(|dir| place.around(dir));
                    resolution.worktrees.extend(read);
                }
            }
            "typescript" => {
                let report = config(Value::Null)?;
                // Without a configuration of its own, a project has the one
                // above it, as in an editor.
                let own = root
                    .ancestors()
                    .take_while(|d| d.starts_with(&place.repo))
                    .flat_map(|d| [d.join("tsconfig.json"), d.join("jsconfig.json")])
                    .find(|f| f.is_file());
                let fallback = root.join("jsconfig.json");
                command
                    .env("RVW_CONFIGS", &report)
                    .env("RVW_CONFIG", own.as_ref().unwrap_or(&fallback));
                trace = Some(report);
                if !root.join("tsconfig.json").is_file() {
                    // --infer-tsconfig writes into the repository. The indexer
                    // also treats jsconfig as tsconfig without implicit allowJs.
                    let mut exclude = place.separate.clone();
                    exclude.push(root.join("**/node_modules"));
                    let include = [root.join("**/*")];
                    let defaults = config(serde_json::json!({
                        "compilerOptions":{"allowJs":true,"noEmit":true},
                        "include":include,
                        "exclude":exclude
                    }))?;
                    // Let TypeScript merge the project's own paths and
                    // options over the defaults, including JSON comments.
                    command.arg(match own {
                        Some(own) if own.parent() == Some(root.as_path()) => {
                            config(serde_json::json!({"extends":[defaults,own]}))?
                        }
                        Some(own) => config(serde_json::json!({
                            "extends":[defaults,own],
                            "files":[],
                            "include":include,
                            "exclude":exclude
                        }))?,
                        None => defaults,
                    });
                }
            }
            "python" => {
                // Asking pip fails where there is none, as in an environment
                // that uv made, or answers for another one on the path.
                let dir = super::python_environment(environment).map(|dir| root.join(dir));
                let found = dir.as_deref().and_then(super::python::answer);
                let read_only = |(k, _): &(String, String)| k == super::python::READ_ONLY;
                if environment.iter().any(read_only) {
                    let Some((answer, _)) = &found else {
                        return Err(Outcome::Failed(
                            "The project's .venv changed while the build waited. Build again."
                                .into(),
                        ));
                    };
                    command.env(super::python::READ_ONLY, answer.to_string());
                }
                let packages = match (dir, found) {
                    (None, _) => Some(vec![]),
                    (_, found) => found.map(|(_, packages)| packages),
                };
                if let Some(packages) = packages {
                    command
                        .arg("--environment")
                        .arg(config(Value::Array(packages))?);
                }
                command.args(super::python::identity(root, &place.repo));
                command.env("RVW_PYTHON_FILES", config(json!(place.files))?);
            }
            "rust" if resolution.cargo.asked => {
                let cargo = super::cargo::packages(|| {
                    let mut cmd = tokio::process::Command::new("cargo");
                    configure(&mut cmd);
                    cmd
                });
                // Another Cargo can hold a lock for long. rust-analyzer would
                // wait for it too, so there is no shorter limit here.
                resolution.cargo = tokio::select! {
                    biased;
                    _ = cancel.notified() => return Err(Outcome::Cancelled),
                    found = tokio::time::timeout(time, cargo) => found.unwrap_or_default(),
                };
            }
            "java" => {
                let needs = |(missing, supply): (&str, &str), found: &str| {
                    let supply = format!("{found} {supply}");
                    Outcome::Needs(missing.into(), supply.trim().into())
                };
                let get = super::resolution::from(environment);
                let jdk = java::working_jdk(java::jdks(&get))
                    .await
                    .map_err(|found| needs(java::JDK, &found))?;
                // scip-java's compiler script takes java and javac from PATH, and
                // an installed build tool can share a directory with another JDK.
                let path = get("PATH").unwrap_or_default();
                let mut dirs = vec![jdk.home.join("bin")];
                dirs.extend(std::env::split_paths(&path));
                let path = std::env::join_paths(&dirs).map_err(std::io::Error::other)?;
                let tool = java::tool(root, &place.repo, &path)?.map_err(|n| needs(n, ""))?;
                resolution.settings = json!({
                    "JAVA_HOME":jdk.home,
                    "java":jdk.version,
                    "build":place.copy.as_ref().unwrap().names.shown(&tool.command)
                });
                resolution.record(jdk.home.join("release"))?;
                dirs.insert(1, tool.directory.clone());
                let path = std::env::join_paths(dirs).map_err(std::io::Error::other)?;
                command
                    .args(java::arguments(&tool, copy::work(&place.repo)))
                    .env("PATH", path)
                    .env("JAVA_HOME", &jdk.home);
            }
            "csharp" => {
                let found = csharp::dotnets(super::resolution::from(environment));
                let (dotnet, version) = csharp::sdk(found, root, environment).await.map_err(
                    |said| {
                        let (missing, supply) = match said.contains("global.json") {
                            true => (
                                "the .NET SDK that this project asks for",
                                "Install it, or set DOTNET_ROOT to where it is, then build again.",
                            ),
                            false => csharp::DOTNET,
                        };
                        Outcome::Needs(missing.into(), format!("{said} {supply}").trim().into())
                    },
                )?;
                let targets = csharp::targets(root)?;
                if targets.is_empty() {
                    return Err(Outcome::Needs(
                        "a solution or a C# project in this directory".into(),
                        "Name the directory that holds a .sln, .slnx or .csproj file.".into(),
                    ));
                }
                let names = targets.iter().filter_map(|t| t.file_name()?.to_str());
                resolution.settings = json!({
                    "DOTNET_ROOT":dotnet.root,
                    "sdk":version,
                    "loads":names.collect::<Vec<_>>()
                });
                // An update takes the place of the old one.
                resolution.record(dotnet.root.join("sdk").join(&version).join(".version"))?;
                // scip-dotnet's own restore fails at spaces and says nothing of it.
                let (mut restored, mut failed) = (false, None);
                for target in &targets {
                    let mut step = dotnet.command(environment);
                    step.arg("restore")
                        .arg(target)
                        .current_dir(root)
                        .stdout(Stdio::piped());
                    let left = time.saturating_sub(start.elapsed());
                    let run = self.run_command(id, cancel, recipe, place, step, memory, left);
                    let (ok, log) = run.await?;
                    restored |= ok || log.head.iter().any(|l| l.starts_with("  Restored "));
                    if !ok {
                        failed.get_or_insert(log);
                    }
                }
                if let Some(log) = failed {
                    let cause = log.causes(recipe.causes, false).into_iter().next();
                    if !restored {
                        return Err(match cause {
                            Some((cause, line)) => Outcome::Lacks(cause, line),
                            None => Outcome::Failed(format!(
                                "dotnet restore failed. Its last output:\n{}",
                                log.tail()
                            )),
                        });
                    }
                    restore = Some(match cause {
                        Some((c, line)) => format!(
                            "Missing {}, for a part of the projects. {} dotnet said: {line}",
                            c.missing, c.supply
                        ),
                        None => format!(
                            "dotnet restore failed for a part of the projects. {}",
                            log.lines.back().map_or("", |l| l)
                        ),
                    });
                }
                if csharp::several(&place.repo, root, &targets) {
                    warnings.push(
                        "Some projects are for several frameworks. The index has the code for one of them, and the parser answers in the rest.".into(),
                    );
                }
                let program = program.ancestors().nth(4).unwrap_or(program);
                command = dotnet.command(environment);
                command
                    .current_dir(root)
                    // Not the settings of an application that is there, which can hide errors.
                    .env("DOTNET_CONTENTROOT", copy::work(&place.repo))
                    .arg(
                        program
                            .join("tools")
                            .join(dotnet.tool)
                            .join("any/scip-dotnet.dll"),
                    )
                    .arg("index")
                    .args(&targets)
                    .args(["--skip-dotnet-restore", "--output"])
                    .arg(output);
                self.update(id, |b| b.progress = "Loading the projects".into());
            }
            _ => {}
        }
        command.stdout(Stdio::piped());
        let started = SystemTime::now();
        let (success, log) = self
            .run_command(
                id,
                cancel,
                recipe,
                place,
                command,
                memory,
                time.saturating_sub(start.elapsed()),
            )
            .await?;
        resolution.loaded = Some(log.loaded.unwrap_or(started));
        let read = log.worktrees.iter().filter_map(|&w| place.worktrees.get(w));
        resolution.worktrees.extend(read.cloned());
        if success && let Some(report) = trace {
            resolution.include(
                serde_json::from_reader(std::fs::File::open(report)?)
                    .map_err(std::io::Error::other)?,
            );
        }
        drop(configs);
        warnings.extend(
            log.causes(recipe.warnings, true)
                .into_iter()
                .filter_map(|(c, line)| match recipe.language {
                    "python" if line.contains("pyproject.toml") => {
                        super::python::unread(root, &place.repo, c)
                    }
                    _ => Some(format!("Missing {}. {}", c.missing, c.supply)),
                }),
        );
        warnings.extend(restore);
        if recipe.language == "csharp" {
            let unloaded = csharp::unloaded(log.head.iter().chain(&log.lines));
            let empty = "no documents were indexed";
            if let Some(first) = unloaded.first() {
                let text = format!(
                    "MSBuild reported problems as it loaded the projects, so names in them can lack an answer. {}: {first}",
                    unloaded.len()
                );
                if log.head.iter().any(|l| l.contains(empty)) {
                    return Err(Outcome::Failed(text));
                }
                warnings.push(text);
            }
        }
        if let [first, more @ ..] = &log.left_out[..] {
            let first = Path::new(first);
            let first = first.strip_prefix(&place.repo).unwrap_or(first).display();
            let more = match more.len() {
                0 => String::new(),
                n => format!(" and {n} more"),
            };
            warnings.push(format!(
                "{} could not finish {first}{more}. The parser answers there.",
                recipe.indexer
            ));
        }
        if let Some(line) = log
            .head
            .iter()
            .find(|l| l.contains("succeeded result with `--no-deps`"))
        {
            let dependency = line
                .split_once("failed to get `")
                .and_then(|(_, s)| s.split_once('`'))
                .map_or("project dependencies", |(name, _)| name);
            warnings.push(format!("Cargo could not load {dependency}. Names from it will not resolve. Restore the dependency or fetch it with Cargo, then build again."));
        }
        if success && output.is_file() {
            Ok(warnings)
        } else if let Some((cause, line)) = log.causes(recipe.causes, false).into_iter().next() {
            Err(Outcome::Lacks(cause, line))
        } else if success && recipe.language == "java" {
            Err(Outcome::Lacks(&java::NO_COMPILER, log.tail()))
        } else {
            // A build can say in any words that it needs another JDK.
            let jdk = if recipe.language == "java" {
                let (version, home) = (
                    &resolution.settings["java"],
                    &resolution.settings["JAVA_HOME"],
                );
                let home = home.as_str().unwrap_or_default();
                format!(
                    " It ran with JDK {version} at {home}. If the project needs another, set JAVA_HOME to that one in the environment of the call that builds the index."
                )
            } else {
                String::new()
            };
            Err(Outcome::Failed(format!(
                "{} stopped without an index.{jdk} Its last output:\n{}",
                recipe.indexer,
                log.tail()
            )))
        }
    }

    #[allow(clippy::too_many_arguments)]
    async fn run_command(
        &self,
        id: u64,
        cancel: &Notify,
        recipe: &'static Recipe,
        place: &Place,
        mut command: tokio::process::Command,
        memory: u64,
        time: Duration,
    ) -> Result<(bool, Log), Outcome> {
        command
            .env("RUST_BACKTRACE", "0")
            .env("RUST_LIB_BACKTRACE", "0")
            .stdin(Stdio::null())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        let unasked = self.state.lock().is_ok_and(|state| {
            let mut running = state.running.iter();
            running.any(|(b, _)| b.id == id && b.unasked)
        });
        // SAFETY: setsid and nice are system calls that touch no memory.
        unsafe {
            command.pre_exec(move || {
                if libc::setsid() == -1 {
                    return Err(std::io::Error::last_os_error());
                }
                if unasked {
                    // It makes way for what the person does meanwhile.
                    libc::nice(10);
                }
                Ok(())
            });
        }
        // A link could have replaced a directory since it was saved, or
        // while the indexer was downloaded.
        if place.directory.canonicalize().ok().as_ref() != Some(&place.expected) {
            return Err(Outcome::Failed(format!(
                "{} is no longer a directory in this repository. Build again.",
                place.directory.display()
            )));
        }
        let mut child = command
            .spawn()
            .map_err(|e| Outcome::Failed(format!("Cannot start {}: {e}", recipe.indexer)))?;
        let group = Group::new(child.id().map(|p| p as i32), recipe.copy);
        let log = Arc::new(Mutex::new(Log {
            progress: recipe.progress,
            ..Log::default()
        }));
        for stream in [
            child
                .stdout
                .take()
                .map(|s| Box::new(s) as Box<dyn Unpin + Send + tokio::io::AsyncRead>),
            child.stderr.take().map(|s| Box::new(s) as _),
        ]
        .into_iter()
        .flatten()
        {
            let log = log.clone();
            let builds = self.changed.clone();
            let names = place.copy.as_ref().map(|c| c.names.clone());
            tokio::spawn(async move {
                let mut lines = BufReader::new(stream).lines();
                while let Ok(Some(mut line)) = lines.next_line().await {
                    if let Some(names) = &names {
                        line = names.shown(&line);
                    }
                    if recipe.language == "csharp" {
                        line = csharp::without_addresses(&line);
                    }
                    log.lock().unwrap().push(line);
                    builds.send_modify(|v| *v += 1);
                }
            });
        }
        let deadline = tokio::time::sleep(time);
        tokio::pin!(deadline);
        let mut tick = tokio::time::interval(Duration::from_secs(1));
        let mut enforcing = true;
        let status = loop {
            tokio::select! {
                status = child.wait() => break status,
                _ = cancel.notified() => return Err(Outcome::Cancelled),
                _ = &mut deadline => return Err(Outcome::Failed(format!(
                    "{} ran longer than index.timeout_minutes allows and was stopped. Raise it to allow more.",
                    recipe.indexer
                ))),
                used = async {
                    tick.tick().await;
                    if enforcing { self.measure(id, group.resident()).await } else { None }
                } => {
                    enforcing = used.is_some();
                    if used.is_some_and(|bytes| bytes > memory) {
                        return Err(Outcome::Failed(format!(
                            "{} used more than {} MB and was stopped. Raise index.memory_mb to allow more.",
                            recipe.indexer, memory >> 20
                        )));
                    }
                    let left = *self.memory.lock().unwrap();
                    if unasked && left().is_some_and(short) {
                        return Err(Outcome::Failed(format!(
                            "{} was stopped because the machine had almost no memory left. Nobody asked for this build. Build or Rebuild runs one anyway.",
                            recipe.indexer
                        )));
                    }
                    let last = log.lock().unwrap().last.clone();
                    self.update(id, |b| {
                        if !last.is_empty() {
                            b.progress = last;
                        }
                    });
                }
            }
        };
        // Let the readers take the last lines.
        tokio::time::sleep(Duration::from_millis(50)).await;
        let mut log = std::mem::take(&mut *log.lock().unwrap());
        let status = status.map_err(|e| Outcome::Failed(e.to_string()))?;
        if !status.success() {
            log.push(status.to_string());
        }
        Ok((status.success(), log))
    }
}

/// The heap an indexer on Node may use: the setting, but no more than three
/// quarters of the machine's memory.
fn heap(memory: u64) -> u64 {
    // SAFETY: sysconf has no pointer arguments.
    let has = |name| u64::try_from(unsafe { libc::sysconf(name) }).unwrap_or(0);
    let machine = has(libc::_SC_PHYS_PAGES) * has(libc::_SC_PAGESIZE);
    if machine == 0 {
        memory
    } else {
        memory.min(machine / 4 * 3)
    }
}

/// The machine's memory and what programs can still get of it. Not known on
/// macOS, which moves memory to the disk before it runs out.
fn machine() -> Option<[u64; 2]> {
    let text = std::fs::read_to_string("/proc/meminfo").ok()?;
    let bytes = |name: &str| {
        let line = text.lines().find_map(|l| l.strip_prefix(name))?;
        Some(line.split_whitespace().next()?.parse::<u64>().ok()? << 10)
    };
    Some([bytes("MemTotal:")?, bytes("MemAvailable:")?])
}

/// Too little is left to go on with a build that nobody asked for.
pub(super) fn short([all, left]: [u64; 2]) -> bool {
    left < (all / 8).min(1 << 30)
}

/// Whether this go.work has the module that a directory belongs to.
fn listed(spec: &Value, file: &Path, directory: &Path) -> bool {
    let base = file.parent().unwrap_or(file);
    let of = |path: &Path| path.canonicalize().ok();
    let module = directory.ancestors().find(|d| d.join("go.mod").is_file());
    let module = module.and_then(of);
    let mut used = spec["Use"].as_array().into_iter().flatten();
    module.is_some()
        && used.any(|e| of(&base.join(e["DiskPath"].as_str().unwrap_or("."))) == module)
}

// Let Go parse and rewrite the workspace, preserving its other directives.
fn relocate(spec: &Value, base: &Path, file: &str) -> std::io::Result<Vec<String>> {
    let mut edits = vec![];
    for entry in spec["Use"].as_array().into_iter().flatten() {
        if let Some(path) = entry["DiskPath"]
            .as_str()
            .filter(|p| Path::new(p).is_relative())
        {
            edits.push(format!("-dropuse={path}"));
            // Go compares module roots literally, including a trailing "/.".
            let absolute = base.join(path).canonicalize().map_err(|e| {
                std::io::Error::other(format!("Cannot open workspace member {path} from {file}. Restore the member or update the workspace. {e}"))
            })?;
            edits.push(format!("-use={}", absolute.display()));
        }
    }
    for entry in spec["Replace"].as_array().into_iter().flatten() {
        let new = &entry["New"];
        if new["Version"].is_null()
            && let Some(path) = new["Path"].as_str().filter(|p| Path::new(p).is_relative())
        {
            let old = &entry["Old"];
            // The indexer names the module by this path, and the import looks for it.
            let path = base.join(path);
            let path = path.canonicalize().unwrap_or(path);
            let version = old["Version"]
                .as_str()
                .map_or(String::new(), |v| format!("@{v}"));
            edits.push(format!(
                "-replace={}{version}={}",
                old["Path"].as_str().unwrap(),
                path.display()
            ));
        }
    }
    Ok(edits)
}

fn private_config(output: &Path, value: Value) -> Result<tempfile::NamedTempFile, Outcome> {
    let file = tempfile::Builder::new()
        .suffix(".json")
        .tempfile_in(output.parent().unwrap())?;
    serde_json::to_writer(&file, &value).map_err(std::io::Error::other)?;
    Ok(file)
}

impl From<std::io::Error> for Outcome {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}

enum Outcome {
    Io(std::io::Error),
    Cancelled,
    Failed(String),
    Needs(String, String),
    Lacks(&'static Cause, String),
}

/// What the indexer printed: the first lines for finding causes, the
/// latest for progress and for a failure nobody recognised.
#[derive(Default)]
struct Log {
    progress: &'static [&'static str],
    head: Vec<String>,
    lines: VecDeque<String>,
    last: String,
    /// When rust-analyzer last reported a build script or a dependency.
    loaded: Option<SystemTime>,
    /// Files python.cjs left out.
    left_out: Vec<String>,
    /// The numbers that worktrees.cjs reported.
    worktrees: Vec<usize>,
}

impl Log {
    fn push(&mut self, line: String) {
        let line: String = line.chars().take(400).collect();
        if self.head.len() < 10_000 {
            self.head.push(line.clone());
        }
        if let Some((file, _)) = line
            .strip_prefix("Left out ")
            .and_then(|l| l.split_once(": "))
        {
            self.left_out.push(file.to_owned());
        }
        if let Some(worktree) = line.strip_prefix("Read in worktree ") {
            self.worktrees.extend(worktree.parse::<usize>());
        }
        // Go says this about modules it was told not to fetch.
        if line.starts_with("go: downloading ") {
            return;
        }
        if line.starts_with("rust-analyzer: Loading ") {
            self.loaded = Some(SystemTime::now());
        }
        if self.progress.iter().any(|p| line.starts_with(p)) {
            self.last = line.trim().to_owned();
        }
        self.lines.push_back(line);
        if self.lines.len() > 20 {
            self.lines.pop_front();
        }
    }
    fn tail(&self) -> String {
        Vec::from(self.lines.clone()).join("\n")
    }
    /// Each cause found, with the first line that shows it. What a tool only
    /// warns of did not stop it. rust-analyzer's log level, WARN, is not such
    /// a warning: it reports what cargo failed on.
    fn causes(&self, causes: &'static [Cause], warned: bool) -> Vec<(&'static Cause, String)> {
        let warning = |line: &str| {
            let start = line.trim_start();
            start.starts_with("[warn")
                || start.starts_with("warning:")
                || line.contains(": warning:")
        };
        let shows = |line: &str, text: &str| {
            let mut rest = line;
            text.split('*').all(|part| {
                let found = rest.split_once(part);
                rest = found.map_or("", |(_, after)| after);
                found.is_some()
            })
        };
        causes
            .iter()
            .filter_map(|c| {
                let line = self.head.iter().chain(&self.lines).find(|l| {
                    let line = l.to_lowercase();
                    shows(&line, c.text) && (warned || !warning(&line))
                })?;
                Some((c, line.trim().to_owned()))
            })
            .collect()
    }
}

/// The directory holding `program`, on PATH or where its installer puts it.
pub(super) fn find(program: &str, homes: &[&str], path: &std::ffi::OsStr) -> Option<PathBuf> {
    use std::os::unix::fs::MetadataExt;
    let home = std::env::var_os("HOME").map(PathBuf::from);
    std::env::split_paths(path)
        .chain(homes.iter().filter_map(|h| Some(home.as_ref()?.join(h))))
        .find(|dir| {
            dir.join(program)
                .metadata()
                .is_ok_and(|m| m.is_file() && m.mode() & 0o111 != 0)
        })
}

struct Process {
    id: i32,
    parent: Option<i32>,
    /// The one that leads its session.
    session: i32,
    bytes: Option<u64>,
}

/// All processes, with nothing in place of what cannot be read or understood. That
/// matters only for those of a build.
fn processes() -> Option<Vec<Process>> {
    // SAFETY: getsid only queries a PID.
    let session = |id| unsafe { libc::getsid(id) };
    let mut found = vec![];
    #[cfg(target_os = "linux")]
    {
        // SAFETY: sysconf has no pointer arguments.
        let page = u64::try_from(unsafe { libc::sysconf(libc::_SC_PAGESIZE) }).ok()?;
        for entry in std::fs::read_dir("/proc").ok()? {
            let entry = entry.ok()?;
            let Some(id) = entry.file_name().to_str().and_then(|n| n.parse().ok()) else {
                continue;
            };
            let read = |file| std::fs::read(entry.path().join(file));
            // Newer kernels give no exact memory in the first one.
            let (stat, memory) = (read("stat"), read("statm"));
            let gone =
                |e: &std::io::Error| matches!(e.raw_os_error(), Some(libc::ENOENT | libc::ESRCH));
            // It ended before this opened a file, or before it read it.
            if stat.as_ref().is_err_and(gone) || memory.as_ref().is_err_and(gone) {
                continue;
            }
            let number = |text: &[u8], at| {
                let text = std::str::from_utf8(text).ok()?;
                text.split_whitespace().nth(at)?.parse::<u64>().ok()
            };
            // The name in parentheses can hold anything, also half a letter.
            let parent = stat.ok().and_then(|stat| {
                let end = stat.iter().rposition(|b| *b == b')')?;
                number(&stat[end + 1..], 1)?.try_into().ok()
            });
            let pages = memory.ok().and_then(|memory| number(&memory, 1));
            found.push(Process {
                id,
                parent,
                session: session(id),
                bytes: pages.map(|pages| pages * page),
            });
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        let mut ps = std::process::Command::new("/bin/ps");
        let out = ps.args(["-A", "-o", "pid=,ppid=,rss="]).output().ok()?;
        for line in std::str::from_utf8(&out.stdout).ok()?.lines() {
            let mut fields = line.split_whitespace();
            let id = fields.next()?.parse().ok()?;
            found.push(Process {
                id,
                parent: fields.next()?.parse().ok(),
                session: session(id),
                bytes: fields.next()?.parse::<u64>().ok().map(|kb| kb << 10),
            });
        }
    }
    Some(found)
}

/// The processes in the session that the indexer leads. Go runs its compilers in
/// a process group of their own, so a group would leave them out. For Java also
/// what left the session: a Gradle daemon leads its own and outlives its parent,
/// so remember it by id and session. Other builds can start servers that the
/// person's own builds go on to use, such as a compiler cache.
#[derive(Clone)]
struct Tree {
    leader: Option<i32>,
    follow: bool,
    known: Arc<Mutex<HashSet<(i32, i32)>>>,
}

impl Tree {
    fn members(&self) -> Option<Vec<(i32, Option<u64>)>> {
        let leader = self.leader?;
        let all = processes()?;
        let mut known = self.known.lock().ok()?;
        let ours = |p: &&Process| p.session == leader || known.contains(&(p.id, p.session));
        let mut ids: HashSet<i32> = all.iter().filter(ours).map(|p| p.id).collect();
        while self.follow
            && all
                .iter()
                .any(|p| p.parent.is_some_and(|id| ids.contains(&id)) && ids.insert(p.id))
        {}
        let found = || all.iter().filter(|p| ids.contains(&p.id));
        if self.follow {
            *known = found().map(|p| (p.id, p.session)).collect();
        }
        Some(found().map(|p| (p.id, p.bytes)).collect())
    }
}

/// Ends the whole tree when dropped.
pub(super) struct Group(Tree);

impl Group {
    pub(super) fn new(leader: Option<i32>, follow: bool) -> Self {
        Self(Tree {
            leader,
            follow,
            known: Default::default(),
        })
    }

    pub(super) async fn resident(&self) -> Option<u64> {
        let tree = self.0.clone();
        let found = tokio::task::spawn_blocking(move || tree.members());
        total(&found.await.ok()??)
    }
}

/// The memory of these together. Not known if that of one is not.
pub(super) fn total(members: &[(i32, Option<u64>)]) -> Option<u64> {
    let total = members
        .iter()
        .map(|(_, bytes)| *bytes)
        .sum::<Option<u64>>()?;
    (total > 0).then_some(total)
}

impl Drop for Group {
    fn drop(&mut self) {
        let Some(leader) = self.0.leader else {
            return;
        };
        // SAFETY: these are processes the indexer started, and a negative PID
        // names the group it leads. One being started now can appear later.
        for _ in 0..10 {
            // Before anything ends, as a parent leads to what left the session.
            let left = self.0.members().unwrap_or_default();
            unsafe { libc::kill(-leader, libc::SIGKILL) };
            let left: Vec<_> = left.iter().filter(|(_, bytes)| *bytes != Some(0)).collect();
            if left.is_empty() {
                return;
            }
            for (pid, _) in left {
                unsafe { libc::kill(*pid, libc::SIGKILL) };
            }
        }
    }
}

#[cfg(test)]
#[test]
fn poison_is_reported_instead_of_panicking_on_the_next_request() {
    let builds = Builds::default();
    let _ = std::panic::catch_unwind(|| {
        let _guard = builds.state.lock().unwrap();
        panic!("poison");
    });
    assert!(builds.list(None).is_err());
    assert!(builds.cancel("repo").is_err());
    assert!(
        builds
            .start_one(Build::new("repo".into(), &super::RECIPES[0], "1".into()))
            .is_err()
    );
}
