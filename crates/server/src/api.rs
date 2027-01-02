use super::*;
use axum::{
    body::Bytes,
    extract::{FromRequest, Path, State},
    http::HeaderMap,
    routing::post,
};
#[cfg(test)]
use rvw_core::Settings;
use rvw_core::{Error, Store};
use rvw_git::{Code, DirectoryStore};
use serde_json::{Value, json};
use std::{
    io::Write,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};

use constant_time_eq::constant_time_eq;
use tokio::time::Instant;

const MAX_PENDING_VIEWERS: usize = 64;

#[derive(PartialEq)]
enum Launch {
    Browser,
    Desktop,
    Viewer(String),
}

struct Grant {
    launch: Launch,
    ticket: String,
    expires: Instant,
    _file: Option<tempfile::TempPath>,
}

pub(crate) fn random_key() -> Result<String> {
    let mut random = [0; 32];
    getrandom::fill(&mut random)?;
    Ok(random.iter().map(|b| format!("{b:02x}")).collect())
}

#[derive(Clone)]
pub struct Api {
    pub(super) store: Store,
    pub(super) code: Arc<Code>,
    pub(super) viewer: Arc<viewer::Viewer>,
    pub(super) origin: String,
    pub(super) wait_limit: Option<Duration>,
    pub(super) settings: Arc<settings::Manager>,
    agent: Arc<str>,
    pub(super) directory: PathBuf,
    grants: Arc<Mutex<Vec<Grant>>>,
    pub(super) desktop: desktop::Desktop,
    pub(super) builds: Arc<indexing::Builds>,
    pub(super) watches: Arc<indexing::Watches>,
    pub(super) folders: Arc<tokio::sync::Mutex<()>>,
    pub(super) turns: crate::turns::Turns,
}

impl Api {
    #[cfg(test)]
    pub async fn open(dir: &std::path::Path, port: u16, agent: String) -> Result<Self> {
        Self::configured(dir, dir.join("config"), port, agent).await
    }
    pub async fn configured(
        dir: &std::path::Path,
        config: PathBuf,
        port: u16,
        agent: String,
    ) -> Result<Self> {
        anyhow::ensure!(agent.len() == 64, "Invalid daemon credentials");

        let current = Arc::new(std::sync::RwLock::default());
        let live = Arc::new(settings::Live(current.clone()));
        let path = dir.join("objects");
        std::fs::create_dir_all(&path).map_err(|e| Error::file("create", &path, &e))?;
        let objects = Arc::new(DirectoryStore::new(path)?.with_configuration(live.clone()));
        let code = Arc::new(Code::new(objects).with_configuration(live));
        let settings =
            settings::Manager::open(config, dir.join("reviews.sqlite"), code.clone(), current)
                .await?;
        Ok(Self {
            store: settings.store.clone(),
            settings,
            code,
            viewer: Default::default(),
            agent: agent.into(),
            directory: dir.to_owned(),
            origin: format!("http://{}", address(port)),
            wait_limit: None,
            grants: Default::default(),
            desktop: Default::default(),
            builds: Default::default(),
            watches: Default::default(),
            folders: Default::default(),
            turns: Default::default(),
        })
    }

    pub fn settings(&self) -> settings::Snapshot {
        self.settings.snapshot()
    }

    // An agent may have connected before the person last changed these, so the
    // results that start a piece of work carry the current ones.
    fn instruct(&self, result: &mut rvw_core::Result<Value>) {
        if let Ok(value) = result
            && let Some(text) = self.settings().standing_instructions()
        {
            value["standing_instructions"] = json!(text);
        }
    }

    pub async fn shutdown(self) {
        let store = self.store.clone();
        drop(self);
        store.shutdown().await;
    }

