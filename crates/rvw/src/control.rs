//! Permanent compatibility contract: the daemon greets with a SemVer line.
//! Build metadata carries the executable hash and bound port. Every future
//! CLI must be able to send "stop\n" and wait for ".\n" after listener
//! shutdown (the original scaffold sent "." followed by EOF).
use std::{
    env,
    ffi::OsStr,
    fs::File,
    io,
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use anyhow::{Context, Result, anyhow, bail, ensure};
use rvw_server::Shown;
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
/// Longer than the 5 s that the store waits for a lock, so that the answer can
/// still say so.
const REPLY: Duration = Duration::from_secs(10);
/// Asks for a page in the window of an app that is starting.
pub const AWAIT: &str = "await ";

/// How long the answer to a command can take.
fn limit(command: &str) -> Duration {
    if command.starts_with(AWAIT) {
        rvw_server::STARTING + Duration::from_secs(2)
    } else {
        REPLY
    }
}

fn shown(shown: Option<Shown>) -> String {
    match shown {
        Some(Shown::Opened) => "window",
        Some(Shown::Offered) => "offered",
        Some(Shown::Silent) => "silent",
        None => "none",
    }
    .to_owned()
}
/// Begins an answer that is the reason of a refusal.
const REFUSED: &str = "error ";

/// What the daemon writes for a command. A refusal has no final newline. A
/// command from before there were refusals takes it for a reply that was cut
/// off, and fails.
fn answer(result: Result<String>) -> String {
    match result {
        Ok(text) => format!("{text}\n"),
        Err(e) => format!("{REFUSED}{e:#}").replace('\n', " "),
    }
}

pub struct Build {
    version: Version,
    hash: String,
    /// The file to start this build from.
    pub program: Option<PathBuf>,
    pub port: std::sync::OnceLock<u16>,
    pub repair: Option<u16>,
}

/// The rvw program to start a daemon from. An update can replace the file while
/// this process runs. Linux then adds " (deleted)" to the path of the old file.
pub fn program() -> Result<PathBuf> {
    let path = env::current_exe()?;
    let name = path.as_os_str().as_bytes();
    let replaced = (name.strip_suffix(b" (deleted)")).map(|p| PathBuf::from(OsStr::from_bytes(p)));
    let found = [Some(&path), replaced.as_ref()];
    if let Some(path) = found.into_iter().flatten().find(|p| p.is_file()) {
        return Ok(path.clone());
    }
    bail!(
        "The rvw program is no longer at {}, perhaps after an update. Install Review Master there again and retry. If it is somewhere else now, run its rvw install and restart this agent.",
        replaced.unwrap_or(path).display()
    )
}

impl Build {
    #[cfg(test)]
    pub fn fixture(version: &str, hash: &str) -> Self {
        Self {
            version: version.parse().unwrap(),
            hash: hash.into(),
            program: None,
            port: 0.into(),
            repair: None,
        }
    }

    // Resolve a startup port only after checking for a reusable daemon.
    pub fn port(&self, dir: &Path) -> Result<u16> {
        if let Some(&port) = self.port.get() {
            return Ok(port);
        }
        use rvw_server::settings::Snapshot;
        let mut port = if let Some(port) =
            Snapshot::configured_port(&crate::data::config_dir()?, dir)?
        {
            port
        } else {
            match env::var("RVW_PORT") {
                Ok(value) => value
                    .parse()
                    .context("RVW_PORT must be a port number (0-65535)")?,
                Err(env::VarError::NotPresent) => Snapshot::default().number("server.port") as u16,
                Err(e) => return Err(e.into()),
            }
        };
        // A saved port can become busy after shutdown. Only a deliberate
        // config set server.port may bootstrap with a replacement.
        if let Some(repair) = self.repair
            && std::net::TcpListener::bind(rvw_server::address(port)).is_err()
        {
            port = repair;
        }
        Ok(*self.port.get_or_init(|| port))
    }

    /// The build on disk, which a daemon would be started from.
    pub fn current() -> Result<Self> {
        Self::of(program()?)
    }

    /// The build of this process, also after its file was replaced.
    pub fn own() -> Result<Self> {
        if cfg!(target_os = "linux") {
            Self::of("/proc/self/exe".into())
        } else {
            Self::current()
        }
    }

    fn of(program: PathBuf) -> Result<Self> {
        let mut hasher = blake3::Hasher::new();
        hasher.update_reader(File::open(&program)?)?;
        Ok(Self {
            version: env!("CARGO_PKG_VERSION").parse()?,
            hash: hasher.finalize().to_string(),
            program: Some(program),
            port: Default::default(),
            repair: None,
        })
    }

    pub fn greeting(&self, bound_port: u16) -> String {
        format!("{}+{}.{bound_port}\n", self.version, self.hash)
    }

    /// Whether the file is a whole program. While an update copies it, it can
    /// crash. A system that hands it to a shell can run it as an empty script.
    async fn runs(&self) -> bool {
        let Some(program) = &self.program else {
            return true;
        };
        let mut command = tokio::process::Command::from(crate::daemon_command(program));
        let output = command.arg("--version").kill_on_drop(true).output();
        // As long as the start itself may take, for a system that checks it first.
        let output = timeout(crate::daemon::START, output).await;
        matches!(output, Ok(Ok(o)) if o.status.success() && o.stdout.starts_with(b"rvw "))
    }

    fn can_reuse(&self, daemon: &Version) -> bool {
        use std::cmp::Ordering;
        daemon.cmp_precedence(&self.version) == Ordering::Greater
            // The program on disk can also be older than this process.
            || (daemon.build.as_str().rsplit_once('.'))
                .is_some_and(|(hash, port)| hash == self.hash && port.parse::<u16>().is_ok())
    }
}

/// Tells the window that the daemon ends for another one. Without it the window
/// goes with the daemon.
pub const REPLACING: &str = "replacing";

pub fn port_error(port: u16) -> String {
    format!(
        "Cannot listen on {}. Choose a free port with rvw config set server.port=<port>.",
        rvw_server::address(port)
    )
}

fn unanswered() -> anyhow::Error {
    anyhow!(
        "rvw serve is running but did not answer. Try again, and if that does not help, end that process"
    )
}

// Hold the startup lock across this exchange. None requests an explicit stop.
pub async fn running(socket: &Path, desired: Option<&Build>) -> Result<bool> {
    if let Some(running) = exchange(socket, desired, false).await? {
        return Ok(running);
    }
    // The daemon stays until there is a program to take its place. It would not
    // hold the connection for as long as that can take.
    if let Some(build) = desired
        && !build.runs().await
    {
        return Ok(true);
    }
    Ok(exchange(socket, desired, true).await?.unwrap_or(false))
}

/// None if the daemon has to be replaced and may not be yet.
async fn exchange(socket: &Path, desired: Option<&Build>, replace: bool) -> Result<Option<bool>> {
    timeout(TIMEOUT, async {
        let mut stream = match UnixStream::connect(socket).await {
            Ok(stream) => stream,
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
                ) =>
            {
                return Ok(Some(false));
            }
            Err(e) => return Err(e.into()),
        };
        let daemon = Version::parse(line(&mut stream).await?.trim_end())?;
        let dir = socket.parent().context("Missing daemon directory")?;
        let mark = dir.join(REPLACING);
        if let Some(build) = desired {
            if build.can_reuse(&daemon) {
                return Ok(Some(true));
            }
            if !replace {
                return Ok(None);
            }
            let port = build.port(dir)?;
            let bound = daemon
                .build
                .as_str()
                .rsplit_once('.')
                .and_then(|(_, p)| p.parse::<u16>().ok());
            if bound != Some(port) {
                rvw_server::bind(port)
                    .await
                    .with_context(|| port_error(port))?;
            }
            // On a full disk the window closes, and the new daemon can still start.
            let _ = std::fs::write(mark, "");
        } else {
            let _ = std::fs::remove_file(mark);
        }
        stream.write_all(b"stop\n").await?;
        ensure!(
            matches!(line(&mut stream).await?.as_str(), ".\n" | "."),
            "unexpected daemon response"
        );
        Ok(Some(false))
    })
    .await
    .map_err(|_| unanswered())?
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
    let (mut stream, line) = timeout(TIMEOUT, async {
        stream.write_all(greeting.as_bytes()).await.ok()?;
        let mut stream = BufReader::new(stream);
        let mut line = String::new();
        (&mut stream)
            .take(16 * 1024)
            .read_line(&mut line)
            .await
            .ok()?;
        Some((stream, line))
    })
    .await
    .ok()??;
    // One of the bounded control slots belongs to the window until it closes.
    if line == "desktop\n" {
        let _ = api.desktop(stream).await;
        return None;
    }
    timeout(limit(&line), async {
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
                    _ if command.starts_with("show ") => {
                        Ok(shown(api.open_window(&command[5..]).await))
                    }
                    // From the MCP server of an agent that runs since before an update. It
                    // knows no answer for a page that is not on screen, and passes this on.
                    _ if command.starts_with("open ") => {
                        match api.open_window(&command[5..]).await {
                            found @ Some(Shown::Opened | Shown::Offered) => Ok(shown(found)),
                            _ => Err(anyhow!(
                                "Nothing is on screen: Review Master was updated, and this agent still uses the one from before. Restart the agent, or open the app with rvw open and try again."
                            )),
                        }
                    }
                    _ if command.starts_with(AWAIT) => tokio::select! {
                        found = api.await_window(&command[AWAIT.len()..]) => Ok(shown(found)),
                        // The command gave up.
                        _ = stream.read_u8() => return None,
                    },
                    _ if command.starts_with("launched ")
                        || command.starts_with("launch-failed ") =>
                    {
                        let (outcome, view) = command.split_once(' ')?;
                        api.finish_launch(view, outcome == "launched");
                        Ok("ok".to_owned())
                    }
                    "history" => api.history().await,
                    "revoke all" => api.revoke(None).await,
                    _ if command.starts_with("revoke ") => {
                        api.revoke(Some(command[7..].parse().ok()?)).await
                    }
                    _ => api.grant(command.strip_prefix("pair ")?),
                };
                stream.write_all(answer(result).as_bytes()).await.ok()?;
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
    timeout(limit(command), async {
        let (_, mut stream) = connect(dir).await?;
        stream.write_all(format!("{command}\n").as_bytes()).await?;
        let mut response = String::new();
        BufReader::new(stream.take(2 << 20))
            .read_line(&mut response)
            .await?;
        if let Some(reason) = response.strip_prefix(REFUSED) {
            bail!("{reason}");
        }
        ensure!(response.ends_with('\n'), "Incomplete control socket reply");
        Ok(response.trim_end().to_owned())
    })
    .await
    .map_err(|_| unanswered())?
}

#[tokio::test(start_paused = true)]
async fn a_daemon_that_does_not_answer_is_named() {
    let dir = tempfile::tempdir_in("/tmp").unwrap();
    let socket = dir.path().join("daemon.sock");
    let _silent = UnixListener::bind(&socket).unwrap();
    let command = endpoint(dir.path(), "sessions").await.map(|_| true);
    for result in [running(&socket, None).await, command] {
        let error = format!("{:#}", result.unwrap_err());
        assert!(
            error.contains("rvw serve is running") && !error.contains("deadline"),
            "{error}"
        );
    }
}

#[tokio::test]
async fn a_refusal_fails_in_this_command_and_in_older_ones() {
    let dir = tempfile::tempdir_in("/tmp").unwrap();
    let listener = UnixListener::bind(dir.path().join("daemon.sock")).unwrap();
    let reply = async |result| {
        let daemon = async {
            let (mut stream, _) = listener.accept().await.unwrap();
            stream.write_all(b"0.1.0+hash.1\n").await.unwrap();
            line(&mut stream).await.unwrap();
            stream.write_all(answer(result).as_bytes()).await.unwrap();
        };
        tokio::join!(endpoint(dir.path(), "revoke all"), daemon).0
    };
    assert_eq!(reply(Ok("done".into())).await.unwrap(), "done");
    let error = reply(Err(anyhow!("one\ntwo"))).await.unwrap_err();
    assert_eq!(error.to_string(), "one two");
    // Older commands accept any reply that ends with a newline.
    assert!(!answer(Err(anyhow!("one\n"))).ends_with('\n'));
}
