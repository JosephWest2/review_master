//! Serialise the lifecycle from the first version check through readiness.
use std::{
    env, fs, os::unix::process::CommandExt, path::Path, process::Stdio, thread, time::Duration,
};

use anyhow::{Context, Error, Result, anyhow, bail, ensure};
use rvw_server::Store;
use tokio::{
    io::AsyncWriteExt,
    net::UnixListener,
    signal::unix::{SignalKind, signal},
    sync::oneshot,
    time::{sleep, timeout},
};

use crate::{
    control::{self, Build},
    data,
    log::{self, Log},
};

/// Longer than the 5 s that the daemon waits for a lock on the database, so that
/// it can usually say itself what held it up. See `late` for when it cannot.
pub const START: Duration = Duration::from_secs(10);

/// What the log has before the reason that the daemon ended.
const FAILED: &str = "rvw serve: ";

pub async fn stop() -> Result<()> {
    let dir = data::directory()?;
    let _lock = data::startup_lock(&dir)?;
    control::running(&dir.join("daemon.sock"), None).await?;
    Ok(())
}

pub async fn ensure_running() -> Result<()> {
    start(None).await
}

pub async fn start(repair: Option<u16>) -> Result<()> {
    let dir = data::directory()?;
    let mut build = Build::current()?;
    let lock = data::startup_lock(&dir)?;
    data::ensure_token(&dir)?;
    let socket = dir.join("daemon.sock");
    build.repair = repair;
    if control::running(&socket, Some(&build)).await? {
        return Ok(());
    }

    let port = build.port(&dir)?;
    let log = dir.join("daemon.log");
    // The daemon could not say this itself.
    data::using("write", &log, log::open(&log))?;
    let before = fs::metadata(&log).map_or(0, |file| file.len() as usize);
    let mut command = crate::daemon_command(control::program()?);
    command
        .args(["serve", "--detached"])
        .env("RVW_START_PORT", port.to_string())
        .current_dir(&dir)
        // The child keeps the lock until it binds, even if the launcher dies.
        .stdin(lock.try_clone()?)
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    // SAFETY: setsid is async-signal-safe and the only call before exec.
    unsafe { command.pre_exec(|| rustix::process::setsid().map(|_| ()).map_err(Into::into)) };
    let mut child = command.spawn().context("starting rvw serve")?;
    let ready = timeout(START, async {
        loop {
            if let Some(status) = child.try_wait()? {
                match failure(&log, before) {
                    Some(reason) => bail!("rvw serve did not start. {reason}"),
                    None => bail!("rvw serve exited ({status}). See {}", log.display()),
                }
            }
            if control::running(&socket, Some(&build)).await? {
                return Ok(());
            }
            sleep(Duration::from_millis(10)).await;
        }
    })
    .await;
    if matches!(ready, Ok(Ok(()))) {
        // Long-lived launchers (such as the MCP shim) must reap their child.
        thread::spawn(move || child.wait());
    } else {
        let _ = child.kill();
        let _ = child.wait();
        // No daemon comes, so the window need not wait for one.
        let _ = fs::remove_file(dir.join(control::REPLACING));
    }
    ready.unwrap_or_else(|_| Err(late(&dir, &log)))
}

/// Why no daemon came in time. One that was slow to start was perhaps still
/// waiting for the database.
fn late(dir: &Path, log: &Path) -> Error {
    match Store::locked(&dir.join("reviews.sqlite")) {
        Some(reason) => anyhow!("rvw serve did not start. {reason}"),
        None => anyhow!("timed out starting rvw serve. See {}", log.display()),
    }
}

/// Why the daemon that just exited did not start, from what it added to its log.
fn failure(log: &Path, before: usize) -> Option<String> {
    let text = fs::read(log).ok()?;
    // The log starts again from nothing once it is full.
    let added = String::from_utf8_lossy(text.get(before..).unwrap_or(&text));
    let (_, reason) = added.rsplit_once(FAILED)?;
    Some(reason.trim_end().to_owned())
}

fn connection_budget() -> Result<usize> {
    use rustix::process::{Resource::Nofile, getrlimit, setrlimit};
    // macOS can report an unlimited hard limit but reject values above
    // kern.maxfilesperproc. Try progressively smaller raises in that case.
    let mut limit = getrlimit(Nofile);
    let current = limit.current.unwrap_or(u64::MAX);
    let mut target = limit.maximum.unwrap_or(65536);
    while target > current {
        limit.current = Some(target);
        if setrlimit(Nofile, limit).is_ok() {
            break;
        }
        target /= 2;
    }
    let files = getrlimit(Nofile).current.unwrap_or(u64::MAX);
    ensure!(
        files >= 80,
        "rvw serve needs at least 80 open files (limit is {files}). Raise the file limit before starting the daemon"
    );
    // Budget for the runtime, listeners, SQLite, Git pipes and launch file
    // even with every handshake and both HTTP transports occupied.
    Ok(files as usize - 32 - control::HANDSHAKES - control::QUEUE)
}

