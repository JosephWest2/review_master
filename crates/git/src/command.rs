//! Only plumbing builtins, never a shell, checkout, diff driver or filter.
//! Git supplies cancellable access to packs, refs (including reftable) and
//! the index. Gitoxide decodes objects, hashes content and computes diffs.
use super::*;
use anyhow::anyhow;
use rvw_core as core;
use std::{
    io::Seek,
    os::unix::{ffi::OsStringExt, process::CommandExt},
    process::{Command, Stdio},
    sync::{OnceLock, mpsc},
    thread,
};

/// What a command that wrote more than its limit says.
pub(super) const TOO_LONG: &str = "git output limit exceeded";

/// A Git command that failed. Git's own text can quote any file that the
/// repository's configuration includes, so it stops here: only the reasons
/// written below go further.
#[derive(Debug)]
pub(super) struct Failure {
    status: std::process::ExitStatus,
    reason: Option<String>,
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "git exited with {}", self.status)?;
        match &self.reason {
            Some(reason) => write!(f, ": {reason}"),
            None => Ok(()),
        }
    }
}

impl std::error::Error for Failure {}

pub(super) const NO_BLOB: &str = "the file is not in that revision.";

/// The reason when Git gave none that is known here. It helps when a repository does
/// not open. A read of its objects can fail in one that `git status` finds healthy.
const UNCLEAR: &str =
    "something in it or in its Git configuration is not valid. Run git status there to see what.";

/// Why Git failed, in words for a person.
pub(super) fn said(error: &anyhow::Error) -> Option<&str> {
    error.downcast_ref::<Failure>()?.reason.as_deref()
}

/// Git or a thread that reads from it could not be started. The system's error follows.
const NOT_STARTED: &str = "Git could not be started";

/// The answer when a read stopped for a reason that is not in what Git said.
pub(super) fn stopped(error: &anyhow::Error) -> Option<core::Error> {
    if exhausted(error) {
        return Some(core::Error::Descriptors);
    }
    if let Some(refusal) = refusal(error) {
        return Some(core::Error::Invalid(diagnostic(&refusal.to_string())));
    }
    let cause = error.root_cause().to_string();
    if error.chain().any(|e| e.to_string() == NOT_STARTED) {
        let message = format!("{NOT_STARTED}: {cause}.");
        return Some(core::Error::Invalid(message));
    }
    // Only our own words, never a name that holds them.
    let late = [
        "git timed out",
        "repository operation timed out",
        "timed out while hashing",
    ];
    late.iter().any(|late| cause.starts_with(late)).then(|| {
        let message = "Git timed out. Try again, or raise git.timeout_ms for a large repository.";
        core::Error::Invalid(message.into())
    })
}

/// The answer when a repository cannot be read: the reason where it is known. Else it is
/// `otherwise`, and the errors go to the daemon's log.
pub fn unreadable(error: &anyhow::Error, otherwise: &str) -> core::Error {
    stopped(error).unwrap_or_else(|| {
        core::Error::Invalid(
            if let Some(reason) = said(error).filter(|r| *r != UNCLEAR) {
                format!("Git cannot read the repository: {reason}")
            } else {
                // eprintln! panics when the log cannot be written.
                let chain = diagnostic(&format!("{error:#}"));
                let _ = writeln!(std::io::stderr(), "{otherwise} ({chain})");
                otherwise.into()
            },
        )
    })
}

