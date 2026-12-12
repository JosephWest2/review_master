//! Only the launcher holds startup.lock, from the version check through readiness.
//! A private Unix socket keeps lifecycle messages off the browser's HTTP port.

use std::{
    env, fs, io,
    os::unix::process::CommandExt,
    path::Path,
    process::{Command, Stdio},
    time::Duration,
};

use anyhow::{Context, Result, bail, ensure};
use semver::Version;
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{UnixListener, UnixStream},
    time::{sleep, timeout},
};

use crate::data;

const VERSION: &str = env!("CARGO_PKG_VERSION");
const TIMEOUT: Duration = Duration::from_secs(5);

pub async fn ensure_running() -> Result<()> {
    let dir = data::directory()?;
    let _lock = data::startup_lock(&dir)?;
    data::ensure_token(&dir)?;
    let socket = dir.join("daemon.sock");
    if running(&socket).await? {
        return Ok(());
    }

    let mut command = Command::new(env::current_exe()?);
    command
        .args(["serve", "--detached"])
        .current_dir(&dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    // SAFETY: setsid is async-signal-safe and the only call before exec.
    unsafe { command.pre_exec(|| rustix::process::setsid().map(|_| ()).map_err(Into::into)) };
    let mut child = command.spawn().context("starting rvw serve")?;
    let ready = timeout(TIMEOUT, async {
        loop {
            if let Some(status) = child.try_wait()? {
                bail!(
                    "rvw serve exited ({status}). Check whether {} is in use or run rvw serve for details",
                    rvw_server::ADDRESS
                );
            }
            if running(&socket).await? {
                return Ok(());
            }
            sleep(Duration::from_millis(10)).await;
        }
    })
    .await;
    if !matches!(ready, Ok(Ok(()))) {
        let _ = child.kill();
        let _ = child.wait();
    }
    ready.context("timed out starting rvw serve")?
}

async fn running(socket: &Path) -> Result<bool> {
    timeout(TIMEOUT, async {
        let mut stream = match UnixStream::connect(socket).await {
            Ok(stream) => stream,
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
                ) =>
            {
                return Ok(false);
            }
            Err(e) => return Err(e.into()),
        };
        let mut version = String::new();
        BufReader::new(&mut stream).read_line(&mut version).await?;
        let daemon = Version::parse(version.trim())?;
        let cli = Version::parse(VERSION)?;
        if daemon.cmp_precedence(&cli).is_lt() {
            stream.write_all(b"stop\n").await?;
            // The old process acknowledges only after releasing the HTTP listener.
            ensure!(
                stream.read_u8().await? == b'.',
                "unexpected daemon response"
            );
            return Ok(false);
        }
        Ok(true)
    })
    .await
    .context("daemon did not respond")?
}

pub async fn serve(detached: bool) -> Result<()> {
    let dir = data::directory()?;
    let socket = dir.join("daemon.sock");
    let lock = if detached {
        None
    } else {
        let lock = data::startup_lock(&dir)?;
        ensure!(
            !running(&socket).await?,
            "rvw is already running at http://{}",
            rvw_server::ADDRESS
        );
        Some(lock)
    };

    data::ensure_token(&dir)?;
    let http = rvw_server::bind().await?;
    if socket.try_exists()? {
        fs::remove_file(&socket)?;
    }
    let control = UnixListener::bind(&socket)?;
    drop(lock);
    eprintln!("Review Master listening at http://{}", rvw_server::ADDRESS);

    let stopping = tokio::select! {
        result = rvw_server::serve(http) => return result,
        result = tokio::signal::ctrl_c() => { result?; None }
        stream = wait_for_stop(control) => Some(stream?),
    };
    fs::remove_file(socket)?;
    if let Some(mut stream) = stopping {
        stream.write_all(b".").await?;
    }
    Ok(())
}

async fn wait_for_stop(listener: UnixListener) -> Result<UnixStream> {
    loop {
        let (mut stream, _) = listener.accept().await?;
        let request = async {
            stream
                .write_all(concat!(env!("CARGO_PKG_VERSION"), "\n").as_bytes())
                .await?;
            let mut message = [0; 5];
            stream.read_exact(&mut message).await?;
            io::Result::Ok(message == *b"stop\n")
        };
        // An interrupted command must not take down the daemon.
        if matches!(timeout(TIMEOUT, request).await, Ok(Ok(true))) {
            return Ok(stream);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn only_an_older_daemon_is_asked_to_stop() -> Result<()> {
        for (version, replace) in [("0.0.1", true), (VERSION, false), ("999.0.0", false)] {
            let dir = tempfile::tempdir_in("/tmp")?;
            let socket = dir.path().join("daemon.sock");
            let listener = UnixListener::bind(&socket)?;
            let peer = async {
                let (mut stream, _) = listener.accept().await?;
                stream.write_all(format!("{version}\n").as_bytes()).await?;
                if replace {
                    let mut command = [0; 5];
                    stream.read_exact(&mut command).await?;
                    assert_eq!(&command, b"stop\n");
                    stream.write_all(b".").await?;
                } else {
                    assert_eq!(stream.read(&mut [0]).await?, 0);
                }
                Ok(())
            };
            let (ready, ()) = tokio::try_join!(running(&socket), peer)?;
            assert_eq!(ready, !replace);
        }
        Ok(())
    }
}