fn connection_limits(
    available: usize,
    settings: &rvw_server::settings::Snapshot,
) -> rvw_server::Limits {
    let short = settings.number("server.short_commands");
    // Per simultaneous spawn: stdin, two pipes, exec error pipe,
    // worktree directory and transient file opens.
    let children = ((available - short) / 20).clamp(1, 32);
    rvw_server::limit_children(children);
    let slots = available - short - children * 10;
    let public = (slots / 2).min(settings.number("server.connections"));
    rvw_server::Limits {
        public,
        short,
        waits: (slots - public).min(settings.number("server.waits")),
    }
}

pub async fn serve(detached: bool) -> Result<()> {
    // SAFETY: the CLI uses a current-thread runtime. No log or service
    // workers have been started yet.
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    unsafe {
        rvw_server::navigation::limit_idle_memory();
    }
    let dir = data::directory()?;
    if !detached {
        return run(&dir, false, Build::own()?).await;
    }
    let log = Log::start(&dir)?;
    let result = async {
        let mut build = Build::own()?;
        build.port = env::var("RVW_START_PORT")?.parse::<u16>()?.into();
        run(&dir, true, build).await
    }
    .await;
    if let Err(error) = &result {
        note!("{FAILED}{error:#}");
    }
    log.finish()?;
    result
}