    /// The private socket returns a filename. Only the browser reads the ticket.
    pub fn grant(&self, target: &str) -> Result<String> {
        let review = target
            .strip_suffix(desktop::WITHOUT_STYLESHEET)
            .unwrap_or(target);
        anyhow::ensure!(
            review.is_empty()
                || review
                    .strip_prefix("view=vw_")
                    .is_some_and(|id| id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()))
                || review.strip_prefix("explore=").is_some_and(|path| path
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'%'))
                || review
                    .strip_prefix("rv_")
                    .is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_hexdigit())),
            "Invalid review id"
        );
        let ticket = format!("rvwt_{}", random_key()?);
        let mut file = tempfile::Builder::new()
            .prefix("pair-")
            .suffix(".html")
            .tempfile_in(&self.directory)?;
        write!(
            file,
            r#"<!doctype html><meta name="referrer" content="no-referrer"><script>location.replace("{}/pair#{ticket}/{target}")</script>"#,
            self.origin
        )?;
        let file = file.into_temp_path();
        let name = file.file_name().unwrap().to_str().unwrap().to_owned();
        let launch = match review.strip_prefix("view=") {
            Some(id) => Launch::Viewer(id.to_owned()),
            None => Launch::Browser,
        };
        self.remember(launch, ticket, Some(file))?;
        Ok(name)
    }

    pub(super) fn desktop_ticket(&self) -> Result<String> {
        let ticket = format!("rvwt_{}", random_key()?);
        self.remember(Launch::Desktop, ticket.clone(), None)?;
        Ok(ticket)
    }

    fn remember(
        &self,
        launch: Launch,
        ticket: String,
        file: Option<tempfile::TempPath>,
    ) -> Result<()> {
        let expires = Instant::now()
            + Duration::from_secs(self.settings.snapshot().number("browser.ticket_seconds") as u64);
        let mut grants = self.grants.lock().unwrap();
        let now = Instant::now();
        grants.retain(|g| g.expires > now && g.launch != launch);
        // Never evict another pending viewer, even at capacity. Manual pairing
        // and the desktop each keep their own replacement slot.
        if matches!(launch, Launch::Viewer(_)) {
            anyhow::ensure!(
                grants
                    .iter()
                    .filter(|g| matches!(g.launch, Launch::Viewer(_)))
                    .count()
                    < MAX_PENDING_VIEWERS,
                "Too many viewers waiting to open"
            );
        }
        grants.push(Grant {
            launch,
            ticket,
            expires,
            _file: file,
        });
        let pending = Arc::downgrade(&self.grants);
        tokio::spawn(async move {
            tokio::time::sleep_until(expires).await;
            if let Some(grants) = pending.upgrade() {
                grants
                    .lock()
                    .unwrap()
                    .retain(|g| g.expires > Instant::now());
            }
        });
        Ok(())
    }

    pub(crate) fn cancel_viewer_ticket(&self, id: &str) {
        self.grants
            .lock()
            .unwrap()
            .retain(|g| !matches!(&g.launch, Launch::Viewer(view) if view == id));
    }

    fn consume(&self, body: &[u8]) -> bool {
        let mut grants = self.grants.lock().unwrap();
        let Some(index) = grants.iter().position(|g| {
            Instant::now() < g.expires && constant_time_eq(g.ticket.as_bytes(), body)
        }) else {
            return false;
        };
        grants.swap_remove(index);
        true
    }

    pub async fn sessions(&self) -> Result<String> {
        Ok(serde_json::to_string(&self.store.browsers().await?)?)
    }
    pub async fn history(&self) -> Result<String> {
        Ok(serde_json::to_string(&self.store.browser_history().await?)?)
    }
    pub async fn revoke(&self, id: Option<i64>) -> Result<String> {
        if id.is_none() {
            self.grants.lock().unwrap().clear();
        }
        Ok(json!({"revoked":self.store.revoke_browsers(id).await?}).to_string())
    }

    fn sensitive(&self, s: &str) -> bool {
        let key = |suffix: &str| {
            suffix
                .as_bytes()
                .get(..64)
                .is_some_and(|value| value.iter().all(u8::is_ascii_hexdigit))
        };
        s.match_indices("rvwt_").any(|(i, _)| key(&s[i + 5..]))
            || s.match_indices("rvwb_").any(|(i, _)| {
                let rest = &s[i + 5..];
                let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
                digits > 0 && rest[digits..].strip_prefix('.').is_some_and(key)
            })
            || s.as_bytes()
                .windows(self.agent.len())
                .any(|part| constant_time_eq(part, self.agent.as_bytes()))
    }

    fn respond(&self, result: rvw_core::Result<Value>) -> Response {
        let err = match result {
            Ok(v) => return json_response(StatusCode::OK, v),
            Err(e) => e,
        };
        let (status, code) = match err {
            Error::Missing(_) | Error::Removed => (StatusCode::NOT_FOUND, "missing"),
            Error::Descriptors => (StatusCode::SERVICE_UNAVAILABLE, "exhausted"),
            Error::Locked(_) => (StatusCode::SERVICE_UNAVAILABLE, "internal"),
            Error::File(_) => (StatusCode::INTERNAL_SERVER_ERROR, "internal"),
            Error::SettingsConflict(_)
            | Error::Conflict(_)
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
async fn refuse(body: Body) -> Response {
    discard(body).await;
    unauthorized()
}

fn unauthorized() -> Response {
    failure(
        StatusCode::UNAUTHORIZED,
        "unauthorized",
        "Authentication required",
    )
}

async fn agent(
    State(mut api): State<Api>,
    waits: Option<axum::Extension<Arc<tokio::sync::Semaphore>>>,
    Path(name): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers();
    let mut auth = headers.get_all(header::AUTHORIZATION).iter();
    if auth
        .next()
        .and_then(|h| h.to_str().ok())
        .and_then(|h| h.strip_prefix("Bearer "))
        .is_none_or(|key| !constant_time_eq(key.as_bytes(), api.agent.as_bytes()))
        || auth.next().is_some()
        || headers.contains_key("x-rvw-browser")
        || headers.contains_key(header::COOKIE)
    {
        return refuse(request.into_body()).await;
    }
    let cli = headers
        .get("x-rvw-command-line")
        .and_then(|v| Some(v.to_str().ok()?.to_owned()));
    // Only the authenticated private CLI transport can omit the session.
    let command_line =
        waits.is_some() && !headers.contains_key("x-rvw-session") && cli.as_deref() == Some("1");
    let mut sessions = headers.get_all("x-rvw-session").iter();
    let session = sessions
        .next()
        .and_then(|s| s.to_str().ok())
        .unwrap_or_default()
        .trim();
    if api.sensitive(session) {
        discard(request.into_body()).await;
        return failure(StatusCode::BAD_REQUEST, "invalid", CREDENTIAL);
    }
    let session = rvw_core::AgentSession::new(session.to_owned())
        .ok()
        .filter(|_| sessions.next().is_none());
    if session.is_none() && !command_line {
        discard(request.into_body()).await;
        return failure(
            StatusCode::BAD_REQUEST,
            "invalid",
            "Supply a nonempty caller session",
        );
    };
    let body = match Bytes::from_request(request, &api).await {
        Ok(body) => body,
        Err(error) => return error.into_response(),
    };
    if name == "schema" {
        let _ = api.settings.reload().await;
        let snapshot = api.settings.snapshot();
        return json_response(
            StatusCode::OK,
            json!({"instructions":snapshot.instructions(),"operations":operations::OPERATIONS.iter().map(|op|snapshot.tool(op)).collect::<Vec<_>>()}),
        );
    }
    if command_line && name == "explore" {
        return match parse(&api, &body) {
            Ok(input) => {
                let mut result = api.explore(input).await;
                api.instruct(&mut result);
                api.respond(result)
            }
            Err(message) => failure(StatusCode::BAD_REQUEST, "invalid", &message),
        };
    }
    let Some(op) = operations::OPERATIONS.iter().find(|op| op.name == name) else {
        return failure(StatusCode::NOT_FOUND, "missing", "Unknown agent operation");
    };
    let input = match parse(&api, &body) {
        Ok(input) => input,
        Err(message) => return failure(StatusCode::BAD_REQUEST, "invalid", &message),
    };
    // Never park a wait in the slots reserved for short commands. At the
    // file budget, still check for events and return the usual poll cursor.
    let _permit = if let Some(axum::Extension(waits)) = waits
        && op.action == operations::Action::Wait
    {
        let permit = waits.try_acquire_owned().ok();
        if permit.is_none() {
            api.wait_limit = Some(Duration::ZERO);
        }
        permit
    } else {
        None
    };
    let project = input.get("repo").is_some() && input.get("review_id").is_none();
    let caller = next::Caller {
        session: session.as_ref().map_or("", |s| s.name()).to_owned(),
        command_line: cli.is_some(),
        named: match cli.as_deref() {
            Some(cli) => cli != "unnamed",
            None => input["caller"].is_string() || input["session"].is_string(),
        },
    };
    let mut result = if let Some(session) = session {
        api.dispatch(op, session, input).await
    } else {
        api.command_line(op, input).await
    };
    if matches!(
        op.action,
        operations::Action::Submit | operations::Action::Revise | operations::Action::Amend
    ) {
        // The file lists of a large repository. The reply does not wait for it.
        tokio::task::spawn_blocking(crate::viewer::trim);
    }
    if let Ok(value) = &mut result {
        api.next(op.action, &caller, value).await;
    }
    let opened = |v: &Value| op.action == operations::Action::Show || v["opening"] == true;
    if op.action == operations::Action::Submit || project && result.as_ref().is_ok_and(opened) {
        api.instruct(&mut result);
    }
    // Every test that calls an operation also checks its declared format,
    // and fails with this error where it differs.
    if cfg!(debug_assertions)
        && let Ok(value) = &result
        && let Some(found) = op.mismatch(value)
    {
        let message = format!(
            "{} result does not match its declared format: {found}",
            op.name
        );
        result = Err(rvw_core::Error::Permanent(message));
    }
    api.respond(result)
}

const CREDENTIAL: &str =
    "Input refused because it looks like it contains a Review Master credential";

fn parse(api: &Api, body: &Bytes) -> Result<Value, String> {
    let operations::RequestJson { value, repeated } =
        serde_json::from_slice(body).map_err(|_| "Expected a JSON object")?;
    if let Some(field) = repeated {
        return Err(if api.sensitive(&field) {
            CREDENTIAL.into()
        } else {
            operations::duplicate(&field)
        });
    }
    if !value.is_object() {
        return Err("Expected a JSON object".into());
    }
    if api.sensitive(&value.to_string()) {
        return Err(CREDENTIAL.into());
    }
    Ok(value)
}

fn browser_credentials(headers: &HeaderMap) -> Option<(i64, [u8; 32])> {
    let mut credentials = headers.get_all("x-rvw-browser").iter();
    let (id, key) = credentials
        .next()?
        .to_str()
        .ok()?
        .strip_prefix("rvwb_")?
        .split_once('.')?;
    if key.len() != 64 || credentials.next().is_some() {
        return None;
    }
    Some((id.parse().ok()?, *blake3::hash(key.as_bytes()).as_bytes()))
}

async fn inbox(State(api): State<Api>, Path(after): Path<String>, headers: HeaderMap) -> Response {
    // Same-origin GETs normally omit Origin. The shared listener also checks
    // Host, any supplied Origin and Fetch Metadata before dispatch.
    let local_fetch = !headers.contains_key(header::ORIGIN)
        && !headers.contains_key(header::AUTHORIZATION)
        && headers
            .get("sec-fetch-site")
            .is_some_and(|v| v == "same-origin");
    if !local_fetch && !same_origin(&api, &headers) {
        return unauthorized();
    }
    let Some((id, digest)) = browser_credentials(&headers) else {
        return unauthorized();
    };
    match api.store.authenticate_browser(id, digest, false).await {
        Ok(Some(_)) => (),
        Ok(None) => return unauthorized(),
        Err(error) => return api.respond(Err(error)),
    }
    api.respond(
        async {
            let (queue, history, cursor, arrivals) = api.store.inbox_since(after).await?;
            Ok(json!({
                "queue": queue,
                "history": history,
                "repositories": api.repositories().await?,
                "lists": api.store.reading_lists(None).await?,
                "cursor": cursor,
                "arrivals": arrivals,
            }))
        }
        .await,
    )
}

async fn owner(State(api): State<Api>, Path(name): Path<String>, request: Request) -> Response {
    // Browser streams use the public listener. A paired local program
    // cannot turn a short private command slot into another long poll.
    if matches!(name.as_str(), "settings_events" | "events" | "viewer_offer")
        && request
            .extensions()
            .get::<Arc<tokio::sync::Semaphore>>()
            .is_some()
    {
        return refuse(request.into_body()).await;
    }
    let headers = request.headers();
    if !same_origin(&api, headers) {
        return refuse(request.into_body()).await;
    }
    let Some((id, digest)) = browser_credentials(headers) else {
        return refuse(request.into_body()).await;
    };
    let browser = match api.store.authenticate_browser(id, digest, true).await {
        Ok(Some(browser)) => browser,
        Ok(None) => return refuse(request.into_body()).await,
        Err(e) => return api.respond(Err(e)),
    };
    let app = headers.contains_key("x-rvw-window");
    let body = match Bytes::from_request(request, &api).await {
        Ok(body) => body,
        Err(error) => return error.into_response(),
    };
    let mut input = match parse(&api, &body) {
        Ok(input) => input,
        Err(message) => return failure(StatusCode::BAD_REQUEST, "invalid", &message),
    };
    if name == "viewer_state" {
        input["app"] = json!(app);
    }
    if name == "open_link" {
        let path = input["path"].as_str().unwrap_or_default();
        if !desktop::review_link(path) {
            return failure(
                StatusCode::BAD_REQUEST,
                "invalid",
                "Expected a review or item link",
            );
        }
        let shown = api.desktop.show(path).await;
        let opened = matches!(
            shown,
            Some(desktop::Shown::Opened | desktop::Shown::Offered)
        );
        return api.respond(Ok(json!({"opened": opened})));
    }
    if name == "settings_events" {
        let Some(after) = input["after"].as_i64().filter(|&id| id >= 0) else {
            return failure(
                StatusCode::BAD_REQUEST,
                "invalid",
                "Supply a nonnegative event position",
            );
        };
        let hold = Duration::from_millis(api.settings.snapshot().number("server.wait_ms") as u64);
        return api.respond(
            api.store
                .settings_events(after, hold)
                .await
                .map(|events| json!({"events":events})),
        );
    }
    if name == "search" {
        return match api.search(input).await {
            Ok(response) => response,
            Err(e) => api.respond(Err(e)),
        };
    }
    if matches!(
        name.as_str(),
        "file_rows"
            | "file_tree"
            | "markdown"
            | "navigation"
            | "symbols"
            | "source_lines"
            | "editor_status"
            | "open_editor"
    ) {
        return match api.viewer_request(&name, input).await {
            Ok(response) => response,
            Err(error) => api.respond(Err(error)),
        };
    }
    api.respond(api.owner(browser, &name, input).await)
}

fn same_origin(api: &Api, headers: &HeaderMap) -> bool {
    !headers.contains_key(header::AUTHORIZATION)
        && headers.get_all(header::ORIGIN).iter().count() == 1
        && headers
            .get(header::ORIGIN)
            .is_some_and(|v| v == api.origin.as_str())
}

async fn pair(State(api): State<Api>, headers: HeaderMap, body: Body) -> Response {
    if !same_origin(&api, &headers) {
        return refuse(body).await;
    }
    let mut ticket = [0; 5 + 64];
    if !drain_body(body, &mut ticket).await || !api.consume(&ticket) {
        return unauthorized();
    }
    let Ok(key) = random_key() else {
        return failure(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal",
            "Cannot create browser session",
        );
    };
    api.respond(
        api.store
            .pair_browser(*blake3::hash(key.as_bytes()).as_bytes())
            .await
            .map(|id| json!({"session":format!("rvwb_{id}.{key}")})),
    )
}

async fn review(State(api): State<Api>, uri: Uri, headers: HeaderMap) -> Response {
    if api.desktop.connected()
        && desktop::review_link(uri.path())
        // The window would drop the request for no stylesheet.
        && !matches!(uri.query(), Some("browser" | "stylesheet=off"))
        && !headers.contains_key("x-rvw-window")
        // A programmatic same-origin redirect (including browser pairing)
        // stays in that tab. A direct navigation or a clicked link can move.
        && (headers.get("sec-fetch-site").is_some_and(|v| v == "none")
            || headers.get("sec-fetch-user").is_some_and(|v| v == "?1"))
        && headers
            .get("sec-fetch-mode")
            .is_some_and(|v| v == "navigate")
        && headers
            .get("sec-fetch-dest")
            .is_some_and(|v| v == "document")
    {
        // The page itself knows a reload from a link, and starts the reader in place,
        // so that a tab keeps its scroll and layout.
        return axum::response::Html(include_str!("../../../client/dist/index.html").replacen(
            r#"<script type="module" crossorigin src="#,
            r#"<script type="module" src="/handoff.js" data-reader="#,
            1,
        ))
        .into_response();
    }
    asset(Uri::from_static("/")).await
}

pub(super) fn routes(api: Api) -> Router {
    Router::new()
        .route("/api/{name}",post(agent))
        .route("/owner/{name}",post(owner))
        .route("/owner/inbox/{after}",get(inbox))
        .route("/pair",post(pair).get(async || axum::response::Html(r#"<!doctype html><title>Review Master</title><script type="module" src="/pair.js"></script>Pairing…"#)))
        .route("/handoff.js", get(async || ([(header::CONTENT_TYPE,"text/javascript")], include_str!("handoff.js"))))
        .route("/r/{*path}",get(review))
        .with_state(api)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rvw_core::{Reply, Target};
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpStream,
        time::{sleep, timeout},
    };

    fn viewer_file(api: &Api, n: usize) -> PathBuf {
        api.directory
            .join(api.grant(&format!("view=vw_{n:032x}")).unwrap())
    }

    #[tokio::test(start_paused = true)]
    async fn overlapping_viewers_expire_and_redeem_independently() {
        let dir = tempfile::tempdir().unwrap();
        let api = Api::open(dir.path(), 0, "a".repeat(64)).await.unwrap();
        let first = viewer_file(&api, 1);
        sleep(Duration::from_secs(30)).await;
        let second = viewer_file(&api, 2);
        let manual = dir.path().join(api.grant("").unwrap());
        let third = viewer_file(&api, 3);
        for target in ["", "rv_ab"].map(|t| format!("{t}?stylesheet=off")) {
            let page = std::fs::read_to_string(dir.path().join(api.grant(&target).unwrap()));
            assert!(page.unwrap().contains(&format!("/{target}\")")));
        }
        assert!(api.grant("rv_ab?stylesheet=on").is_err());
        let next = dir.path().join(api.grant("rv_ab").unwrap());
        assert!(!manual.exists());
        assert!(first.exists() && second.exists() && third.exists());
        let html = std::fs::read_to_string(&third).unwrap();
        let ticket = html.split_once('#').unwrap().1.split('/').next().unwrap();
        assert!(api.consume(ticket.as_bytes()));
        assert!(!api.consume(ticket.as_bytes()));
        assert!(!third.exists());
        sleep(Duration::from_secs(31)).await;
        tokio::task::yield_now().await;
        assert!(!first.exists());
        assert!(second.exists() && next.exists());
        api.finish_launch(&format!("vw_{:032x}", 2), false);
        assert!(!second.exists() && next.exists());
    }

    #[tokio::test]
    async fn full_viewer_queue_preserves_pending_files_until_revoked() {
        let dir = tempfile::tempdir().unwrap();
        let api = Api::open(dir.path(), 0, "a".repeat(64)).await.unwrap();
        let files: Vec<_> = (0..MAX_PENDING_VIEWERS)
            .map(|n| viewer_file(&api, n))
            .collect();
        assert!(
            api.grant(&format!("view=vw_{:032x}", MAX_PENDING_VIEWERS))
                .is_err()
        );
        let manual = dir.path().join(api.grant("").unwrap());
        let desktop = api.desktop_ticket().unwrap();
        assert!(files.iter().all(|f| f.exists()));
        api.revoke(None).await.unwrap();
        assert!(files.iter().all(|f| !f.exists()));
        assert!(!manual.exists() && !api.consume(desktop.as_bytes()));
        assert!(viewer_file(&api, 0).exists());
    }

    #[tokio::test(start_paused = true)]
    async fn independent_single_use_desktop_tickets() {
        let dir = tempfile::tempdir().unwrap();
        let api = Api::open(dir.path(), 0, "a".repeat(64)).await.unwrap();
        let path = dir.path().join(api.grant("").unwrap());
        let ticket = api.desktop_ticket().unwrap();
        assert!(api.consume(ticket.as_bytes()));
        assert!(!api.consume(ticket.as_bytes()));
        assert!(path.exists());
        let ticket = api.desktop_ticket().unwrap();
        api.revoke(None).await.unwrap();
        assert!(!api.consume(ticket.as_bytes()));
        let ticket = api.desktop_ticket().unwrap();
        sleep(Duration::from_secs(61)).await;
        assert!(!api.consume(ticket.as_bytes()));
    }

    #[tokio::test(start_paused = true)]
    async fn expired_grant_is_rejected_even_before_cleanup() {
        let dir = tempfile::tempdir().unwrap();
        let api = Api::open(dir.path(), 0, "a".repeat(64)).await.unwrap();
        let path = dir.path().join(api.grant("").unwrap());
        let ticket = {
            let mut guard = api.grants.lock().unwrap();
            let grant = guard.first_mut().unwrap();
            grant.expires = Instant::now();
            grant.ticket.clone()
        };
        assert!(!api.consume(ticket.as_bytes()));
        sleep(Duration::from_secs(61)).await;
        tokio::task::yield_now().await;
        assert!(!path.exists());
    }

    fn wait_http(address: impl std::fmt::Display) -> String {
        let data = r#"{"session":"other","until":"response"}"#;
        format!(
            "POST /api/wait_for_feedback HTTP/1.1\r\nHost: {address}\r\nAuthorization: Bearer {}\r\nX-Rvw-Session: listener\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{data}",
            "a".repeat(64),
            data.len()
        )
    }

    async fn wait_request(port: u16) -> TcpStream {
        let address = address(port);
        let mut stream = TcpStream::connect(address).await.unwrap();
        let request = wait_http(address);
        stream.write_all(request.as_bytes()).await.unwrap();
        stream
    }

    #[tokio::test]
    async fn exhausted_private_wait_budget_still_serves_a_poll() {
        let dir = tempfile::tempdir().unwrap();
        let listener = bind(0).await.unwrap();
        let addr = listener.local_addr().unwrap();
        let api = Api::open(dir.path(), addr.port(), "a".repeat(64))
            .await
            .unwrap();
        let (send, recv) = mpsc::channel(1);
        let task = tokio::spawn(serve(
            listener,
            api,
            Limits {
                short: 4,
                public: 1,
                waits: 0,
            },
            recv,
            std::future::pending(),
        ));
        let (mut client, server) = UnixStream::pair().unwrap();
        send.send(BufReader::new(server)).await.unwrap();
        client.write_all(wait_http(addr).as_bytes()).await.unwrap();
        let mut response = String::new();
        timeout(Duration::from_secs(3), client.read_to_string(&mut response))
            .await
            .unwrap()
            .unwrap();
        assert!(
            response.contains("\"timed_out\":true") && response.contains("\"cursor\":null"),
            "{response}"
        );
        task.abort();
    }

    #[tokio::test]
    async fn poll_obeys_daemon_deadline_and_disconnect_releases_claim() {
        let tmp = tempfile::tempdir().unwrap();
        let listener = bind(0).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let mut api = Api::open(tmp.path(), port, "a".repeat(64)).await.unwrap();
        api.wait_limit = Some(Duration::from_millis(50));
        let short = tokio::spawn(serve(
            listener,
            api.clone(),
            Limits {
                short: 4,
                public: 16,
                waits: 16,
            },
            mpsc::channel(1).1,
            std::future::pending(),
        ));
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
            start.elapsed() >= api.wait_limit.unwrap() && response.contains("\"timed_out\":true"),
            "{response}"
        );
        short.abort();

        let listener = bind(0).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        api.wait_limit = Some(Duration::from_secs(30));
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
                "test".into(),
                false,
                false,
            )
            .await
            .unwrap();
        let long = tokio::spawn(serve(
            listener,
            api,
            Limits {
                short: 4,
                public: 16,
                waits: 16,
            },
            mpsc::channel(1).1,
            std::future::pending(),
        ));
        let stream = wait_request(port).await;
        // Claim only once the server has registered the waiter. Claiming
        // first lets a slow server miss the first expiry.
        timeout(Duration::from_secs(10), async {
            while !store.waiting("listener".into()).await.unwrap() {
                sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("waiter registered");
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
