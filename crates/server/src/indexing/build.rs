//! One index build at a time, in the daemon's background. The indexer runs
//! in its own process group so that cancelling, a bound or stopping the
//! daemon ends everything it started.
use super::{Cause, Recipe};
use serde::Serialize;
use serde_json::Value;
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    process::Stdio,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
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
    #[serde(skip)]
    started: Option<Instant>,
}

impl Build {
    pub(crate) fn new(
        repo: String,
        recipe: &'static Recipe,
        version: String,
    ) -> Self {
        Self {
            id: 0,
            repo,
            language: recipe.language,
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
            started: Some(Instant::now()),
        }
    }
    pub(crate) fn finished(&self) -> bool {
        matches!(self.state, "attached" | "failed" | "cancelled")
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

#[derive(Default)]
struct State {
    next: u64,
    /// The latest build for each repository.
    builds: Vec<Build>,
    running: Option<(u64, Arc<Notify>, Option<i32>)>,
}

pub(crate) struct Builds {
    state: Mutex<State>,
    changed: watch::Sender<u64>,
}

impl Default for Builds {
    fn default() -> Self {
        Self {
            state: Default::default(),
            changed: watch::channel(0).0,
        }
    }
}

/// Everything a build needs, chosen before it starts.
pub(crate) struct Plan {
    pub recipe: &'static Recipe,
    pub release: Value,
    pub data: PathBuf,
    pub root: PathBuf,
    /// The caller's values for the names in ENVIRONMENT.
    pub environment: Vec<(String, String)>,
    pub memory: u64,
    pub time: Duration,
}

impl Builds {
    pub(crate) fn list(&self, repo: Option<&str>) -> Vec<Build> {
        let state = self.state.lock().unwrap();
        state
            .builds
            .iter()
            .filter(|b| repo.is_none_or(|r| b.repo == r))
            .cloned()
            .map(|mut b| {
                if let Some(start) = b.started.filter(|_| !b.finished()) {
                    b.seconds = start.elapsed().as_secs();
                }
                b
            })
            .collect()
    }
    pub(crate) fn running(&self) -> Option<Build> {
        let state = self.state.lock().unwrap();
        let (id, ..) = state.running.as_ref()?;
        state.builds.iter().find(|b| b.id == *id).cloned()
    }
    /// Wait until no build for these repositories is running, or the deadline.
    pub(crate) async fn settle(&self, repo: Option<&str>, limit: Duration) {
        let mut changed = self.changed.subscribe();
        let _ = tokio::time::timeout(limit, async {
            while self.list(repo).iter().any(|b| !b.finished()) {
                if changed.changed().await.is_err() {
                    break;
                }
            }
        })
        .await;
    }

    /// Record a build, or return the one already running.
    pub(crate) fn start(&self, mut build: Build) -> Result<(Build, Option<Arc<Notify>>), Build> {
        let mut state = self.state.lock().unwrap();
        if let Some((id, ..)) = &state.running {
            let running = state.builds.iter().find(|b| b.id == *id).unwrap().clone();
            return if running.repo == build.repo {
                Ok((running, None))
            } else {
                Err(running)
            };
        }
        state.next += 1;
        build.id = state.next;
        let cancel = Arc::new(Notify::new());
        state.running = Some((build.id, cancel.clone(), None));
        state.builds.retain(|b| b.repo != build.repo);
        state.builds.push(build.clone());
        drop(state);
        self.changed.send_modify(|v| *v += 1);
        Ok((build, Some(cancel)))
    }

    /// Record a finished build that never ran, such as one already attached.
    pub(crate) fn record(&self, build: &Build) {
        let mut state = self.state.lock().unwrap();
        state.builds.retain(|b| b.repo != build.repo);
        state.builds.push(build.clone());
    }

    fn update(&self, id: u64, change: impl FnOnce(&mut Build)) {
        let mut state = self.state.lock().unwrap();
        if let Some(build) = state.builds.iter_mut().find(|b| b.id == id) {
            change(build);
            if let Some(start) = build.started {
                build.seconds = start.elapsed().as_secs();
            }
            if build.finished() {
                build.started = None;
                if state.running.as_ref().is_some_and(|(r, ..)| *r == id) {
                    state.running = None;
                }
            }
        }
        drop(state);
        self.changed.send_modify(|v| *v += 1);
    }

    fn group(&self, id: u64, pgid: Option<i32>) {
        if let Some((r, _, group)) = &mut self.state.lock().unwrap().running
            && *r == id
        {
            *group = pgid;
        }
    }

    /// Cancel the running build for a repository. Returns it if there was one.
    pub(crate) fn cancel(&self, repo: &str) -> Option<Build> {
        let state = self.state.lock().unwrap();
        let (id, cancel, _) = state.running.as_ref()?;
        let build = state.builds.iter().find(|b| b.id == *id)?;
        if build.repo != repo {
            return None;
        }
        cancel.notify_one();
        Some(build.clone())
    }

    /// End the running indexer now. The daemon calls this when it stops.
    pub(crate) fn stop(&self) {
        if let Some((_, _, Some(group))) = self.state.lock().unwrap().running {
            kill(group);
        }
    }

    /// Install if needed, run the indexer, then hand its output to `attach`.
    pub(crate) async fn run<F, Fut>(
        self: Arc<Self>,
        id: u64,
        cancel: Arc<Notify>,
        plan: Plan,
        attach: F,
    ) where
        F: FnOnce(PathBuf) -> Fut,
        Fut: Future<Output = Result<Value, String>>,
    {
        let Plan {
            recipe,
            release,
            data,
            root,
            environment,
            memory,
            time,
        } = plan;
        let installing = tokio::task::spawn_blocking({
            let data = data.clone();
            move || super::install(recipe, &release, &data)
        });
        let program = tokio::select! {
            result = installing => match result {
                Ok(Ok(program)) => program,
                Ok(Err(e)) => return self.update(id, |b| b.fail(format!("{e:#}"))),
                Err(_) => return self.update(id, |b| b.fail("The install stopped")),
            },
            _ = cancel.notified() => return self.update(id, |b| b.state = "cancelled"),
        };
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
                None => return self.update(id, |b| b.lack(need.missing, need.supply)),
            }
        }
        self.update(id, |b| {
            b.state = "running";
            b.progress = format!("Starting {}", recipe.indexer);
        });
        let output = data.join("indexers").join(format!(".build-{id}.scip"));
        let mut environment = environment;
        environment.retain(|(k, _)| k != "PATH");
        environment.push(("PATH".into(), path.to_string_lossy().into_owned()));
        let result = self
            .index(id, &cancel, &program, recipe, &root, &output, &environment, memory, time)
            .await;
        let result = match result {
            Ok(warnings) => {
                self.update(id, |b| {
                    b.state = "attaching";
                    b.progress = "Attaching the index".into();
                    b.warnings = warnings;
                });
                attach(output.clone()).await.map_err(Outcome::Failed)
            }
            Err(outcome) => Err(outcome),
        };
        let _ = std::fs::remove_file(&output);
        self.update(id, |b| match result {
            Ok(attached) => {
                b.state = "attached";
                b.progress = String::new();
                b.attached = Some(attached);
            }
            Err(Outcome::Cancelled) => b.state = "cancelled",
            Err(Outcome::Failed(e)) => b.fail(e),
            Err(Outcome::Lacks(cause, line)) => {
                b.lack(cause.missing, cause.supply);
                b.error = Some(format!("{} The indexer said: {line}", b.error.take().unwrap_or_default()));
            }
        });
    }

