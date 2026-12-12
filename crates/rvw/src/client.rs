//! One connection per request. Cancelling a call drops the HTTP driver too.
use crate::{control, daemon, data};
use anyhow::{Context, Result, ensure};
use http_body_util::{BodyExt, Full, Limited};
use hyper::{Request, body::Bytes, client::conn::http1};
use hyper_util::rt::TokioIo;
use rvw_server::operations::{Action, Operation};
use serde_json::Value;
use std::{fs, time::Duration};
use tokio::{net::TcpStream, sync::OnceCell, time::timeout};

static STARTED: OnceCell<()> = OnceCell::const_new();

fn identify(op: &Operation, args: &Value, caller: Option<&str>) -> Result<String> {
    let fields = args
        .as_object()
        .context("Expected an object of arguments")?;
    let caller = caller
        .or_else(|| fields.get("caller").and_then(Value::as_str))
        .or_else(|| {
            (op.action == Action::Submit)
                .then(|| fields.get("session")?.as_str())
                .flatten()
        })
        .or_else(|| (op.action == Action::Gate).then_some("gate"))
        .context("Supply RVW_SESSION, --session or caller to identify this session")?;
    ensure!(
        !caller.trim().is_empty()
            && caller.trim() == caller
            && caller.bytes().all(|b| b.is_ascii_graphic() || b == b' '),
        "Give a nonempty printable caller session"
    );
    Ok(caller.to_owned())
}

pub async fn call(op: &Operation, args: Value, caller: Option<&str>) -> Result<Value> {
    let session = match identify(op, &args, caller) {
        Ok(name) => name,
        Err(e) => {
            return Ok(serde_json::json!({"error":{"code":"invalid","message":e.to_string()}}));
        }
    };
    STARTED.get_or_try_init(daemon::ensure_running).await?;
    let dir = data::directory()?;
    let (port, _) = match control::endpoint(&dir, None).await {
        Ok(endpoint) => endpoint,
        Err(_) => {
            daemon::ensure_running().await?;
            control::endpoint(&dir, None).await?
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
