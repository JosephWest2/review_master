//! One connection per request. Cancelling a call drops the HTTP driver too.
use crate::{control, daemon, data};
use anyhow::{Context, Result, ensure};
use http_body_util::{BodyExt, Full, Limited};
use hyper::{Request, body::Bytes, client::conn::http1};
use hyper_util::rt::TokioIo;
use rvw_server::operations::{Action, Operation};
use serde_json::Value;
use std::{fs, sync::LazyLock, time::Duration};
use tokio::{sync::OnceCell, time::timeout};

static STARTED: OnceCell<()> = OnceCell::const_new();

#[derive(Clone, Copy, PartialEq)]
pub enum Interface {
    Cli,
    Mcp,
}

/// Whether a command needs a session name. Retryable writes record a session even
/// without a key. Sets have owners, waits renew claims, and open threads depend on the
/// caller.
pub fn named(op: &Operation) -> bool {
    op.action != Action::Submit
        && (op.optional.contains(&"key") || matches!(op.action, Action::Annotate | Action::Wait))
}

/// The session name, and whether it was made up here.
fn identify(
    op: &Operation,
    args: &Value,
    caller: Option<&str>,
    interface: Interface,
) -> Result<(String, bool)> {
    let fields = args
        .as_object()
        .context("Expected an object of arguments")?;
    let Some(caller) = caller
        .or_else(|| fields.get("caller").and_then(Value::as_str))
        .or_else(|| {
            matches!(op.action, Action::Submit | Action::Amend)
                .then(|| fields.get("session")?.as_str())
                .flatten()
        })
    else {
        ensure!(
            interface == Interface::Mcp || !named(op) && args["open_threads"] != true,
            "rvw {} needs a session name, because claims, retries and your own events belong to one. Repeat it with --session=NAME: the session in the reply to your submission, or a name you will keep using.",
            op.command
        );
        if interface == Interface::Cli && fields.contains_key("key") {
            // An exact repeat is a retry. Any other call gets its own session.
            // Any directory of a working tree stands for the tree. The daemon
            // finds the repository the same way.
            let mut args = args.clone();
            let path = fs::canonicalize(args["repo"].as_str().unwrap_or("."))?;
            let root = path
                .ancestors()
                .find(|p| !matches!(rvw_server::repository_at(p), Ok(None)));
            args["repo"] = root.unwrap_or(&path).to_string_lossy().into();
            let hash = blake3::hash(args.to_string().as_bytes()).to_hex();
            return Ok((format!("session-{}", &hash[..32]), true));
        }
        // One process serves one MCP connection or one CLI invocation.
        static DEFAULT: LazyLock<Result<String, getrandom::Error>> = LazyLock::new(|| {
            let mut bytes = [0; 16];
            getrandom::fill(&mut bytes)?;
            Ok(format!("session-{:032x}", u128::from_le_bytes(bytes)))
        });
        return Ok((DEFAULT.clone()?, true));
    };
    ensure!(
        !caller.trim().is_empty()
            && caller.trim() == caller
            && caller.bytes().all(|b| b.is_ascii_graphic() || b == b' '),
        "Give a nonempty printable caller session"
    );
    Ok((caller.to_owned(), false))
}

fn fields(value: &mut Value) -> Result<&mut serde_json::Map<String, Value>> {
    value.as_object_mut().context("Expected an object")
}

pub async fn call(
    op: &Operation,
    mut args: Value,
    caller: Option<&str>,
    interface: Interface,
) -> Result<Value> {
    // The daemon keeps a short environment. A build uses the caller's
    // toolchain, the way a build in the caller's own shell would, and the
    // list says what that build would lack.
    if matches!(
        op.action,
        Action::BuildIndex | Action::InstallIndexer | Action::ListIndexers
    ) && let Some(fields) = args.as_object_mut()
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
    // A connection with a fixed name refuses any other caller, so the reply
    // has to suggest its next call under this one.
    if interface == Interface::Mcp
        && let Some(caller) = caller
        && matches!(op.action, Action::Submit | Action::Amend | Action::Revise)
        && let Some(fields) = args.as_object_mut()
    {
        fields.entry("caller").or_insert_with(|| caller.into());
    }
    let (session, unnamed) = match identify(op, &args, caller, interface) {
        Ok(found) => found,
        Err(e) => {
            return Ok(serde_json::json!({"error":{"code":"invalid","message":e.to_string()}}));
        }
    };
    let command_line = match interface {
        Interface::Mcp => None,
        Interface::Cli if unnamed => Some("unnamed"),
        Interface::Cli => Some("1"),
    };
    let mut value = request(op.name, args, Some(&session), command_line).await?;
    if value["opening"] == true {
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
        match launch {
            Ok(offered) => {
                if offered {
                    value["offered"] = true.into();
                    // It says that this is on screen.
                    if !op.viewer() {
                        fields(&mut value)?.remove("next");
                    }
                }
            }
            Err(error) if op.viewer() => return Err(error),
            // The list is saved, so the call did not fail.
            Err(error) => {
                fields(&mut value)?
                    .retain(|name, _| !["view", "opening", "next"].contains(&&**name));
                value["not_shown"] = format!("{error:#}").into();
            }
        }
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
            let schema =
                request("schema", serde_json::json!({}), Some("mcp discovery"), None).await?;
            ensure!(
                schema["instructions"].is_string() && schema["operations"].is_array(),
                "Missing daemon schema"
            );
            Ok(schema)
        })
        .await
}

pub async fn command_line(op: &Operation, args: Value) -> Result<Value> {
    request(op.name, args, None, Some("1")).await
}

pub(crate) async fn request(
    name: &str,
    args: Value,
    session: Option<&str>,
    command_line: Option<&str>,
) -> Result<Value> {
    let body = serde_json::to_vec(&args)?;
    ensure!(body.len() <= crate::INPUT_LIMIT, "Input exceeds 2 MiB");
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
    let request = [
        ("x-rvw-session", session),
        ("x-rvw-command-line", command_line),
    ]
    .into_iter()
    .filter_map(|(name, value)| Some((name, value?)))
    .fold(request, |request, (name, value)| {
        request.header(name, value)
    })
    .header("content-type", "application/json")
    .body(Full::new(Bytes::from(body)))?;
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
    let repo = value["repo"].as_str().unwrap_or_default().to_owned();
    if matches!(name, "explore" | "get_context" | "show" | "annotate")
        && let Some(status) = value.get_mut("navigation")
    {
        let lacks = crate::data::settings().text("guidance.index.missing");
        rvw_server::navigation_requirements(status, &repo, Some(&lacks), |name| {
            std::env::var_os(name)
        });
    }
    Ok(value)
}

#[test]
fn mcp_tools_share_the_process_session_unless_named() {
    use rvw_server::operations::OPERATIONS;
    use serde_json::json;

    let session = identify(&OPERATIONS[0], &json!({}), None, Interface::Mcp)
        .unwrap()
        .0;
    for op in OPERATIONS {
        assert_eq!(
            identify(op, &json!({}), None, Interface::Mcp).unwrap().0,
            session,
            "{}",
            op.name
        );
        assert_eq!(
            identify(op, &json!({"caller":"named"}), None, Interface::Mcp)
                .unwrap()
                .0,
            "named"
        );
        assert_eq!(
            identify(op, &json!({}), Some("explicit"), Interface::Mcp)
                .unwrap()
                .0,
            "explicit"
        );
    }
}