    #[allow(clippy::too_many_arguments)]
    async fn index(
        &self,
        id: u64,
        cancel: &Notify,
        program: &Path,
        recipe: &'static Recipe,
        root: &Path,
        output: &Path,
        environment: &[(String, String)],
        memory: u64,
        time: Duration,
    ) -> Result<Vec<String>, Outcome> {
        let mut command = tokio::process::Command::new(program);
        command
            .args((recipe.args)(root, output))
            .current_dir(root)
            .envs(environment.iter().map(|(k, v)| (k, v)))
            .env("RUST_BACKTRACE", "0")
            .env("RUST_LIB_BACKTRACE", "0")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .process_group(0)
            .kill_on_drop(true);
        let mut child = command
            .spawn()
            .map_err(|e| Outcome::Failed(format!("Cannot start {}: {e}", recipe.indexer)))?;
        let group = child.id().map(|p| p as i32);
        self.group(id, group);
        let _guard = Group(group);
        let log = Arc::new(Mutex::new(Log {
            progress: recipe.progress,
            ..Log::default()
        }));
        for stream in [
            child.stdout.take().map(|s| Box::new(s) as Box<dyn Unpin + Send + tokio::io::AsyncRead>),
            child.stderr.take().map(|s| Box::new(s) as _),
        ]
        .into_iter()
        .flatten()
        {
            let log = log.clone();
            let builds = self.changed.clone();
            tokio::spawn(async move {
                let mut lines = BufReader::new(stream).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    log.lock().unwrap().push(line);
                    builds.send_modify(|v| *v += 1);
                }
            });
        }
        let deadline = tokio::time::sleep(time);
        tokio::pin!(deadline);
        let mut tick = tokio::time::interval(Duration::from_secs(1));
        let status = loop {
            tokio::select! {
                status = child.wait() => break status,
                _ = cancel.notified() => return Err(Outcome::Cancelled),
                _ = &mut deadline => return Err(Outcome::Failed(format!(
                    "{} ran longer than {} minutes and was stopped. Raise index.timeout_minutes to allow more.",
                    recipe.indexer, time.as_secs() / 60
                ))),
                _ = tick.tick() => {
                    let used = group.map(resident).unwrap_or(0);
                    if used > memory {
                        return Err(Outcome::Failed(format!(
                            "{} used more than {} MB and was stopped. Raise index.memory_mb to allow more.",
                            recipe.indexer, memory >> 20
                        )));
                    }
                    let last = log.lock().unwrap().last.clone();
                    self.update(id, |b| b.progress = last);
                }
            }
        };
        // Let the readers take the last lines.
        tokio::time::sleep(Duration::from_millis(50)).await;
        let log = log.lock().unwrap();
        let warnings = log
            .causes(recipe.warnings)
            .into_iter()
            .map(|(c, _)| format!("Missing {}. {}", c.missing, c.supply))
            .collect();
        match status {
            Ok(s) if s.success() && output.is_file() => Ok(warnings),
            status => {
                let tail = log.tail();
                match log.causes(recipe.causes).into_iter().next() {
                    Some((cause, line)) => Err(Outcome::Lacks(cause, line)),
                    None => Err(Outcome::Failed(format!(
                        "{} stopped ({}) without an index. Its last output:\n{tail}",
                        recipe.indexer,
                        status.map_or_else(|e| e.to_string(), |s| s.to_string())
                    ))),
                }
            }
        }
    }
}

