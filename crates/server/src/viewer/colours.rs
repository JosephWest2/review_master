//! Colours that arrive after the first paint, for files without a grammar.
use super::*;
use rvw_intelligence::{Limit, Styles, fallback};
use std::{
    io::{Read, Write},
    process::Stdio,
    time::Instant,
};
use tokio::io::AsyncWriteExt;

/// How much processor time a file may take, so that a busy machine changes
/// nothing. Past it the file keeps the colours it has.
const TIME: Duration = Duration::from_secs(10);

/// A request that takes longer lets others start.
const QUICK: Duration = Duration::from_millis(500);

pub const COLOUR_HELPER: &str = "--colour-helper";
const USED_UP: i32 = 3;

/// The colours of a side, as far as they go.
#[derive(Default)]
pub(super) struct Late {
    pub(super) styles: Option<Styles>,
    pub(super) limit: Option<Limit>,
}

/// The other end of `colour`. It ends itself, so that it does not outlive a
/// daemon that was killed.
pub fn colour_helper(milliseconds: u64) -> bool {
    let limit = Duration::from_millis(milliseconds);
    std::thread::spawn(move || {
        let start = Instant::now();
        loop {
            std::thread::sleep(Duration::from_millis(20));
            let used = rustix::time::clock_gettime(rustix::time::ClockId::ProcessCPUTime);
            if Duration::new(used.tv_sec as u64, used.tv_nsec as u32) >= limit {
                std::process::exit(USED_UP);
            }
            if start.elapsed() >= 3 * limit {
                std::process::exit(1);
            }
        }
    });
    let mut input = String::new();
    if std::io::stdin().read_to_string(&mut input).is_err() {
        return false;
    }
    input.split_once('\n').is_some_and(|(definition, source)| {
        let mut out = std::io::stdout();
        // What is not written when the time is used up is lost.
        fallback::classes(definition, source, |line| {
            out.write_all(line).and_then(|()| out.flush()).is_ok()
        })
        .is_some()
    })
}

/// Runs in a process of its own, which also takes the engine's memory with it.
/// None is a failure that says nothing about the file.
async fn colour(definition: &str, source: &str) -> Option<Late> {
    let mut child = tokio::process::Command::new(std::env::current_exe().ok()?)
        .args([COLOUR_HELPER, &TIME.as_millis().to_string()])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .ok()?;
    // The helper reads everything before it writes. When it ends early, its
    // status says so.
    let mut pipe = child.stdin.take()?;
    let input = format!("{definition}\n{source}");
    let _ = pipe.write_all(input.as_bytes()).await;
    drop(pipe);
    let output = child.wait_with_output().await.ok()?;
    let limit = match output.status.code() {
        Some(0) => None,
        Some(USED_UP) => Some(Limit::Timeout),
        _ => return None,
    };
    Some(Late {
        styles: Some(fallback::styles(output.stdout, source)?),
        limit,
    })
}

impl Api {
    /// Colours both sides of a file. The helpers end with the request.
    pub(super) async fn colour(
        &self,
        scope: String,
        revision: Revision,
        path: String,
    ) -> Result<()> {
        let permit = self.viewer.capacity.clone().acquire_owned().await;
        let (code, viewer) = (self.code.clone(), self.viewer.clone());
        let sides = tokio::task::spawn_blocking(move || {
            let _permit = permit;
            let reader = code.reader(&scope).map_err(read_error)?;
            viewer.cache.uncoloured(&reader, &revision, &path)
        })
        .await
        .map_err(|_| invalid("Cannot prepare viewer data"))??;
        if sides.is_empty() {
            return Ok(());
        }
        let permit = self.viewer.colours.acquire().await;
        let work = futures_util::future::join_all(sides.into_iter().map(async |(key, source)| {
            if let Some(late) = colour(key.1, &source).await {
                self.viewer.cache.coloured(key, late);
            }
        }));
        tokio::pin!(work);
        if tokio::time::timeout(QUICK, &mut work).await.is_err() {
            drop(permit);
            work.await;
        }
        Ok(())
    }
}