/// What a person can do about Git's message, which is in English because the
/// environment names no locale. A quoted value can hold any text, so compare
/// the start or end of a line. Then one can at worst select a wrong reason.
fn reason(message: &str, common: Option<&Path>) -> Option<String> {
    let line = |start: &str| message.lines().find_map(|l| l.strip_prefix(start));
    // The longer text means that the whole system has too many, not this process.
    if message
        .lines()
        .any(|l| l.ends_with("Too many open files") || l.ends_with("Too many open files in system"))
    {
        return Some("Too many open files".into());
    }
    if line("error: unable to resolve config blob").is_some() {
        return Some(NO_BLOB.into());
    }
    // Git before 2.45 tries to, which is not allowed here, and says that first.
    if line("fatal: could not fetch ").is_some_and(|l| l.ends_with(" from promisor remote")) {
        return Some("some of its objects were not downloaded, because it is a partial clone. Run git fetch --refetch --no-filter there to get them all.".into());
    }
    let fatal = line("fatal: ")?;
    let starts = |starts: &[&str]| starts.iter().any(|s| fatal.starts_with(s));
    let reason = if starts(&["detected dubious ownership", "unsafe repository"]) {
        // The second is the wording of older Git.
        "it belongs to another user. Open a clone of your own or change its owner. Review Master does not use Git's safe.directory setting."
    } else if starts(&["failed to expand user dir"])
        || line("error: could not expand include path").is_some()
    {
        // Git has no HOME here, so git status may find nothing wrong.
        "a path in its Git configuration starts with ~, which Review Master does not expand. Write the whole path there."
    } else if starts(&["unknown repository extension"]) {
        return Some(format!(
            "it uses {}, which this Git does not support. Update Git.",
            extensions(message)
        ));
    } else if starts(&["repo version is 0, but v1-only extension"]) {
        return Some(format!(
            "it uses {}, which needs core.repositoryFormatVersion 1 in its Git configuration.",
            extensions(message)
        ));
    } else if starts(&["Expected git repo version"]) {
        "it uses a repository format that this Git does not support. Update Git."
    } else if let Some((n, file)) = fatal
        .strip_prefix("bad config line ")
        .and_then(|rest| rest.split_once(" in file "))
        .and_then(|(n, file)| Some((n.parse::<u32>().ok()?, own_settings(file, common)?)))
    {
        return Some(format!("line {n} of {file} is not valid."));
    } else if fatal.ends_with(": Permission denied") {
        "one of the files it needs cannot be read. Check their permissions."
    } else if line("error: index uses ").is_some() || line("error: bad index version ").is_some() {
        "its index needs a newer Git. Update Git."
    } else if starts(&["index file corrupt", "unordered stage entries"])
        || fatal.ends_with("index file smaller than expected")
        // Of a split index.
        || fatal.ends_with("index file open failed: No such file or directory")
    {
        "its index is damaged. Move away the file that git rev-parse --git-path index names, and run git reset there to build a new one. Your files stay as they are, but nothing is staged and a merge in progress ends."
    } else if starts(&["not a git repository"]) {
        "Git does not accept its HEAD, objects or refs."
    } else {
        UNCLEAR
    };
    Some(reason.into())
}

/// The name of a repository's own configuration file. The name of an included
/// file may come from another file, so it is not told.
fn own_settings(file: &str, common: Option<&Path>) -> Option<String> {
    let names = ["config", "config.worktree"];
    let relative = file.strip_prefix(".git/").or(file.strip_prefix("./"));
    if relative.is_some_and(|name| names.contains(&name)) {
        return Some(format!("its {}", file.trim_start_matches("./")));
    }
    // In a linked worktree Git gives the whole path.
    let (directory, name) = file.rsplit_once('/')?;
    let (directory, common) = (Path::new(directory), common?);
    let own = directory == common || directory.parent() == Some(common.join("worktrees").as_path());
    (own && names.contains(&name)).then(|| diagnostic(file))
}

