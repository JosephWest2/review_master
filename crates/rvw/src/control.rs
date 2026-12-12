//! Permanent compatibility contract: the daemon greets with a SemVer line.
//! Build metadata carries the executable hash and bound port. Every future
//! CLI must be able to send "stop\n" and wait for ".\n" after listener
//! shutdown (the original scaffold sent "." followed by EOF).
use std::{env, fs::File, io, path::Path, sync::Arc, time::Duration};

use anyhow::{Context, Result, ensure};
use semver::Version;
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{UnixListener, UnixStream},
    sync::mpsc,
    task::JoinSet,
    time::timeout,
};

pub const HANDSHAKES: usize = 16;
pub const QUEUE: usize = 4;
pub const TIMEOUT: Duration = Duration::from_secs(5);

pub struct Build {
    version: Version,
    hash: String,
    pub port: u16,
}

impl Build {
    #[cfg(test)]
    pub fn fixture(version: &str, hash: &str) -> Self {
        Self {
            version: version.parse().unwrap(),
            hash: hash.into(),
            port: 0,
        }
    }

    pub fn current() -> Result<Self> {
        let port = match env::var("RVW_PORT") {
            Ok(value) => value
                .parse()
                .context("RVW_PORT must be a port number (0-65535)")?,
            Err(env::VarError::NotPresent) => crate::data::settings().number("server.port") as u16,
            Err(e) => return Err(e.into()),
        };
        let mut hasher = blake3::Hasher::new();
        hasher.update_reader(File::open(env::current_exe()?)?)?;
        Ok(Self {
            version: env!("CARGO_PKG_VERSION").parse()?,
            hash: hasher.finalize().to_string(),
            port,
        })
    }

    pub fn greeting(&self, bound_port: u16) -> String {
        format!("{}+{}.{bound_port}\n", self.version, self.hash)
    }

    fn can_reuse(&self, daemon: &Version) -> bool {
        use std::cmp::Ordering;
        match daemon.cmp_precedence(&self.version) {
            Ordering::Greater => true,
            Ordering::Less => false,
            Ordering::Equal => {
                daemon
                    .build
                    .as_str()
                    .rsplit_once('.')
                    .is_some_and(|(hash, port)| {
                        hash == self.hash && (self.port == 0 || port.parse() == Ok(self.port))
                    })
            }
        }
    }
}

// Hold the startup lock across this exchange. None requests an explicit stop.
pub async fn running(socket: &Path, desired: Option<&Build>) -> Result<bool> {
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
        let daemon = Version::parse(line(&mut stream).await?.trim_end())?;
        if desired.is_some_and(|build| build.can_reuse(&daemon)) {
            return Ok(true);
        }
        stream.write_all(b"stop\n").await?;
        ensure!(
            matches!(line(&mut stream).await?.as_str(), ".\n" | "."),
            "unexpected daemon response"
        );
        Ok(false)
    })
    .await
    .context("daemon did not respond")?
}

async fn line(stream: &mut UnixStream) -> io::Result<String> {
    let mut message = String::new();
    BufReader::new(stream.take(1024))
        .read_line(&mut message)
        .await?;
    Ok(message)
}

async fn handle(
    mut stream: UnixStream,
    greeting: Arc<str>,
    api: rvw_server::Api,
    private: mpsc::Sender<BufReader<UnixStream>>,
) -> Option<UnixStream> {
    // A disconnect or timeout affects only that connection.
    timeout(TIMEOUT, async {
        stream.write_all(greeting.as_bytes()).await.ok()?;
        let mut stream = BufReader::new(stream);
        let mut line = String::new();
        (&mut stream).take(1024).read_line(&mut line).await.ok()?;
        match line.as_str() {
            "stop\n" => Some(stream.into_inner()),
            "http\n" => {
                // Pass the reader along: the HTTP headers may already be buffered.
                let slot = private.reserve().await.ok()?;
                stream.write_all(b"ok\n").await.ok()?;
                slot.send(stream);
                None
            }
            request => {
                let command = request.strip_suffix('\n')?;
                let result = match command {
                    "sessions" => api.sessions().await,
                    "history" => api.history().await,
                    "revoke all" => api.revoke(None).await,
                    _ if command.starts_with("revoke ") => {
                        api.revoke(Some(command[7..].parse().ok()?)).await
                    }
                    _ => api.grant(command.strip_prefix("pair ")?),
                }
                .ok()?;
                stream
                    .write_all(format!("{result}\n").as_bytes())
                    .await
                    .ok()?;
                None
            }
        }
    })
    .await
    .ok()
    .flatten()
}

pub async fn wait_for_stop(
    listener: &UnixListener,
    greeting: String,
    api: rvw_server::Api,
    private: mpsc::Sender<BufReader<UnixStream>>,
) -> io::Result<UnixStream> {
    let greeting: Arc<str> = greeting.into();
    let mut clients = JoinSet::new();
    let mut retry = rvw_server::AcceptRetry::default();
    loop {
        tokio::select! {
            (stream,_) = retry.accept(||listener.accept()), if clients.len()<HANDSHAKES => {
                clients.spawn(handle(stream, greeting.clone(),api.clone(),private.clone()));
            }
            result = clients.join_next(), if !clients.is_empty() => {
                if let Some(Ok(Some(stream))) = result {
                    return Ok(stream);
                }
            }
        }
    }
}

async fn connect(dir: &Path) -> Result<(u16, UnixStream)> {
    let mut stream = UnixStream::connect(dir.join("daemon.sock")).await?;
    let greeting = line(&mut stream).await?;
    let port = greeting
        .trim_end()
        .rsplit_once('.')
        .context("Missing daemon port")?
        .1
        .parse()?;
    Ok((port, stream))
}

pub async fn http(dir: &Path) -> Result<(u16, UnixStream)> {
    timeout(TIMEOUT, async {
        let (port, mut stream) = connect(dir).await?;
        stream.write_all(b"http\n").await?;
        ensure!(
            line(&mut stream).await? == "ok\n",
            "Cannot start a private HTTP request"
        );
        Ok((port, stream))
    })
    .await?
}

pub async fn endpoint(dir: &Path, command: &str) -> Result<String> {
    timeout(TIMEOUT, async {
        let (_, mut stream) = connect(dir).await?;
        stream.write_all(format!("{command}\n").as_bytes()).await?;
        let mut response = String::new();
        BufReader::new(stream.take(2 << 20))
            .read_line(&mut response)
            .await?;
        ensure!(response.ends_with('\n'), "Incomplete control socket reply");
        Ok(response.trim_end().to_owned())
    })
    .await?
}