async fn run(dir: &Path, detached: bool, build: Build) -> Result<()> {
    let available = connection_budget()?;
    let socket = dir.join("daemon.sock");
    let lock = if detached {
        data::inherited_lock(dir)?
    } else {
        let lock = data::startup_lock(dir)?;
        data::ensure_token(dir)?;
        ensure!(
            !control::running(&socket, Some(&build)).await?,
            "rvw is already running (use rvw stop to stop it)"
        );
        lock
    };

    let mut interrupt = signal(SignalKind::interrupt())?;
    let mut terminate = signal(SignalKind::terminate())?;
    let port = build.port(dir)?;
    let http = rvw_server::bind(port)
        .await
        .with_context(|| control::port_error(port))?;
    let address = http.local_addr()?;
    let api = rvw_server::Api::configured(
        dir,
        data::config_dir()?,
        address.port(),
        fs::read_to_string(dir.join("token"))?,
    )
    .await?;
    let limits = connection_limits(available, &api.settings());
    if socket.try_exists()? {
        fs::remove_file(&socket)?;
    }
    // A crash may have left an unredeemable launch file behind.
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        let name = path.file_name().unwrap().to_string_lossy();
        if name.starts_with("pair-") && name.ends_with(".html") {
            fs::remove_file(path)?;
        }
    }
    let control = UnixListener::bind(&socket)?;
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(&socket, fs::Permissions::from_mode(0o600))?;
    // The window looks for this and then connects, so it goes after the socket is there.
    let _ = fs::remove_file(dir.join(control::REPLACING));
    drop(lock);
    note!("Review Master listening at http://{address}");

    let (shutdown, receiver) = oneshot::channel();
    let (private, commands) = tokio::sync::mpsc::channel(control::QUEUE);
    let server = rvw_server::serve(http, api.clone(), limits, commands, async move {
        let _ = receiver.await;
    });
    tokio::pin!(server);
    let stopping = tokio::select! {
        result = &mut server => {
            fs::remove_file(socket)?;
            return result;
        }
        _ = interrupt.recv() => Ok(None),
        _ = terminate.recv() => Ok(None),
        result = control::wait_for_stop(&control, build.greeting(address.port()), api.clone(), private) => result.map(Some),
    };
    let _ = shutdown.send(());
    // Allow requests to finish, but a stalled HTTP peer cannot block a restart.
    let drained = timeout(Duration::from_secs(3), async {
        let result = server.await;
        api.shutdown().await;
        result
    })
    .await;
    fs::remove_file(socket)?;
    match drained {
        Ok(result) => result?,
        Err(_) => note!("Timed out draining HTTP connections and closing the store"),
    }
    if let Some(mut stream) = stopping? {
        note!("Stopping at the request of another rvw command");
        stream.write_all(b".\n").await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::control::TIMEOUT;
    use tokio::{
        io::{AsyncBufReadExt, BufReader},
        net::UnixStream,
    };

    async fn ready(socket: &Path) -> Result<String> {
        timeout(TIMEOUT, async {
            while !socket.exists() {
                tokio::task::yield_now().await;
            }
            let mut line = String::new();
            let stream = UnixStream::connect(socket).await?;
            BufReader::new(stream).read_line(&mut line).await?;
            Ok(line)
        })
        .await?
    }

    #[test]
    fn the_reason_is_from_this_start() {
        let log = tempfile::NamedTempFile::new().unwrap();
        let earlier = format!("{FAILED}an earlier reason\n");
        fs::write(log.path(), &earlier).unwrap();
        assert_eq!(failure(log.path(), earlier.len()), None);
        fs::write(log.path(), format!("{earlier}{FAILED}this one\n")).unwrap();
        assert_eq!(
            failure(log.path(), earlier.len()).as_deref(),
            Some("this one")
        );
    }

    #[test]
    fn a_late_daemon_names_the_lock() {
        let dir = tempfile::tempdir().unwrap();
        let store = dir.path().join("reviews.sqlite");
        let text = || late(dir.path(), Path::new("daemon.log")).to_string();
        assert!(text().contains("timed out") && !store.exists());
        let holder = rusqlite::Connection::open(&store).unwrap();
        holder.execute_batch("BEGIN IMMEDIATE").unwrap();
        let reason = text();
        assert!(
            reason.contains("lock on") && reason.contains(store.to_str().unwrap()),
            "{reason}"
        );
        drop(holder);
        assert!(text().contains("timed out"));
    }

    // The clock is paused, so that no time passes.
    #[tokio::test(start_paused = true)]
    async fn a_program_that_never_answers_gets_the_time_of_a_start() -> Result<()> {
        let dir = tempfile::tempdir_in("/tmp")?;
        let (socket, hangs) = (dir.path().join("daemon.sock"), dir.path().join("rvw"));
        // This process may not have a program open that it starts.
        let script = r#"printf '#!/bin/sh\nexec sleep 60\n' > "$1" && chmod 755 "$1""#;
        let mut shell = std::process::Command::new("/bin/sh");
        ensure!(
            shell
                .args(["-c", script, "sh"])
                .arg(&hangs)
                .status()?
                .success()
        );
        let daemon = UnixListener::bind(&socket)?;
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = daemon.accept().await {
                let _ = stream.write_all(b"0.0.1+old.1\n").await;
            }
        });
        let mut build = Build::fixture("0.1.0", "new");
        build.program = Some(hangs);
        let begun = tokio::time::Instant::now();
        assert!(control::running(&socket, Some(&build)).await?);
        assert!(begun.elapsed() >= START);
        Ok(())
    }

    #[tokio::test]
    async fn occupied_replacement_port_keeps_the_previous_daemon() -> Result<()> {
        let dir = tempfile::tempdir_in("/tmp")?;
        let socket = dir.path().join("daemon.sock");
        let path = dir.path().to_owned();
        let old =
            tokio::spawn(async move { run(&path, false, Build::fixture("0.0.1", "old")).await });
        let greeting = ready(&socket).await?;
        let busy = rvw_server::bind(0).await?;
        let mut build = Build::fixture("0.1.0", "new");
        build.port = busy.local_addr()?.port().into();
        let error = control::running(&socket, Some(&build))
            .await
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("config set") && error.contains(&busy.local_addr()?.port().to_string())
        );
        assert_eq!(ready(&socket).await?, greeting);
        control::running(&socket, None).await?;
        old.await??;
        Ok(())
    }

    #[tokio::test]
    async fn replace_older_version_and_different_build_on_the_same_port() -> Result<()> {
        for version in ["0.0.1", "0.1.0"] {
            let dir = tempfile::tempdir_in("/tmp")?;
            let socket = dir.path().join("daemon.sock");
            // Run both real foreground servers, supplying only their identities.
            let start = |build| {
                let path = dir.path().to_owned();
                tokio::spawn(async move { run(&path, false, build).await })
            };
            // As on a full disk, the window cannot be told. The daemon is replaced all the same.
            fs::create_dir(dir.path().join(control::REPLACING))?;
            let old = start(Build::fixture(version, "before"));
            let greeting = ready(&socket).await?;
            let mut new = Build::fixture("0.1.0", "after");
            let port: u16 = greeting.trim_end().rsplit_once('.').unwrap().1.parse()?;
            new.port = port.into();
            let expected = new.greeting(port);
            let replacement = start(new);
            timeout(TIMEOUT, old).await???;
            assert_eq!(ready(&socket).await?, expected);

            for version in ["0.0.1", "0.1.0", "0.2.0"] {
                let compatible = Build::fixture(version, "after");
                assert!(control::running(&socket, Some(&compatible)).await?);
            }
            control::running(&socket, None).await?;
            replacement.await??;
            assert!(!socket.exists());
        }
        Ok(())
    }
}
