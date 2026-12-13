//! The window owns one connection to the private control socket. Dropping
//! either end disconnects it. Never acknowledge a handoff just for queueing it.
use crate::Api;
use anyhow::{Result, ensure};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt, BufReader},
    net::UnixStream,
    sync::{mpsc, oneshot},
    time::timeout,
};

type Request = (String, oneshot::Sender<()>);

#[derive(Default, Clone)]
pub(crate) struct Desktop(Arc<Mutex<Option<mpsc::Sender<Request>>>>);

impl Desktop {
    pub fn connected(&self) -> bool {
        self.0
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|tx| !tx.is_closed())
    }

    pub async fn show(&self, path: &str) -> bool {
        let (tx, rx) = oneshot::channel();
        let sent = self
            .0
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|sender| sender.try_send((path.to_owned(), tx)).is_ok());
        sent && matches!(timeout(Duration::from_secs(4), rx).await, Ok(Ok(())))
    }
}

impl Api {
    pub async fn desktop(&self, mut stream: BufReader<UnixStream>) -> Result<()> {
        let (tx, mut rx) = mpsc::channel(8);
        {
            let mut window = self.desktop.0.lock().unwrap();
            ensure!(
                window.as_ref().is_none_or(|sender| sender.is_closed()),
                "Window already connected"
            );
            *window = Some(tx);
        }
        let welcome = serde_json::json!({"origin": self.origin, "ticket": self.desktop_ticket()?});
        stream.write_all(format!("{welcome}\n").as_bytes()).await?;
        loop {
            let (path, done) = tokio::select! {
                _ = stream.read_u8() => break, // EOF or unexpected input
                Some(request) = rx.recv() => request,
            };
            if done.is_closed() {
                continue;
            }
            timeout(Duration::from_secs(4), async {
                stream.write_all(format!("{path}\n").as_bytes()).await?;
                ensure!(
                    stream.read_u8().await? == b'+',
                    "Window did not open the link"
                );
                Ok::<_, anyhow::Error>(())
            })
            .await??;
            let _ = done.send(());
        }
        Ok(())
    }

    pub async fn open_window(&self, target: &str) -> bool {
        let path = if target.is_empty() {
            "/".to_owned()
        } else if target.starts_with("view=vw_") {
            // Even if the previous viewer is still starting, load a new
            // document so pagehide retires it and startup reads the new handle.
            // Only the navigation number belongs in the HTTP request.
            static NEXT: AtomicU64 = AtomicU64::new(1);
            let navigation = NEXT.fetch_add(1, Ordering::Relaxed);
            format!("/?view={navigation}#{target}")
        } else if target.starts_with("explore=") {
            format!("/#{target}")
        } else {
            format!("/r/{target}")
        };
        self.desktop.show(&path).await
    }
}

pub fn review_link(path: &str) -> bool {
    let Some(rest) = path.strip_prefix("/r/rv_") else {
        return false;
    };
    let (review, item) = rest
        .split_once('/')
        .map_or((rest, None), |(r, i)| (r, Some(i)));
    !review.is_empty()
        && review.len() <= 16
        && review.bytes().all(|b| b.is_ascii_hexdigit())
        && item.is_none_or(crate::dispatch::valid_item_id)
}

#[test]
fn only_review_and_item_links() {
    assert!(review_link("/r/rv_a"));
    assert!(review_link("/r/rv_123/it_a"));
    assert!(review_link("/r/rv_1/allocate"));
    assert!(review_link("/r/rv_ab/Follow_Stock-Order_42"));
    for link in [
        "/r/rv_",
        "/r/rv_a/",
        "/r/rv_a/why?",
        "/r/rv_a/%2f",
        "/r/rv_a/bad.item",
        "/r/rv_a/it_1/x",
        "/r/rv_1?x",
        "//example.org",
        "/r/rv_1\n",
        "/r/rv_1/../pair",
    ] {
        assert!(!review_link(link));
    }
}
