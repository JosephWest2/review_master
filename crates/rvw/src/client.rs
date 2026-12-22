//! One connection per request. Cancelling a call drops the HTTP driver too.
use crate::{control, daemon, data};
use anyhow::{Context, Result, ensure};
use http_body_util::{BodyExt, Full, Limited};
use hyper::{Request, body::Bytes, client::conn::http1};
use hyper_util::rt::TokioIo;
use rvw_server::operations::{Action, Operation};
use serde_json::Value;
use std::{fs, time::Duration};
use tokio::{sync::OnceCell, time::timeout};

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
        .or_else(|| {
            matches!(
                op.action,
                Action::AttachIndex
                    | Action::DetachIndex
                    | Action::BuildIndex
                    | Action::ListIndexers
                    | Action::CancelBuild
                    | Action::InstallIndexer
                    | Action::RemoveIndexer
            )
            .then_some("index")
        })
        .context("Supply RVW_SESSION, --session or caller to identify this session")?;
    ensure!(
        !caller.trim().is_empty()
            && caller.trim() == caller
            && caller.bytes().all(|b| b.is_ascii_graphic() || b == b' '),
        "Give a nonempty printable caller session"
    );
    Ok(caller.to_owned())
}

pub async fn call(op: &Operation, mut args: Value, caller: Option<&str>) -> Result<Value> {
    // The daemon keeps a short environment. A build uses the caller's
    // toolchain, the way a build in the caller's own shell would.
    if matches!(op.action, Action::BuildIndex | Action::InstallIndexer)
        && let Some(fields) = args.as_object_mut()
        && !fields.contains_key("environment")
    {
        let mut found: serde_json::Map<_, _> = rvw_server::INDEXER_ENVIRONMENT
            .iter()
            .filter_map(|name| Some((name.to_string(), std::env::var(name).ok()?.into())))
            .collect();
        // The detached daemon starts in its data directory.
        if let Some(path) = found.get("PATH").and_then(Value::as_str) {
            let cwd = std::env::current_dir()?;
            let dirs = std::env::split_paths(path).map(|dir| cwd.join(dir));
            found.insert(
                "PATH".into(),
                std::env::join_paths(dirs)?.to_string_lossy().into(),
            );
        }
        fields.insert("environment".into(), found.into());
    }
    let session = match identify(op, &args, caller) {
        Ok(name) => name,
        Err(e) => {
            return Ok(serde_json::json!({"error":{"code":"invalid","message":e.to_string()}}));
        }
    };
    let value = request(op.name, args, Some(&session)).await?;
    if op.viewer() && value["opening"] == true {
        let view = value["view"].as_str().context("Missing window handle")?;
        let launch = crate::install::launch(&format!("view={view}"), false, false).await;
        // A lost reply falls back to registration or expiry. Never replace
        // the opener's diagnostic with a control socket error.
        if let Ok(dir) = data::directory() {
            let outcome = if launch.is_ok() {
                "launched"
            } else {
                "launch-failed"
            };
            let _ = control::endpoint(&dir, &format!("{outcome} {view}")).await;
        }
        launch?;
    }
    if op.action == Action::Wait
        && let Some(ms) = value["retry_after_ms"].as_u64()
    {
        tokio::time::sleep(Duration::from_millis(ms)).await;
    }
    Ok(value)
}

/// Discovery may precede any named tool call. It carries no caller-supplied
/// fields and cannot invoke an operation or renew a claim.
pub async fn discovery() -> Result<&'static Value> {
    static SCHEMA: OnceCell<Value> = OnceCell::const_new();
    SCHEMA
        .get_or_try_init(|| async {
            let schema = request("schema", serde_json::json!({}), Some("mcp discovery")).await?;
            ensure!(
                schema["instructions"].is_string() && schema["operations"].is_array(),
                "Missing daemon schema"
            );
            Ok(schema)
        })
        .await
}

pub async fn command_line(op: &Operation, args: Value) -> Result<Value> {
    request(op.name, args, None).await
}

pub(crate) async fn request(name: &str, args: Value, session: Option<&str>) -> Result<Value> {
    let repair = (name == "change_settings")
        .then(|| {
            let change = args["changes"]
                .as_array()?
                .iter()
                .find(|c| c["key"] == "server.port")?;
            u16::try_from(change["value"].as_u64()?).ok()
        })
        .flatten();
    STARTED.get_or_try_init(|| daemon::start(repair)).await?;
    let dir = data::directory()?;
    let (port, stream) = match control::http(&dir).await {
        Ok(endpoint) => endpoint,
        Err(_) => {
            daemon::start(repair).await?;
            control::http(&dir).await?
        }
    };
    let address = rvw_server::address(port);
    let token = fs::read_to_string(dir.join("token"))?;
    let request = Request::post(format!("/api/{name}"))
        .header("host", address.to_string())
        .header("authorization", format!("Bearer {token}"));
    let request = match session {
        Some(session) => request.header("x-rvw-session", session),
        None => request.header("x-rvw-command-line", "1"),
    }
    .header("content-type", "application/json")
    .body(Full::new(Bytes::from(serde_json::to_vec(&args)?)))?;
    let budget = rvw_server::request_timeout(request.uri().path()) + Duration::from_secs(5);
    let mut value: Value = timeout(budget, async {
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
    .context("Daemon request timed out")??;
    if matches!(name, "explore" | "get_context" | "show" | "annotate")
        && let Some(status) = value.get_mut("navigation")
    {
        rvw_server::navigation_requirements(status);
    }
    Ok(value)
}
