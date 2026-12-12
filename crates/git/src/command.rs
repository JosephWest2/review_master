//! Only plumbing builtins, never a shell, checkout, diff driver or filter.
//! Git supplies cancellable access to packs, refs (including reftable) and
//! the index. Gitoxide decodes objects, hashes content and computes diffs.
use super::*;
use anyhow::{anyhow, bail};
use std::{
    io::{ErrorKind, Seek},
    process::{Command, Stdio},
    sync::mpsc,
    thread,
};

impl Operation<'_> {
    pub(super) fn command(&self) -> Command {
        // Use the installed Git from the daemon's absolute search path.
        // The child's environment and working directory must never select it.
        let executable = std::env::var_os("PATH")
            .and_then(|path| {
                std::env::split_paths(&path)
                    .filter(|p| p.is_absolute())
                    .map(|p| p.join("git"))
                    .filter_map(|p| p.canonicalize().ok())
                    .find(|p| p.is_file() && !p.starts_with(&self.reader.root))
            })
            .unwrap_or_else(|| PathBuf::from("/usr/bin/git"));
        let mut cmd = Command::new(executable);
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
                "--no-lazy-fetch",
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
        cmd
    }

    pub(super) fn git(&mut self, args: &[&str], input: &[u8], limit: usize) -> Result<Vec<u8>> {
        let mut command = self.command();
        command.args(args);
        self.run(command, input, limit)
            .with_context(|| format!("git {} failed", args[0]))
    }

    pub(super) fn text(&mut self, args: &[&str]) -> Result<String> {
        Ok(String::from_utf8(self.git(args, &[], 4096)?)?
            .trim_end()
            .to_owned())
    }

    pub(super) fn run(&mut self, mut cmd: Command, input: &[u8], limit: usize) -> Result<Vec<u8>> {
        self.check()?;
        ensure!(input.len() <= MAX_OUTPUT, "git input too large");
        let limit = limit.min(MAX_BYTES - self.bytes);
        if input.is_empty() {
            cmd.stdin(Stdio::null());
        } else {
            // An anonymous file avoids a writer blocked on a full stdin pipe.
            let mut file = tempfile::tempfile()?;
            file.write_all(input)?;
            file.rewind()?;
            cmd.stdin(file);
        }
        let mut child = cmd.stderr(Stdio::null()).stdout(Stdio::piped()).spawn()?;
        let output = child.stdout.take().unwrap();
        let (tx, rx) = mpsc::sync_channel(1);
        let result = (|| {
            thread::Builder::new().spawn(move || {
                let mut bytes = Vec::new();
                let read = output.take(limit as u64 + 1).read_to_end(&mut bytes);
                let _ = tx.send(read.map(|_| bytes));
            })?;
            let bytes = rx
                .recv_timeout(self.deadline.saturating_duration_since(Instant::now()))
                .map_err(|_| anyhow!("git timed out"))??;
            ensure!(bytes.len() <= limit, "git output limit exceeded");
            // stdout can close before the process exits.
            loop {
                self.check()?;
                if let Some(status) = child.try_wait()? {
                    if !status.success() {
                        bail!("git exited with {status}");
                    }
                    break;
                }
                thread::sleep(Duration::from_millis(1));
            }
            self.charge(bytes.len())?;
            Ok(bytes)
        })();
        if result.is_err() {
            // Always reap, including on early output rejection and read errors.
            if let Err(e) = child.kill()
                && e.kind() != ErrorKind::InvalidInput
            {
                return Err(e.into());
            }
            let _ = child.wait();
        }
        result
    }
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
}
