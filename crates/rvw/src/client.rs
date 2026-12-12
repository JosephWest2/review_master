//! One connection per request. Cancelling a call drops the HTTP driver too.
use crate::{control, daemon, data};
use anyhow::{Context, Result, ensure};
use http_body_util::{BodyExt, Full, Limited};
use hyper::{Request, body::Bytes, client::conn::http1};
use hyper_util::rt::TokioIo;
use rvw_server::operations::{Action, Operation};
use serde_json::Value;
use std::{env, fs, path::Path, time::Duration};
use tokio::{net::TcpStream, sync::OnceCell, time::timeout};

static STARTED: OnceCell<()> = OnceCell::const_new();

pub async fn call(op: &Operation, mut args: Value, caller: Option<&str>) -> Result<Value> {
    let fields = args
        .as_object_mut()
        .context("Expected an object of arguments")?;
    let caller = caller
        .or_else(|| fields.get("caller").and_then(Value::as_str))
        .or_else(|| {
            (op.action == Action::Submit)
                .then(|| fields.get("session")?.as_str())
                .flatten()
        })
        .context("Supply RVW_SESSION, --session or caller to identify this session")?;
    ensure!(
        !caller.trim().is_empty()
            && caller.trim() == caller
            && caller.bytes().all(|b| b.is_ascii_graphic() || b == b' '),
        "Give a nonempty printable caller session"
    );
    let session = caller.to_owned();
    if let Some(path) = fields.get_mut("repo")
        && let Some(s) = path.as_str()
        && Path::new(s).is_relative()
    {
        ensure!(!s.is_empty(), "Give a repository path");
        *path = Value::String(
            env::current_dir()?
                .join(s)
                .into_os_string()
                .into_string()
                .ok()
                .context("Expected a UTF-8 path")?,
        );
    }
    STARTED.get_or_try_init(daemon::ensure_running).await?;
    let dir = data::directory()?;
    let (port, _) = match control::endpoint(&dir, false).await {
        Ok(endpoint) => endpoint,
        Err(_) => {
            daemon::ensure_running().await?;
            control::endpoint(&dir, false).await?
        }
    };
    let address = rvw_server::address(port);
    let token = fs::read_to_string(dir.join("token"))?;
    let request = Request::post(format!("/api/{}", op.name))
        .header("host", address.to_string())
        .header("authorization", format!("Bearer {token}"))
        .header("x-rvw-session", session)
        .header("content-type", "application/json")
        .body(Full::new(Bytes::from(serde_json::to_vec(&args)?)))?;
    timeout(Duration::from_secs(95), async {
        let stream = TcpStream::connect(address).await?;
        let (mut sender, connection) = http1::handshake(TokioIo::new(stream)).await?;
        let mut tasks = tokio::task::JoinSet::new();
        tasks.spawn(connection);
        let response = sender.send_request(request).await?;
        let bytes = Limited::new(response.into_body(), 64 << 20)
            .collect()
            .await
            .map_err(|_| anyhow::anyhow!("Incomplete or oversized daemon response"))?
            .to_bytes();
        serde_json::from_slice(&bytes).context("Expected a JSON response from the daemon")
    })
    .await
    .context("Daemon request timed out")?
}
