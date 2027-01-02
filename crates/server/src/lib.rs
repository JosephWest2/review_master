//! Loopback HTTP service and embedded web client.

mod api;
mod desktop;
mod dispatch;
mod editors;
mod indexing;
mod next;
pub mod operations;
mod scip;
pub mod settings;
mod turns;
mod viewer;
mod write_deadline;
pub use api::Api;
pub use desktop::{
    DESKTOP_SESSION, STARTING, SYSTEM_OPENER, Shown, WITHOUT_STYLESHEET, desktop_command,
    desktop_environment,
};
pub use indexing::{ENVIRONMENT as INDEXER_ENVIRONMENT, navigation_requirements};
pub use viewer::{COLOUR_HELPER, colour_helper};
use write_deadline::WriteDeadline;

use std::net::{Ipv4Addr, SocketAddrV4};

use anyhow::{Context, Result};
use axum::{
    Router,
    body::Body,
    extract::Request,
    http::{StatusCode, Uri, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::get,
};
use http_body_util::{BodyExt, Limited};
use hyper_util::{
    rt::{TokioIo, TokioTimer},
    service::TowerToHyperService,
};
use include_dir::{Dir, include_dir};
use std::time::Duration;
use tokio::{
    io::BufReader,
    net::{TcpListener, UnixStream},
    sync::{mpsc, watch},
    task::JoinSet,
};

/// Leave the normal request budget for validation and unpacking in addition
/// to the installer's download deadline. CLI and MCP share this budget.
pub fn request_timeout(path: &str) -> Duration {
    let normal = Duration::from_secs(90);
    match path {
        "/api/install_indexer" | "/owner/install_indexer" => normal + indexing::DOWNLOAD_TIMEOUT,
        // It lasts as long as the notice that it is about.
        "/owner/viewer_offer" => Duration::MAX,
        _ => normal,
    }
}

pub fn address(port: u16) -> SocketAddrV4 {
    SocketAddrV4::new(Ipv4Addr::LOCALHOST, port)
}

static CLIENT: Dir<'_> = include_dir!("$CARGO_MANIFEST_DIR/../../client/dist");

pub async fn bind(port: u16) -> Result<TcpListener> {
    TcpListener::bind(address(port))
        .await
        .with_context(|| format!("cannot listen on {}", address(port)))
}

const CSP: &str = "default-src 'self'; object-src 'none'; frame-ancestors 'none'; base-uri 'none'";

// Discard refused bodies a frame at a time so the peer can read the
// refusal before close. Pairing alone carries a fixed-size key in the body.
async fn drain_body(body: Body, mut key: &mut [u8]) -> bool {
    tokio::time::timeout(Duration::from_secs(5), async {
        let mut frames = Limited::new(body, 2 << 20);
        let mut fits = true;
        while let Some(frame) = frames.frame().await {
            let Ok(frame) = frame else { return false };
            if let Ok(bytes) = frame.into_data() {
                if let Some(dst) = key.split_off_mut(..bytes.len()) {
                    dst.copy_from_slice(&bytes);
                } else {
                    fits = false;
                }
            }
        }
        fits && key.is_empty()
    })
    .await
    .unwrap_or(false)
}

async fn discard(body: Body) {
    drain_body(body, &mut []).await;
}

/// A failed accept is local to the listener. Remember error kinds across
/// successes so intermittent failures cannot fill the daemon log.
#[derive(Default)]
pub struct AcceptRetry {
    reported: std::collections::HashSet<std::io::ErrorKind>,
    delay: Duration,
    resume: Option<tokio::time::Instant>,
}

impl AcceptRetry {
    pub async fn accept<T, F: Future<Output = std::io::Result<T>>>(
        &mut self,
        mut next: impl FnMut() -> F,
    ) -> T {
        loop {
            if let Some(at) = self.resume {
                tokio::time::sleep_until(at).await;
                self.resume = None;
            }
            match next().await {
                Ok(stream) => {
                    self.delay = Duration::ZERO;
                    return stream;
                }
                Err(error) => {
                    if self.reported.insert(error.kind()) {
                        eprintln!("Accept failed, retrying: {error}");
                    }
                    self.delay =
                        (self.delay * 2).clamp(Duration::from_millis(10), Duration::from_secs(1));
                    self.resume = Some(tokio::time::Instant::now() + self.delay);
                }
            }
        }
    }
}

pub use rvw_core::{Error, Store};
pub use rvw_git::{limit_children, repository_at};

pub struct Limits {
    pub public: usize,
    pub waits: usize,
    pub short: usize,
}

pub async fn serve(
    listener: TcpListener,
    api: Api,
    limits: Limits,
    mut private: mpsc::Receiver<BufReader<UnixStream>>,
    shutdown: impl Future<Output = ()> + Send + 'static,
) -> Result<()> {
    let authority = listener.local_addr()?.to_string();
    let origin = format!("http://{authority}");
    let forbidden = format!("Use {origin}/ from the same origin or open it directly.\n");
    let settings = api.settings.clone();
    let (stop, drain) = watch::channel(());
    let polls = drain.clone();
    let builds = api.builds.clone();
    let idle = tokio::spawn(async {
        loop {
            tokio::time::sleep(Duration::from_secs(15)).await;
            let _ = tokio::task::spawn_blocking(|| {
                if rvw_git::forget(Duration::from_secs(45)) {
                    viewer::trim();
                }
            })
            .await;
        }
    });
    let app = api::routes(api)
        .route("/health", get(async || "ok\n"))
        .fallback(get(asset))
        .layer(middleware::from_fn(move |request: Request, next: Next| {
            let headers = request.headers();
            // Public landing pages only. A cross-site review link needs a user click.
            let landing = request.method() == axum::http::Method::GET
                && (request.uri().path() == "/pair"
                    || (desktop::review_link(request.uri().path())
                        && headers.get("sec-fetch-user").is_some_and(|v| v == "?1")))
                && headers
                    .get("sec-fetch-mode")
                    .is_some_and(|v| v == "navigate")
                && headers
                    .get("sec-fetch-dest")
                    .is_some_and(|v| v == "document");
            let local = headers.get_all(header::HOST).iter().count() == 1
                && headers
                    .get(header::HOST)
                    .is_some_and(|h| h == authority.as_str())
                && headers
                    .get_all(header::ORIGIN)
                    .iter()
                    .all(|h| h == origin.as_str())
                && headers
                    .get_all("sec-fetch-site")
                    .iter()
                    .all(|h| h == "same-origin" || h == "none" || landing);
            let rejection = (!local).then(|| forbidden.clone());
            // A live viewer or a waiting agent normally has a poll open for
            // longer than the shutdown budget. Interrupt only those reads so
            // active writes can drain and SQLite can finish its checkpoint.
            let poll = matches!(
                request.uri().path(),
                "/owner/events"
                    | "/owner/settings_events"
                    | "/owner/viewer_offer"
                    | "/api/wait_for_feedback"
            );
            let mut closing = polls.clone();
            let budget = request_timeout(request.uri().path());
            async move {
                let mut response = match rejection {
                    Some(message) => {
                        discard(request.into_body()).await;
                        (StatusCode::FORBIDDEN, message).into_response()
                    }
                    None => tokio::select! {
                        response = next.run(request) => response,
                        _ = closing.changed(), if poll => api::failure(
                            StatusCode::SERVICE_UNAVAILABLE,
                            "stopped",
                            "The daemon is stopping",
                        ),
                        _ = tokio::time::sleep(budget) => api::failure(
                            StatusCode::REQUEST_TIMEOUT,
                            "timeout",
                            "Request timed out",
                        ),
                    },
                };
                response.headers_mut().insert(
                    "cross-origin-resource-policy",
                    header::HeaderValue::from_static("same-origin"),
                );
                response.headers_mut().insert(
                    header::X_CONTENT_TYPE_OPTIONS,
                    header::HeaderValue::from_static("nosniff"),
                );
                response
                    .headers_mut()
                    .entry(header::CONTENT_SECURITY_POLICY)
                    .or_insert(header::HeaderValue::from_static(CSP));
                response
            }
        }));

    // CLI and MCP traffic uses the private socket with the same HTTP router,
    // authentication and deadlines. Public connections cannot take its slots.
    let private_settings = settings.clone();
    let private_app = app
        .clone()
        .layer(middleware::from_fn(move |request: Request, next: Next| {
            let budget = Duration::from_millis(
                private_settings.snapshot().number("server.private_read_ms") as u64,
            );
            async move {
                use futures_util::{StreamExt, stream};
                // Bound the whole body, including authenticated requests. The
                // handler itself may take much longer, particularly for waits.
                let deadline = tokio::time::Instant::now() + budget;
                let (parts, body) = request.into_parts();
                let body = stream::unfold(body.into_data_stream(), move |mut stream| async move {
                    let item = match tokio::time::timeout_at(deadline, stream.next()).await {
                        Ok(item) => item?,
                        Err(_) => Err(axum::Error::new(std::io::Error::from(
                            std::io::ErrorKind::TimedOut,
                        ))),
                    };
                    Some((item, stream))
                });
                next.run(Request::from_parts(parts, Body::from_stream(body)))
                    .await
            }
        }))
        .layer(axum::Extension(std::sync::Arc::new(
            tokio::sync::Semaphore::new(limits.waits),
        )));
    let mut connections = JoinSet::new();
    let mut commands = JoinSet::new();
    let mut retry = AcceptRetry::default();
    tokio::pin!(shutdown);
    loop {
        tokio::select! {
            _ = &mut shutdown => break,
            _ = connections.join_next(), if !connections.is_empty() => {},
            _ = commands.join_next(), if !commands.is_empty() => {},
            Some(stream) = private.recv(), if commands.len()<limits.waits + limits.short => {
                commands.spawn(connection(WriteDeadline::new(stream),private_app.clone(),drain.clone(),Some(Duration::from_millis(settings.snapshot().number("server.private_read_ms") as u64))));
            }
            (stream,_) = retry.accept(|| listener.accept()) => {
                // An idle peer can observe EOF before join_next wins the select.
                while connections.try_join_next().is_some() {}
                if connections.len()<limits.public {
                    connections.spawn(connection(WriteDeadline::tcp(stream),app.clone(),drain.clone(),None));
                }
            }
        }
    }
    idle.abort();
    builds.stop();
    drop(listener);
    drop(stop);
    while connections.join_next().await.is_some() {}
    while commands.join_next().await.is_some() {}
    Ok(())
}

async fn connection(
    stream: impl tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
    app: Router,
    mut drain: watch::Receiver<()>,
    private: Option<Duration>,
) {
    // Hyper restarts this timer on every idle transition, including keep-alive.
    let connection = hyper::server::conn::http1::Builder::new()
        .timer(TokioTimer::new())
        // Bound Hyper's adaptive read buffer too, including during discard.
        .max_buf_size(if private.is_some() {
            16 * 1024
        } else {
            64 * 1024
        })
        .keep_alive(private.is_none())
        .header_read_timeout(private.unwrap_or(Duration::from_secs(5)))
        .serve_connection(TokioIo::new(stream), TowerToHyperService::new(app));
    tokio::pin!(connection);
    tokio::select! {
        _ = &mut connection => {},
        _ = drain.changed() => {
            connection.as_mut().graceful_shutdown();
            let _ = connection.await;
        }
    }
}

async fn asset(uri: Uri) -> Response {
    let path = match uri.path() {
        "/" => "index.html",
        path => path.trim_start_matches('/'),
    };
    let Some(file) = CLIENT.get_file(path) else {
        return StatusCode::NOT_FOUND.into_response();
    };

    let mime = mime_guess::from_path(path).first_or_octet_stream();
    let mut response = (
        [(header::CONTENT_TYPE, mime.as_ref())],
        Body::from(file.contents()),
    )
        .into_response();
    if path == "diagram.html" {
        // Only the isolated drawing surface may be framed. The build pins
        // its script hash and denies access to the reader and the network.
        response.headers_mut().insert(
            header::CONTENT_SECURITY_POLICY,
            header::HeaderValue::from_static(include_str!("../../../client/dist/diagram.csp")),
        );
    }
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use hyper::body::{Bytes, Frame};
    use std::{
        pin::Pin,
        task::{Context, Poll},
    };

    #[tokio::test(start_paused = true)]
    async fn accept_retries_with_backoff_and_resets_after_success() {
        let mut retry = AcceptRetry::default();
        let start = tokio::time::Instant::now();
        let mut errors = [
            std::io::ErrorKind::ConnectionAborted,
            std::io::ErrorKind::ConnectionAborted,
            std::io::ErrorKind::Other,
        ]
        .into_iter();
        retry
            .accept(|| std::future::ready(errors.next().map_or(Ok(()), |kind| Err(kind.into()))))
            .await;
        assert_eq!(retry.reported.len(), 2);
        assert_eq!(retry.delay, Duration::ZERO);
        assert!(start.elapsed() >= Duration::from_millis(70));
    }

    struct Chunks(Bytes, usize);
    impl hyper::body::Body for Chunks {
        type Data = Bytes;
        type Error = std::convert::Infallible;
        fn poll_frame(
            mut self: Pin<&mut Self>,
            _: &mut Context<'_>,
        ) -> Poll<Option<Result<Frame<Bytes>, Self::Error>>> {
            assert!(self.0.is_unique(), "previous chunk still buffered");
            self.1 += 1;
            assert!(self.1 <= 33, "read beyond the size limit");
            Poll::Ready(Some(Ok(Frame::data(self.0.clone()))))
        }
    }

    #[tokio::test]
    async fn refused_body_drops_each_chunk_before_reading_the_next() {
        discard(Body::new(Chunks(Bytes::from(vec![1; 65536]), 0))).await;
    }

    #[tokio::test]
    async fn unauthenticated_routes_never_collect_the_body() {
        use hyper::service::Service;
        let dir = tempfile::tempdir().unwrap();
        let api = Api::open(dir.path(), 0, "a".repeat(64)).await.unwrap();
        let service = TowerToHyperService::new(api::routes(api));
        for path in ["/api/list_reviews", "/owner/comment", "/pair"] {
            let request = Request::post(path)
                .header("origin", "http://127.0.0.1:0")
                .body(Body::new(Chunks(Bytes::from(vec![1; 65536]), 0)))
                .unwrap();
            assert_eq!(
                service.call(request).await.unwrap().status(),
                StatusCode::UNAUTHORIZED
            );
        }
    }

    #[tokio::test(start_paused = true)]
    async fn write_deadline_starts_only_when_the_peer_stops_reading() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let app = Router::new().route(
            "/",
            get(async || {
                tokio::time::sleep(Duration::from_secs(45)).await;
                "x".repeat(4096)
            }),
        );
        let (_stop, drain) = watch::channel(());
        for reads in [false, true] {
            let (mut peer, socket) = tokio::io::duplex(256);
            peer.write_all(b"GET / HTTP/1.1\r\nHost: test\r\nConnection: close\r\n\r\n")
                .await
                .unwrap();
            let task = tokio::spawn(connection(
                WriteDeadline::new(socket),
                app.clone(),
                drain.clone(),
                None,
            ));
            let start = tokio::time::Instant::now();
            if reads {
                let mut response = String::new();
                peer.read_to_string(&mut response).await.unwrap();
                assert!(response.ends_with(&"x".repeat(4096)));
            }
            tokio::time::timeout(Duration::from_secs(52), task)
                .await
                .unwrap()
                .unwrap();
            assert_eq!(start.elapsed().as_secs(), if reads { 45 } else { 50 });
        }
    }

    #[tokio::test(start_paused = true)]
    async fn slow_reader_gets_the_whole_large_response() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        const SIZE: usize = 18_000_000;
        let app = Router::new().route("/", get(async || "v".repeat(SIZE)));
        let (_stop, drain) = watch::channel(());
        let (mut peer, socket) = tokio::io::duplex(64 * 1024);
        peer.write_all(b"GET / HTTP/1.1\r\nHost: test\r\nConnection: close\r\n\r\n")
            .await
            .unwrap();
        let task = tokio::spawn(connection(WriteDeadline::new(socket), app, drain, None));
        let mut response = Vec::new();
        let mut buf = [0; 40 * 1024];
        loop {
            let n = peer.read(&mut buf).await.unwrap();
            if n == 0 {
                break;
            }
            response.extend_from_slice(&buf[..n]);
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
        task.await.unwrap();
        let body = String::from_utf8(response).unwrap();
        assert_eq!(body.split_once("\r\n\r\n").unwrap().1.len(), SIZE);
    }
}

pub mod navigation;
