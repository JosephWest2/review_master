//! Only plumbing builtins, never a shell, checkout, diff driver or filter.
//! Git supplies cancellable access to packs, refs (including reftable) and
//! the index. Gitoxide decodes objects, hashes content and computes diffs.
use super::*;
use anyhow::{anyhow, bail};
use std::{
    io::Seek,
    os::unix::{ffi::OsStringExt, process::CommandExt},
    process::{Command, Stdio},
    sync::{OnceLock, mpsc},
    thread,
};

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
            .context("Git missing from PATH (need Git 2.36 or later)")?;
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
            "found Git {version}, need Git 2.36 or later"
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
            ensure!(bytes.len() <= limit, "git output limit exceeded");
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
        ensure!(input.len() <= MAX_OUTPUT, "git input too large");
        let budget = self.reader.budgets.bytes - self.bytes;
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
            .spawn()?;
        let mut stderr = child.stderr.take().unwrap();
        let (errors, diagnostics) = mpsc::sync_channel(1);
        let output = child.stdout.take().unwrap();
        let (tx, rx) = mpsc::sync_channel(1);
        let mut reaped = false;
        let result = (|| {
            thread::Builder::new().spawn(move || {
                let mut message = Vec::new();
                let _ = stderr.by_ref().take(4096).read_to_end(&mut message);
                let _ = std::io::copy(&mut stderr, &mut std::io::sink());
                let _ = errors.send(message);
            })?;
            thread::Builder::new().spawn(move || {
                let _ = tx.send(read(output, budget));
            })?;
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
                        let message = String::from_utf8_lossy(&message)
                            .replace(self.reader.root.to_string_lossy().as_ref(), "<repository>");
                        bail!("git exited with {status}: {}", diagnostic(message.trim()));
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
    fn stderr_is_bounded_and_redacted() {
        let tmp = tempfile::tempdir().unwrap();
        let reader = Reader::new(
            tmp.path(),
            Arc::new(DirectoryStore::new(tmp.path()).unwrap()),
        )
        .unwrap();
        let mut cmd = Command::new("sh");
        cmd.args([
            "-c",
            r#"printf 'fatal: problem at %s %100000s' "$1" x >&2; exit 1"#,
            "test",
        ])
        .arg(&reader.root);
        let message = reader
            .operation()
            .run(cmd, &[], 10)
            .unwrap_err()
            .to_string();
        assert!(
            message.contains("fatal: problem")
                && !message.contains(reader.root.to_str().unwrap())
                && message.len() < 5000,
            "{message}"
        );
    }
}