/// The names Git lists below its message. They are keys, never values.
fn extensions(message: &str) -> String {
    let names: Vec<_> = message
        .lines()
        .filter_map(|l| l.strip_prefix('\t'))
        .filter(|n| n.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'))
        .collect();
    match names[..] {
        [] => "a repository extension".into(),
        [name] => format!("the repository extension {name}"),
        _ => format!("the repository extensions {}", names.join(", ")),
    }
}

impl Operation<'_> {
    fn installation(&mut self) -> Result<&'static (PathBuf, bool)> {
        static GIT: OnceLock<(PathBuf, bool)> = OnceLock::new();
        if let Some(git) = GIT.get() {
            ensure!(
                !git.0.starts_with(&self.reader.root),
                "Git executable inside repository"
            );
            return Ok(git);
        }
        let executable = std::env::var_os("PATH")
            .and_then(|path| {
                std::env::split_paths(&path)
                    .filter(|p| p.is_absolute())
                    .filter_map(|p| p.join("git").canonicalize().ok())
                    .find(|p| p.is_file() && !p.starts_with(&self.reader.root))
            })
            .ok_or_else(|| Refusal("Git missing from PATH (need Git 2.36 or later)".into()))?;
        let mut probe = Command::new(&executable);
        probe.env_clear().current_dir("/").arg("--version");
        let output = String::from_utf8(
            self.run(probe, &[], 512)
                .context("cannot run Git (need Git 2.36 or later)")?,
        )?;
        let version = output.split_whitespace().nth(2).unwrap_or("unknown");
        let mut parts = version.split('.').map(|s| s.parse::<u32>().unwrap_or(0));
        let pair = (parts.next().unwrap_or(0), parts.next().unwrap_or(0));
        ensure!(
            pair >= (2, 36),
            Refusal(format!("found Git {version}, need Git 2.36 or later"))
        );
        Ok(GIT.get_or_init(|| (executable, pair >= (2, 45))))
    }

    // Query only the user's path setting, away from the repository. Never
    // import the user's config into a command that operates on the source.
    pub(super) fn excludes(&mut self) -> Result<std::ffi::OsString> {
        let mut cmd = Command::new(&self.installation()?.0);
        cmd.current_dir("/")
            .env_clear()
            .env("GIT_CONFIG_NOSYSTEM", "1");
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute());
        let xdg = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute());
        if let Some(p) = &home {
            cmd.env("HOME", p);
        }
        if let Some(p) = &xdg {
            cmd.env("XDG_CONFIG_HOME", p);
        }
        let default = xdg
            .or_else(|| home.map(|p| p.join(".config")))
            .map_or_else(|| PathBuf::from("/dev/null"), |p| p.join("git/ignore"));
        cmd.args(["--no-pager", "config", "-z", "--path", "--default"])
            .arg(default)
            .args(["--get", "core.excludesFile"]);
        let mut path = self.run(cmd, &[], 4097)?;
        ensure!(path.pop() == Some(0), "invalid global excludes path");
        let mut setting = std::ffi::OsString::from("core.excludesFile=");
        setting.push(std::ffi::OsString::from_vec(path));
        Ok(setting)
    }

    pub(super) fn command(&mut self) -> Result<Command> {
        let (executable, no_lazy_fetch) = self.installation()?;
        let mut cmd = Command::new(executable);
        if *no_lazy_fetch {
            cmd.arg("--no-lazy-fetch");
        }
        cmd.current_dir(&self.reader.root)
            .env_clear()
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_ALLOW_PROTOCOL", "")
            .env(
                "GIT_CEILING_DIRECTORIES",
                self.reader.root.parent().unwrap_or(&self.reader.root),
            )
            .env("GIT_ATTR_NOSYSTEM", "1")
            .args([
                "--no-pager",
                "--no-optional-locks",
                "--no-replace-objects",
                "-c",
                "core.hooksPath=/dev/null",
                "-c",
                "core.fsmonitor=false",
                "-c",
                "core.attributesFile=/dev/null",
                "-c",
                "core.excludesFile=/dev/null",
                "-c",
                "core.logAllRefUpdates=false",
                "-c",
                "credential.helper=",
                "-c",
                "protocol.allow=never",
                "-c",
                "gc.auto=0",
                "-c",
                "maintenance.auto=false",
            ]);
        Ok(cmd)
    }

    pub(super) fn git(&mut self, args: &[&str], input: &[u8], limit: usize) -> Result<Vec<u8>> {
        let mut command = self.command()?;
        command.args(args);
        self.run(command, input, limit)
            .with_context(|| format!("git {} failed", args[0]))
    }

    pub(super) fn text(&mut self, args: &[&str]) -> Result<String> {
        Ok(String::from_utf8(self.git(args, &[], 4096)?)?
            .trim_end()
            .to_owned())
    }

    pub(super) fn run(&mut self, cmd: Command, input: &[u8], limit: usize) -> Result<Vec<u8>> {
        self.run_with(cmd, input, move |output, budget| {
            let limit = limit.min(budget);
            let mut bytes = Vec::new();
            output.take(limit as u64 + 1).read_to_end(&mut bytes)?;
            ensure!(bytes.len() <= limit, TOO_LONG);
            Ok((bytes.len(), bytes))
        })
    }

    pub(super) fn run_with<T: Send + 'static>(
        &mut self,
        mut cmd: Command,
        input: &[u8],
        read: impl FnOnce(std::process::ChildStdout, usize) -> Result<(usize, T)> + Send + 'static,
    ) -> Result<T> {
        self.check()?;
        let limit = self.reader.budgets.listing();
        ensure!(input.len() <= limit, "git input too large");
        let budget = self.room - self.bytes;
        let _permit = Permit::acquire(self.deadline)?;
        if input.is_empty() {
            cmd.stdin(Stdio::null());
        } else {
            // An anonymous file avoids a writer blocked on a full stdin pipe.
            let mut file = tempfile::tempfile()?;
            file.write_all(input)?;
            file.rewind()?;
            cmd.stdin(file);
        }
        let mut child = cmd
            .process_group(0)
            .stderr(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .context(NOT_STARTED)?;
        let mut stderr = child.stderr.take().unwrap();
        let (errors, diagnostics) = mpsc::sync_channel(1);
        let output = child.stdout.take().unwrap();
        let (tx, rx) = mpsc::sync_channel(1);
        let mut reaped = false;
        let result = (|| {
            thread::Builder::new()
                .spawn(move || {
                    let mut message = Vec::new();
                    let _ = stderr.by_ref().take(4096).read_to_end(&mut message);
                    let _ = std::io::copy(&mut stderr, &mut std::io::sink());
                    let _ = errors.send(message);
                })
                .context(NOT_STARTED)?;
            thread::Builder::new()
                .spawn(move || {
                    let _ = tx.send(read(output, budget));
                })
                .context(NOT_STARTED)?;
            let (count, value) = rx
                .recv_timeout(self.deadline.saturating_duration_since(Instant::now()))
                .map_err(|_| anyhow!("git timed out"))??;
            let message = diagnostics
                .recv_timeout(self.deadline.saturating_duration_since(Instant::now()))
                .map_err(|_| anyhow!("git timed out"))?;
            // stdout can close before the process exits.
            loop {
                self.check()?;
                if let Some(status) = child.try_wait()? {
                    reaped = true;
                    if !status.success() {
                        let common = match &self.reader.link {
                            Some(repository::Link::Worktree(common)) => Some(common.as_path()),
                            _ => None,
                        };
                        let reason = reason(&String::from_utf8_lossy(&message), common);
                        return Err(Failure { status, reason }.into());
                    }
                    break;
                }
                thread::sleep(Duration::from_millis(1));
            }
            self.charge(count)?;
            Ok(value)
        })();
        if result.is_err() {
            // Always reap, including on early output rejection and read errors.
            use rustix::process::{Pid, Signal, kill_process_group};
            if !reaped {
                let _ = kill_process_group(Pid::from_child(&child), Signal::KILL);
                let _ = child.kill();
            }
            let _ = child.wait();
        }
        result
    }
}

