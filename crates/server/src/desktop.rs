//! The window owns one connection to the private control socket. Dropping
//! either end disconnects it. Never acknowledge a handoff just for queueing it.
use crate::Api;
use anyhow::{Result, bail, ensure};
use std::{
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader},
    net::UnixStream,
    sync::{mpsc, oneshot, watch},
    time::timeout,
};

pub const SYSTEM_OPENER: &str = if cfg!(target_os = "macos") {
    "open"
} else {
    "xdg-open"
};

pub fn desktop_command(program: &str) -> std::process::Command {
    use std::{env, process::Stdio};
    let mut command = std::process::Command::new(program);
    for (key, _) in env::vars_os() {
        if key.as_encoded_bytes().starts_with(b"RVW_") {
            command.env_remove(key);
        }
    }
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    command
}

/// What a program needs to open a window in the person's desktop session. The values
/// change from one login to the next.
pub const DESKTOP_SESSION: &[&str] = &[
    "DBUS_SESSION_BUS_ADDRESS",
    "XDG_RUNTIME_DIR",
    "DISPLAY",
    "WAYLAND_DISPLAY",
    "XAUTHORITY",
    "XDG_CURRENT_DESKTOP",
    "XDG_SESSION_TYPE",
    "XDG_DATA_DIRS",
    "XDG_CONFIG_DIRS",
    "XMODIFIERS",
    "KDE_SESSION_VERSION",
];

// Keep agent credentials out of the detached daemon and editor. A foreground
// daemon may have inherited the caller's full environment.
pub fn desktop_environment(command: &mut std::process::Command) {
    command.env_clear();
    for key in [
        "HOME",
        "PATH",
        "LANG",
        "LC_ALL",
        "TMPDIR",
        "USER",
        "LOGNAME",
        "XDG_CONFIG_HOME",
        "XDG_DATA_HOME",
    ]
    .iter()
    .chain(DESKTOP_SESSION)
    {
        if let Some(value) = std::env::var_os(key) {
            command.env(key, value);
        }
    }
}

/// What the window did with a page. While someone types in it, a notice offers
/// the page instead.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shown {
    Opened,
    Offered,
    /// It is there and did not answer in time.
    Silent,
}

type Request = (String, oneshot::Sender<Shown>);

// As many as can ask at the same time, which the slots of the control socket limit.
const WAITING: usize = 16;

/// How long a window that runs has for a page. The answer still fits in the time
/// that a command waits for the control socket.
const PATIENCE: Duration = Duration::from_secs(8);
/// How long an app that was just started has until its page is there. It gives up
/// itself after as long.
pub const STARTING: Duration = Duration::from_secs(30);

#[derive(Clone)]
pub(crate) struct Desktop(Arc<watch::Sender<Option<mpsc::Sender<Request>>>>);

impl Default for Desktop {
    fn default() -> Self {
        Self(Arc::new(watch::channel(None).0))
    }
}

fn open(window: &Option<mpsc::Sender<Request>>) -> bool {
    window.as_ref().is_some_and(|tx| !tx.is_closed())
}

impl Desktop {
    pub fn connected(&self) -> bool {
        open(&self.0.borrow())
    }

    /// Nothing without a window, also when it closes before it has the page.
    pub async fn show(&self, path: &str) -> Option<Shown> {
        self.hand(path, PATIENCE).await
    }

    async fn hand(&self, path: &str, limit: Duration) -> Option<Shown> {
        let (tx, rx) = oneshot::channel();
        let window = self.0.borrow().clone()?;
        match window.try_send((path.to_owned(), tx)) {
            Ok(()) => {}
            Err(mpsc::error::TrySendError::Full(_)) => return Some(Shown::Silent),
            Err(mpsc::error::TrySendError::Closed(_)) => return None,
        }
        drop(window);
        match timeout(limit, rx).await {
            Ok(answer) => answer.ok(),
            Err(_) => Some(Shown::Silent),
        }
    }
}

// The command stops waiting after a while. A window that needs longer on a busy
// machine is still the window, so it stays connected.
async fn hand_over(
    mut stream: impl AsyncRead + AsyncWrite + Unpin,
    mut requests: mpsc::Receiver<Request>,
) -> Result<()> {
    loop {
        let (path, done) = tokio::select! {
            _ = stream.read_u8() => return Ok(()), // EOF or unexpected input
            Some(request) = requests.recv() => request,
        };
        if done.is_closed() {
            continue;
        }
        stream.write_all(format!("{path}\n").as_bytes()).await?;
        let shown = match stream.read_u8().await? {
            b'+' => Shown::Opened,
            b'-' => Shown::Offered,
            _ => bail!("Window did not open the link"),
        };
        let _ = done.send(shown);
    }
}

