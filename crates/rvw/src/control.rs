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
    task::JoinSet,
    time::timeout,
};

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
            Err(env::VarError::NotPresent) => 4810,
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
) -> Option<UnixStream> {
    // A disconnect or timeout affects only that connection.
    timeout(TIMEOUT, async {
        stream.write_all(greeting.as_bytes()).await.ok()?;
        match line(&mut stream).await.ok()?.as_str() {
            "stop\n" => Some(stream),
            "pair\n" => {
                let key = api.grant().ok()?;
                stream.write_all(format!("{key}\n").as_bytes()).await.ok()?;
                None
            }
            _ => None,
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
) -> io::Result<UnixStream> {
    let greeting: Arc<str> = greeting.into();
    let mut clients = JoinSet::new();
    loop {
        tokio::select! {
            incoming = listener.accept() => {
                let (stream, _) = incoming?;
                clients.spawn(handle(stream, greeting.clone(),api.clone()));
            }
            result = clients.join_next(), if !clients.is_empty() => {
                if let Some(Ok(Some(stream))) = result {
                    return Ok(stream);
                }
            }
        }
    }
}

pub async fn endpoint(dir: &Path, pair: bool) -> Result<(u16, Option<String>)> {
    timeout(TIMEOUT, async {
        let mut stream = UnixStream::connect(dir.join("daemon.sock")).await?;
        let greeting = line(&mut stream).await?;
        let port = greeting
            .trim_end()
            .rsplit_once('.')
            .context("Missing daemon port")?
            .1
            .parse()?;
        let ticket = if pair {
            stream.write_all(b"pair\n").await?;
            let key = line(&mut stream).await?;
            let key = key.trim_end();
            ensure!(
                key.len() == 64 && key.bytes().all(|b| b.is_ascii_hexdigit()),
                "Pairing unavailable"
            );
            Some(key.into())
        } else {
            None
        };
        Ok((port, ticket))
    })
    .await?
}