enum Outcome {
    Cancelled,
    Failed(String),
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
}

impl Log {
    fn push(&mut self, line: String) {
        let line: String = line.chars().take(400).collect();
        if self.head.len() < 10_000 {
            self.head.push(line.clone());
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
    /// Each cause found, with the first line that shows it.
    fn causes(&self, causes: &'static [Cause]) -> Vec<(&'static Cause, String)> {
        causes
            .iter()
            .filter_map(|c| {
                let line = self.head.iter().chain(&self.lines).find(|l| l.to_lowercase().contains(c.text))?;
                Some((c, line.trim().to_owned()))
            })
            .collect()
    }
}

/// The directory holding `program`, on PATH or where its installer puts it.
fn find(program: &str, homes: &[&str], path: &std::ffi::OsStr) -> Option<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    std::env::split_paths(path)
        .chain(homes.iter().filter_map(|h| Some(home.as_ref()?.join(h))))
        .find(|dir| dir.join(program).is_file())
}

/// Resident memory of a process group in bytes, from ps on Linux and macOS.
fn resident(group: i32) -> u64 {
    // The daemon may run with an empty PATH. A bound that cannot measure
    // would never stop anything.
    let Ok(out) = std::process::Command::new("/bin/ps")
        .args(["-A", "-o", "pgid=,rss="])
        .stderr(Stdio::null())
        .output()
    else {
        return 0;
    };
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let pgid: i32 = fields.next()?.parse().ok()?;
            let rss: u64 = fields.next()?.parse().ok()?;
            (pgid == group).then_some(rss << 10)
        })
        .sum()
}

fn kill(group: i32) {
    // SAFETY: a negative pid names the group the indexer leads.
    unsafe {
        libc::kill(-group, libc::SIGKILL);
    }
}

struct Group(Option<i32>);
impl Drop for Group {
    fn drop(&mut self) {
        if let Some(group) = self.0 {
            kill(group);
        }
    }
}
