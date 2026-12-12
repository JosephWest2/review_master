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
use include_dir::{Dir, include_dir};
use tokio::net::TcpListener;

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
                    .all(|h| h == "same-origin" || h == "none");
            let rejection = (!local).then(|| forbidden.clone());
            async move {
                let mut response = match rejection {
                    Some(message) => (StatusCode::FORBIDDEN, message).into_response(),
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

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown)
        .await?;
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