// The daemon accounts for both ends of pipes, stdin and spawn bookkeeping.
// Acquire before opening even the anonymous input file. Library-only readers
// without a daemon have no socket budget to share.
struct Pool {
    free: std::sync::Mutex<usize>,
    ready: std::sync::Condvar,
}
static POOL: OnceLock<Pool> = OnceLock::new();
pub fn limit_children(count: usize) {
    POOL.get_or_init(|| Pool {
        free: std::sync::Mutex::new(count.max(1)),
        ready: Default::default(),
    });
}
struct Permit(&'static Pool);
impl Permit {
    fn acquire(deadline: Instant) -> Result<Option<Self>> {
        let Some(pool) = POOL.get() else {
            return Ok(None);
        };
        let (mut free, _) = pool
            .ready
            .wait_timeout_while(
                pool.free.lock().unwrap(),
                deadline.saturating_duration_since(Instant::now()),
                |n| *n == 0,
            )
            .unwrap();
        ensure!(*free > 0, "git timed out waiting for a child slot");
        *free -= 1;
        Ok(Some(Self(pool)))
    }
}
impl Drop for Permit {
    fn drop(&mut self) {
        *self.0.free.lock().unwrap() += 1;
        self.0.ready.notify_one();
    }
}

pub fn exhausted(error: &anyhow::Error) -> bool {
    error.chain().any(|cause| {
        cause
            .downcast_ref::<std::io::Error>()
            .is_some_and(|e| matches!(e.raw_os_error(), Some(23 | 24)))
            || cause.to_string().contains("Too many open files")
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn blocked_child_is_killed_and_reaped() {
        let tmp = tempfile::tempdir().unwrap();
        let pid = tmp.path().join("pid");
        let reader = Reader::new(
            tmp.path(),
            Arc::new(DirectoryStore::new(tmp.path()).unwrap()),
        )
        .unwrap()
        .with_timeout(Duration::from_millis(300));
        let mut cmd = Command::new("sh");
        cmd.args(["-c", "echo $$ > \"$1\"; exec sleep 30", "test"])
            .arg(&pid);
        let start = Instant::now();
        assert!(
            reader
                .operation()
                .run(cmd, &[], 10)
                .unwrap_err()
                .to_string()
                .contains("timed out")
        );
        assert!(start.elapsed() < Duration::from_secs(3));
        assert!(
            !Command::new("kill")
                .args(["-0", fs::read_to_string(pid).unwrap().trim()])
                .output()
                .unwrap()
                .status
                .success()
        );
    }
    #[test]
    fn timeout_kills_descendants_holding_the_output_pipe() {
        let tmp = tempfile::tempdir().unwrap();
        let marker = tmp.path().join("survived");
        let reader = Reader::new(
            tmp.path(),
            Arc::new(DirectoryStore::new(tmp.path()).unwrap()),
        )
        .unwrap()
        .with_timeout(Duration::from_millis(300));
        let mut cmd = Command::new("sh");
        cmd.args(["-c", r#"(sleep 0.6; touch "$1") & wait"#, "test"])
            .arg(&marker);
        assert!(
            reader
                .operation()
                .run(cmd, &[], 10)
                .unwrap_err()
                .to_string()
                .contains("timed out")
        );
        thread::sleep(Duration::from_millis(500));
        assert!(!marker.exists());
    }

    #[test]
    fn a_command_that_did_not_start_says_so() {
        let tmp = tempfile::tempdir().unwrap();
        let store = Arc::new(DirectoryStore::new(tmp.path()).unwrap());
        let reader = Reader::new(tmp.path(), store).unwrap();
        let missing = Command::new(tmp.path().join("missing"));
        let error = reader.operation().run(missing, &[], 10).unwrap_err();
        let error = error.context("missing local commit main");
        let answer = unreadable(&error, "otherwise").to_string();
        assert!(
            answer.contains("could not be started: No such file"),
            "{answer}"
        );
        // A name in another error is not the reason.
        let named = anyhow!("Cannot read git timed out.txt");
        assert_eq!(unreadable(&named, "otherwise").to_string(), "otherwise");
    }

    #[test]
    fn only_known_reasons_leave_a_failed_command() {
        let tmp = tempfile::tempdir().unwrap();
        let mut reader = Reader::new(
            tmp.path(),
            Arc::new(DirectoryStore::new(tmp.path()).unwrap()),
        )
        .unwrap();
        reader.link = Some(repository::Link::Worktree("/repo/.git".into()));
        // The texts of Git 2.36 and 2.43, some with a value from an included file.
        for (text, expected) in [
            (
                "fatal: invalid mode for object creation: SECRET",
                "Run git status",
            ),
            ("fatal: bad zlib compression level SECRET", "Run git status"),
            (
                "fatal: bad config line 1 in file SECRET/.git/config",
                "Run git status",
            ),
            (
                "fatal: bad config line 7 in file .git/config",
                "line 7 of its .git/config",
            ),
            (
                "fatal: failed to expand user dir in: '~SECRET/x'",
                "Write the whole path",
            ),
            (
                "error: could not expand include path '~SECRET'\nfatal: bad config line 7 in file .git/config",
                "Write the whole path",
            ),
            (
                "fatal: unsafe repository ('/SECRET' is owned by someone else)",
                "belongs to another user",
            ),
            (
                "fatal: Expected git repo version <= 1, found 99",
                "Update Git",
            ),
            (
                "fatal: unknown repository extensions found:\n\tone\n\ttwo\n\tnot SECRET",
                "extensions one, two, which this Git does not support",
            ),
            (
                "fatal: repo version is 0, but v1-only extension found:\n\tobjectformat",
                "extension objectformat, which needs core.repositoryFormatVersion 1",
            ),
            (
                "fatal: bad config line 7 in file ./config.worktree",
                "line 7 of its config.worktree",
            ),
            (
                "fatal: bad config line 7 in file /repo/.git/worktrees/w/config.worktree",
                "line 7 of /repo/.git/worktrees/w/config.worktree",
            ),
            (
                "fatal: bad config line 7 in file /repo/.git/SECRET",
                "Run git status",
            ),
            (
                "fatal: not a git repository: SECRET",
                "HEAD, objects or refs",
            ),
            (
                "error: bad index version 9\nfatal: index file corrupt",
                "Update Git",
            ),
            ("fatal: index file corrupt", "index is damaged"),
            (
                "fatal: unordered stage entries for 'SECRET'",
                "index is damaged",
            ),
            (
                "fatal: .git/sharedindex.0: index file open failed: No such file or directory",
                "index is damaged",
            ),
            (
                "fatal: .git/index: index file open failed: Permission denied",
                "Check their permissions",
            ),
            (
                "error: index uses SECR extension, which we do not understand\nfatal: index file corrupt",
                "Update Git",
            ),
            (
                "fatal: .git/index: index file smaller than expected",
                "index is damaged",
            ),
            (
                "fatal: unable to access 'SECRET': Permission denied",
                "Check their permissions",
            ),
            (
                "fatal: unable to access 'SECRET': Too many open files in system",
                "Too many open files",
            ),
            (
                "fatal: transport 'SECRET' not allowed\nfatal: could not fetch SECRET from promisor remote",
                "partial clone. Run git fetch --refetch --no-filter",
            ),
            ("SECRET", "git exited"),
        ] {
            let mut cmd = Command::new("sh");
            cmd.args(["-c", r#"printf '%s\n%100000s' "$1" x >&2; exit 1"#, "test"])
                .arg(text);
            let error = reader.operation().run(cmd, &[], 10).unwrap_err();
            let message = format!("{error:#}");
            assert!(
                message.contains(expected) && !message.contains("SECR"),
                "{text}: {message}"
            );
        }
    }
}
