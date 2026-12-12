use super::*;
use axum::{
    body::Bytes,
    extract::{Path, State},
    http::HeaderMap,
    routing::post,
};
use rvw_core::{Error, Settings, Store};
use rvw_git::{Code, DirectoryStore};
use serde_json::{Value, json};
use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

#[derive(Clone)]
pub struct Api {
    pub(super) store: Store,
    pub(super) objects: Arc<DirectoryStore>,
    pub(super) code: Arc<Code>,
    pub(super) origin: String,
    pub(super) wait_limit: Duration,
    agent: Arc<str>,
    browser: Arc<str>,
    grant: Arc<Mutex<Option<(String, Instant)>>>,
}

impl Api {
    pub async fn open(
        dir: &std::path::Path,
        port: u16,
        agent: String,
        browser: String,
    ) -> Result<Self> {
        anyhow::ensure!(
            agent.len() == 64 && browser.len() == 64 && agent != browser,
            "Invalid daemon credentials"
        );
        let objects = Arc::new(DirectoryStore::new(dir.join("objects"))?);
        let code = Arc::new(Code::new(objects.clone()));
        let store = Store::open(
            dir.join("reviews.sqlite"),
            vec![code.clone()],
            Settings::default(),
        )
        .await?;
        Ok(Self {
            store,
            code,
            objects,
            agent: agent.into(),
            browser: browser.into(),
            origin: format!("http://{}", address(port)),
            wait_limit: Duration::from_secs(45),
            grant: Default::default(),
        })
    }

    /// Only the private control socket can initiate pairing. A grant is
    /// single-use and independent of either persistent credential.
    pub fn grant(&self) -> Result<String> {
        let mut random = [0; 32];
        getrandom::fill(&mut random)?;
        let ticket: String = random.iter().map(|b| format!("{b:02x}")).collect();
        *self.grant.lock().unwrap() = Some((ticket.clone(), Instant::now()));
        Ok(ticket)
    }

    fn paired(&self, headers: &HeaderMap) -> bool {
        !headers.contains_key(header::AUTHORIZATION)
            && headers
                .get_all(header::COOKIE)
                .iter()
                .filter_map(|h| h.to_str().ok())
                .flat_map(|h| h.split(';'))
                .any(|part| part.trim().strip_prefix("rvw_browser=") == Some(&self.browser))
    }
    fn sensitive(&self, s: &str) -> bool {
        s.contains(self.agent.as_ref()) || s.contains(self.browser.as_ref())
    }

    fn respond(&self, result: rvw_core::Result<Value>) -> Response {
        let err = match result {
            Ok(v) => return json_response(StatusCode::OK, v),
            Err(e) => e,
        };
        let (status, code) = match err {
            Error::Missing(_) | Error::Removed => (StatusCode::NOT_FOUND, "missing"),
            Error::Conflict(_)
            | Error::Claimed(_)
            | Error::KeyConflict
            | Error::Precondition(_) => (StatusCode::CONFLICT, "conflict"),
            Error::Invalid(_) | Error::Permanent(_) => (StatusCode::BAD_REQUEST, "invalid"),
            _ => {
                return failure(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "internal",
                    "The store could not complete the request",
                );
            }
        };
        let message = err.to_string();
        failure(
            status,
            code,
            if self.sensitive(&message) {
                "Invalid request"
            } else {
                &message
            },
        )
    }
}

fn json_response(status: StatusCode, value: Value) -> Response {
    (
        status,
        [
            (header::CONTENT_TYPE, "application/json"),
            (header::CACHE_CONTROL, "no-store"),
        ],
        value.to_string(),
    )
        .into_response()
}
pub(super) fn failure(status: StatusCode, code: &str, message: &str) -> Response {
    json_response(status, json!({"error":{"code":code,"message":message}}))
}
fn unauthorized() -> Response {
    failure(
        StatusCode::UNAUTHORIZED,
        "unauthorized",
        "Authentication required",
    )
}

async fn agent(
    State(api): State<Api>,
    Path(name): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let mut auth = headers.get_all(header::AUTHORIZATION).iter();
    if auth
        .next()
        .and_then(|h| h.to_str().ok())
        .and_then(|h| h.strip_prefix("Bearer "))
        != Some(&api.agent)
        || auth.next().is_some()
        || headers.contains_key(header::COOKIE)
    {
        return unauthorized();
    }
    let mut sessions = headers.get_all("x-rvw-session").iter();
    let session = sessions
        .next()
        .and_then(|s| s.to_str().ok())
        .unwrap_or_default()
        .trim();
    if session.is_empty() || sessions.next().is_some() || api.sensitive(session) {
        return failure(
            StatusCode::BAD_REQUEST,
            "invalid",
            "Supply a nonempty caller session",
        );
    }
    if name == "schema" {
        return json_response(
            StatusCode::OK,
            json!({"operations":operations::OPERATIONS.iter().map(|op|op.tool()).collect::<Vec<_>>()}),
        );
    }
    let Some(op) = operations::OPERATIONS.iter().find(|op| op.name == name) else {
        return failure(StatusCode::NOT_FOUND, "missing", "Unknown agent operation");
    };
    let Some(input) = parse(&api, &body) else {
        return failure(StatusCode::BAD_REQUEST, "invalid", "Expected a JSON object");
    };
    api.respond(api.dispatch(op, session.into(), input).await)
}

