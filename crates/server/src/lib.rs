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
use hyper_util::{
    rt::{TokioIo, TokioTimer},
    service::TowerToHyperService,
};
use include_dir::{Dir, include_dir};
use std::time::Duration;
use tokio::{net::TcpListener, sync::watch, task::JoinSet};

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

pub async fn serve(
    listener: TcpListener,
    api: Api,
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
                            axum::body::to_bytes(request.into_body(), 2 << 20),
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

    // The middleware deadline starts only after Hyper has read the headers.
    let mut connections = JoinSet::new();
    let (stop, drain) = watch::channel(());
    tokio::pin!(shutdown);
    loop {
        tokio::select! {
            _ = &mut shutdown => break,
            _ = connections.join_next(), if !connections.is_empty() => {},
            incoming = listener.accept() => {
                let (stream, _) = incoming?;
                let service = TowerToHyperService::new(app.clone());
                let mut drain = drain.clone();
                connections.spawn(async move {
                    let connection = hyper::server::conn::http1::Builder::new()
                        .timer(TokioTimer::new())
                        .header_read_timeout(Duration::from_secs(5))
                        .serve_connection(TokioIo::new(stream), service);
                    tokio::pin!(connection);
                    tokio::select! {
                        _ = &mut connection => {},
                        _ = drain.changed() => {
                            connection.as_mut().graceful_shutdown();
                            let _ = connection.await;
                        }
                    }
                });
            }
        }
    }
    drop(listener);
    drop(stop);
    while connections.join_next().await.is_some() {}
    Ok(())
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
