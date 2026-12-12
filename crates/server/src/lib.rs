//! Loopback HTTP service and embedded web client.

mod api;
mod dispatch;
pub mod operations;
pub use api::Api;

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
    net::{TcpListener, UnixStream},
    sync::{mpsc, watch},
    task::JoinSet,
};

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

async fn discard(body: Body) {
    let mut frames = Limited::new(body, 2 << 20);
    while let Some(Ok(_)) = frames.frame().await {}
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

pub async fn serve(
    listener: TcpListener,
    api: Api,
    limit: usize,
    mut private: mpsc::Receiver<UnixStream>,
    shutdown: impl Future<Output = ()> + Send + 'static,
) -> Result<()> {
    let authority = listener.local_addr()?.to_string();
    let origin = format!("http://{authority}");
    let forbidden = format!("Use {origin}/ from the same origin or open it directly.\n");
    let app = api::routes(api)
        .route("/health", get(async || "ok\n"))
        .fallback(get(asset))
        .layer(middleware::from_fn(move |request: Request, next: Next| {
            let headers = request.headers();
            // A private file opens this public page as a top-level navigation.
            let landing = request.method() == axum::http::Method::GET
                && request.uri().path() == "/pair"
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
            async move {
                let mut response = match rejection {
                    Some(message) => {
                        // Closing with an unread POST body can reset the connection
                        // before the client receives the refusal. Bound both costs.
                        let _ = tokio::time::timeout(
                            Duration::from_secs(5),
                            discard(request.into_body()),
                        )
                        .await;
                        (StatusCode::FORBIDDEN, message).into_response()
                    }
                    None => match tokio::time::timeout(
                        std::time::Duration::from_secs(90),
                        next.run(request),
                    )
                    .await
                    {
                        Ok(response) => response,
                        Err(_) => api::failure(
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
                response.headers_mut().insert(
                    header::CONTENT_SECURITY_POLICY,
                    header::HeaderValue::from_static(CSP),
                );
                response
            }
        }));

    // CLI and MCP traffic uses the private socket with the same HTTP router,
    // authentication and deadlines. Public connections cannot take its slots.
    let mut connections = JoinSet::new();
    let mut commands = JoinSet::new();
    let mut retry = AcceptRetry::default();
    let (stop, drain) = watch::channel(());
    tokio::pin!(shutdown);
    loop {
        tokio::select! {
            _ = &mut shutdown => break,
            _ = connections.join_next(), if !connections.is_empty() => {},
            _ = commands.join_next(), if !commands.is_empty() => {},
            Some(stream) = private.recv(), if commands.len()<16 => {
                commands.spawn(connection(stream,app.clone(),drain.clone()));
            }
            (stream,_) = retry.accept(|| listener.accept()) => {
                // An idle peer can observe EOF before join_next wins the select.
                while connections.try_join_next().is_some() {}
                if connections.len()<limit {
                    connections.spawn(connection(stream,app.clone(),drain.clone()));
                }
            }
        }
    }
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
) {
    // Hyper restarts this timer on every idle transition, including keep-alive.
    let connection = hyper::server::conn::http1::Builder::new()
        .timer(TokioTimer::new())
        .header_read_timeout(Duration::from_secs(5))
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
    (
        [(header::CONTENT_TYPE, mime.as_ref())],
        Body::from(file.contents()),
    )
        .into_response()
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
}