fn parse(api: &Api, body: &Bytes) -> Option<Value> {
    let value: Value = serde_json::from_slice(body).ok()?;
    (value.is_object() && !api.sensitive(&value.to_string())).then_some(value)
}

async fn owner(
    State(api): State<Api>,
    Path(name): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    if !api.paired(&headers)
        || headers
            .get(header::ORIGIN)
            .is_none_or(|v| v != api.origin.as_str())
    {
        return unauthorized();
    }
    let Some(input) = parse(&api, &body) else {
        return failure(StatusCode::BAD_REQUEST, "invalid", "Expected a JSON object");
    };
    api.respond(api.owner(&name, input).await)
}

async fn pair(State(api): State<Api>, headers: HeaderMap, body: Bytes) -> Response {
    if headers.contains_key(header::AUTHORIZATION)
        || headers
            .get(header::ORIGIN)
            .is_none_or(|v| v != api.origin.as_str())
    {
        return unauthorized();
    }
    let mut grant = api.grant.lock().unwrap();
    if !grant.as_ref().is_some_and(|(key, time)| {
        time.elapsed() < Duration::from_secs(60) && body == key.as_bytes()
    }) {
        return unauthorized();
    }
    grant.take();
    let cookie = format!(
        "rvw_browser={}; Path=/; HttpOnly; SameSite=Strict; Max-Age=31536000",
        api.browser
    );
    (
        [
            (header::SET_COOKIE, cookie),
            (header::CACHE_CONTROL, "no-store".into()),
        ],
        "Paired",
    )
        .into_response()
}

async fn review(State(api): State<Api>, headers: HeaderMap) -> Response {
    if !api.paired(&headers) {
        return "Run rvw open once to pair this browser.".into_response();
    }
    asset(Uri::from_static("/")).await
}

pub(super) fn routes(api: Api) -> Router {
    Router::new()
        .route("/api/{name}",post(agent))
        .route("/owner/{name}",post(owner))
        .route("/pair",post(pair).get(async || axum::response::Html(r#"<!doctype html><title>Review Master</title><script src="/pair.js" defer></script>Pairing…"#)))
        .route("/pair.js",get(async || ([(header::CONTENT_TYPE,"text/javascript")],include_str!("pair.js"))))
        .route("/r/{*path}",get(review))
        .with_state(api)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rvw_core::{Intent, Reply, Target};
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpStream,
        time::{sleep, timeout},
    };

    async fn wait_request(port: u16) -> TcpStream {
        let address = address(port);
        let mut stream = TcpStream::connect(address).await.unwrap();
        let data = r#"{"session":"other","until":"response"}"#;
        let request = format!(
            "POST /api/wait_for_feedback HTTP/1.1\r\nHost: {address}\r\nAuthorization: Bearer {}\r\nX-Rvw-Session: listener\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{data}",
            "a".repeat(64),
            data.len()
        );
        stream.write_all(request.as_bytes()).await.unwrap();
        stream
    }

    #[tokio::test]
    async fn poll_obeys_daemon_deadline_and_disconnect_releases_claim() {
        let tmp = tempfile::tempdir().unwrap();
        let listener = bind(0).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let mut api = Api::open(tmp.path(), port, "a".repeat(64), "b".repeat(64))
            .await
            .unwrap();
        api.wait_limit = Duration::from_millis(50);
        let short = tokio::spawn(serve(listener, api.clone(), std::future::pending()));
        let mut response = String::new();
        let start = Instant::now();
        timeout(
            Duration::from_secs(3),
            wait_request(port).await.read_to_string(&mut response),
        )
        .await
        .unwrap()
        .unwrap();
        assert!(
            start.elapsed() >= api.wait_limit && response.contains("\"timed_out\":true"),
            "{response}"
        );
        short.abort();

        let listener = bind(0).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        api.wait_limit = Duration::from_secs(30);
        let store = api.store.clone();
        store
            .update_settings(Settings {
                claim_ms: 300,
                ..Default::default()
            })
            .await
            .unwrap();
        let scope = tmp.path().to_str().unwrap().to_owned();
        let thread = store
            .comment(
                Target::Scope {
                    scope: scope.clone(),
                    kind: "code".into(),
                },
                Value::Null,
                Intent::Note,
                "test".into(),
                false,
            )
            .await
            .unwrap();
        let long = tokio::spawn(serve(listener, api, std::future::pending()));
        let stream = wait_request(port).await;
        store
            .reply(
                "listener".into(),
                None,
                Reply {
                    thread,
                    claim: true,
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        // Only a registered waiter keeps a claim across expiry.
        sleep(Duration::from_millis(650)).await;
        assert!(
            store
                .open_threads(scope.clone(), "another".into())
                .await
                .unwrap()
                .is_empty()
        );
        drop(stream);
        timeout(Duration::from_secs(3), async {
            while store
                .open_threads(scope.clone(), "another".into())
                .await
                .unwrap()
                .is_empty()
            {
                sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("claim still renewed after disconnect");
        long.abort();
    }
}