/// Ends a target for a window that opens without the person's own CSS.
pub const WITHOUT_STYLESHEET: &str = "?stylesheet=off";

impl Api {
    pub async fn desktop(&self, mut stream: BufReader<UnixStream>) -> Result<()> {
        let (tx, rx) = mpsc::channel(WAITING);
        // Whoever waits for this window sends it a page now, which it then opens first.
        let asked = self.desktop.0.receiver_count() > 0;
        let taken = !self.desktop.0.send_if_modified(|window| {
            let free = !open(window);
            if free {
                *window = Some(tx);
            }
            free
        });
        ensure!(!taken, "Window already connected");
        let ticket = self.desktop_ticket()?;
        let welcome = serde_json::json!({"origin": self.origin, "ticket": ticket, "asked": asked});
        stream.write_all(format!("{welcome}\n").as_bytes()).await?;
        let ended = hand_over(stream, rx).await;
        self.app_closed();
        ended
    }

    /// Nothing if no window runs.
    pub async fn open_window(&self, target: &str) -> Option<Shown> {
        self.hand_window(target, PATIENCE).await
    }

    /// The same for an app that is starting, once its window is there.
    pub async fn await_window(&self, target: &str) -> Option<Shown> {
        let late = tokio::time::Instant::now() + STARTING;
        let mut windows = self.desktop.0.subscribe();
        loop {
            let there = tokio::time::timeout_at(late, windows.wait_for(open)).await;
            there.ok()?.ok()?;
            let left = late.saturating_duration_since(tokio::time::Instant::now());
            // One that was closing can be the first to be there.
            if let Some(shown) = self.hand_window(target, left).await {
                return Some(shown);
            }
        }
    }

    async fn hand_window(&self, target: &str, limit: Duration) -> Option<Shown> {
        let path = if target.is_empty() || target == WITHOUT_STYLESHEET {
            format!("/{target}")
        } else if target.starts_with("view=vw_") || target.starts_with("explore=") {
            // A fragment-only load can fail while the queue is starting.
            // Give each handoff a fresh document so pagehide retires the old
            // viewer. Only the navigation number goes in the HTTP request.
            static NEXT: AtomicU64 = AtomicU64::new(1);
            let navigation = NEXT.fetch_add(1, Ordering::Relaxed);
            format!("/?view={navigation}#{target}")
        } else {
            format!("/r/{target}")
        };
        let shown = self.desktop.hand(&path, limit).await;
        if shown == Some(Shown::Offered)
            && let Some(view) = target.strip_prefix("view=")
        {
            self.offered(view);
        }
        shown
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

#[tokio::test(start_paused = true)]
async fn opens_at_the_same_moment_all_reach_the_window() {
    let (tx, rx) = mpsc::channel(WAITING);
    let desktop = Desktop(Arc::new(watch::channel(Some(tx)).0));
    let (stream, mut window) = tokio::io::duplex(64);
    tokio::spawn(hand_over(stream, rx));
    tokio::spawn(async move {
        let mut path = [0; 3];
        while window.read_exact(&mut path).await.is_ok() {
            window.write_all(b"+").await.unwrap();
        }
    });
    let opens = (0..15).map(|_| desktop.show("/a"));
    assert_eq!(
        futures_util::future::join_all(opens).await,
        [Some(Shown::Opened); 15]
    );
}

#[tokio::test(start_paused = true)]
async fn a_slow_window_stays_the_window() {
    let (tx, rx) = mpsc::channel(8);
    let desktop = Desktop(Arc::new(watch::channel(Some(tx)).0));
    let (stream, mut window) = tokio::io::duplex(64);
    tokio::spawn(hand_over(stream, rx));
    let mut path = [0; 3];
    assert_eq!(desktop.show("/a").await, Some(Shown::Silent));
    window.read_exact(&mut path).await.unwrap();
    assert_eq!(&path, b"/a\n");
    window.write_all(b"+").await.unwrap();
    let (shown, ()) = tokio::join!(desktop.show("/b"), async {
        window.read_exact(&mut path).await.unwrap();
        window.write_all(b"-").await.unwrap();
    });
    assert_eq!(shown, Some(Shown::Offered));
    assert_eq!(&path, b"/b\n");
}
