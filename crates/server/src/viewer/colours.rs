//! Colours that arrive after the first paint, for files without a grammar.
use super::{rows::LateKey, *};
use rvw_intelligence::{Limit, Styles, fallback};
use std::{
    io::{Read, Write},
    process::Stdio,
    sync::Mutex,
};
use tokio::{io::AsyncWriteExt, time::Instant};

/// How much processor time a file may take, so that a busy machine changes
/// nothing. Past it the file keeps the colours it has.
const TIME: Duration = Duration::from_secs(10);

/// How long a helper may last by the clock.
const CLOCK: Duration = Duration::from_secs(30);

/// Every file may start soon. One that takes longer waits for its turn with
/// the other slow ones, so that a small file never does.
const QUICK: Duration = Duration::from_millis(500);

/// How long a request waits. A browser has few connections, and the text of
/// another file may need this one.
const HOLD: Duration = Duration::from_millis(100);

/// A page asks about once a second. When none does any more, the helper ends.
const LEFT: Duration = Duration::from_secs(5);

/// A failure stands for this long, less than a page waits after it.
const FAILED: Duration = Duration::from_secs(4);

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
    let ready = Arc::new(Mutex::new(Vec::new()));
    let so_far = ready.clone();
    std::thread::spawn(move || {
        let start = Instant::now();
        loop {
            std::thread::sleep(Duration::from_millis(20));
            let used = rustix::time::clock_gettime(rustix::time::ClockId::ProcessCPUTime);
            if Duration::new(used.tv_sec as u64, used.tv_nsec as u32) >= limit {
                let classes = so_far.lock().unwrap();
                let written = std::io::stdout().write_all(&classes).is_ok();
                std::process::exit(if written { USED_UP } else { 1 });
            }
            if start.elapsed() >= CLOCK {
                std::process::exit(1);
            }
        }
    });
    let mut input = String::new();
    if std::io::stdin().read_to_string(&mut input).is_err() {
        return false;
    }
    let Some((definition, source)) = input.split_once('\n') else {
        return false;
    };
    // After an error in a definition the rest is plain. Trying again changes nothing.
    let _ = fallback::classes(definition, source, |line| {
        ready.lock().unwrap().extend_from_slice(line);
    });
    let classes = ready.lock().unwrap();
    let written = std::io::stdout().write_all(&classes).is_ok();
    // Only one of the two may write.
    std::mem::forget(classes);
    written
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
    answer(output.status.code(), output.stdout, source)
}

fn answer(status: Option<i32>, classes: Vec<u8>, source: &str) -> Option<Late> {
    let limit = match status {
        Some(0) => None,
        Some(USED_UP) => Some(Limit::Timeout),
        _ => return None,
    };
    Some(Late {
        styles: Some(fallback::styles(classes, source)?),
        limit,
    })
}

/// The files that are being coloured, or could not be for now.
#[derive(Default)]
pub(super) struct Jobs(Mutex<Vec<Job>>);

struct Job {
    key: LateKey,
    /// When a page last asked for it, or when it failed.
    at: Instant,
    failed: bool,
}

impl Jobs {
    /// Whether the caller has to start it.
    fn ask(&self, key: &LateKey) -> bool {
        let mut jobs = self.0.lock().unwrap();
        jobs.retain(|job| !job.failed || job.at.elapsed() < FAILED);
        if let Some(job) = jobs.iter_mut().find(|job| job.key == *key) {
            if !job.failed {
                job.at = Instant::now();
            }
            return false;
        }
        jobs.push(Job {
            key: key.clone(),
            at: Instant::now(),
            failed: false,
        });
        true
    }

    pub(super) fn running(&self, key: &LateKey) -> bool {
        let jobs = self.0.lock().unwrap();
        jobs.iter().any(|job| job.key == *key && !job.failed)
    }

    fn end(&self, key: &LateKey, failed: bool) {
        let mut jobs = self.0.lock().unwrap();
        jobs.retain(|job| job.key != *key);
        if failed {
            jobs.push(Job {
                key: key.clone(),
                at: Instant::now(),
                failed,
            });
        }
    }

    /// Forgets a file that every page has left.
    async fn left(&self, key: &LateKey) {
        loop {
            tokio::time::sleep(LEFT / 10).await;
            let mut jobs = self.0.lock().unwrap();
            let count = jobs.len();
            jobs.retain(|job| job.key != *key || job.at.elapsed() < LEFT);
            if jobs.len() < count {
                return;
            }
        }
    }
}

/// Ends a job however its task ends, also by a panic. Until it is told
/// otherwise that is a failure. None is a job that `left` ended.
struct End<'a> {
    jobs: &'a Jobs,
    key: &'a LateKey,
    failed: Option<bool>,
}

impl Drop for End<'_> {
    fn drop(&mut self) {
        if let Some(failed) = self.failed {
            self.jobs.end(self.key, failed);
        }
    }
}

/// Runs a job that `ask` started. Dropping what `run` gives ends its helper.
async fn work<F: Future<Output = Option<Late>>>(
    viewer: &Viewer,
    key: LateKey,
    run: impl Fn() -> F,
) {
    let jobs = &viewer.cache.jobs;
    let mut end = End {
        jobs,
        key: &key,
        failed: Some(true),
    };
    let turns = async {
        let quick = viewer.quick.acquire().await;
        let mut first = Box::pin(run());
        if let Ok(late) = tokio::time::timeout(QUICK, &mut first).await {
            return late;
        }
        if let Ok(_slow) = viewer.slow.try_acquire() {
            drop(quick);
            return first.await;
        }
        // It starts again, which costs less than keeping every helper.
        drop(first);
        drop(quick);
        let _slow = viewer.slow.acquire().await;
        run().await
    };
    let late = tokio::select! {
        late = turns => late,
        () = jobs.left(&key) => {
            end.failed = None;
            return;
        }
    };
    if let Some(late) = late {
        viewer.cache.coloured(key.clone(), late);
        end.failed = Some(false);
    }
}

impl Api {
    /// Has both sides of a file coloured. This waits only for a moment, and a
    /// page that has to wait longer asks again.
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
        let mut started = Vec::new();
        for (key, source) in sides {
            if self.viewer.cache.jobs.ask(&key) {
                let viewer = self.viewer.clone();
                started.push(tokio::spawn(async move {
                    work(&viewer, key.clone(), || colour(key.1, &source)).await;
                }));
            }
        }
        let _ = tokio::time::timeout(HOLD, futures_util::future::join_all(started)).await;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

    fn key(name: impl ToString) -> LateKey {
        (name.to_string(), "Ruby")
    }

    #[test]
    fn a_cut_answer_says_so_and_a_failure_is_none() {
        let limit = |status| answer(status, vec![1], "a\nb").map(|late| late.limit);
        assert_eq!(limit(Some(0)), Some(None));
        // What the helper ends with in the test of its limit.
        assert_eq!(limit(Some(3)), Some(Some(Limit::Timeout)));
        assert_eq!(limit(Some(1)), None);
        assert_eq!(limit(None), None);
    }

    /// The helpers of a test, on a clock that jumps.
    #[derive(Default)]
    struct Helpers {
        viewer: Viewer,
        running: AtomicUsize,
        most: AtomicUsize,
    }

    struct Running<'a>(&'a AtomicUsize);
    impl Drop for Running<'_> {
        fn drop(&mut self) {
            self.0.fetch_sub(1, SeqCst);
        }
    }

    impl Helpers {
        fn open(self: &Arc<Self>, key: LateKey, time: Duration, late: fn() -> Option<Late>) {
            if !self.viewer.cache.jobs.ask(&key) {
                return;
            }
            let all = self.clone();
            tokio::spawn(async move {
                let run = async || {
                    let count = all.running.fetch_add(1, SeqCst) + 1;
                    all.most.fetch_max(count, SeqCst);
                    let _running = Running(&all.running);
                    tokio::time::sleep(time).await;
                    late()
                };
                work(&all.viewer, key, run).await;
            });
        }
    }

    const SLOW: Duration = Duration::from_secs(10);
    const POLL: Duration = Duration::from_secs(1);

    #[tokio::test(start_paused = true)]
    async fn many_slow_files_end_and_hold_up_no_small_one() {
        let all = Arc::new(Helpers::default());
        let slow = all.viewer.slow.available_permits();
        let mut open: Vec<_> = (0..20).map(key).collect();
        let start = Instant::now();
        while !open.is_empty() {
            for key in &open {
                all.open(key.clone(), SLOW, || Some(Late::default()));
            }
            tokio::time::sleep(POLL).await;
            open.retain(|key| !all.viewer.cache.has(key));
            if start.elapsed() == 8 * POLL {
                all.open(key("small"), Duration::from_millis(50), || {
                    Some(Late::default())
                });
                tokio::time::sleep(HOLD).await;
                assert!(all.viewer.cache.has(&key("small")));
            }
        }
        let turns = 20_usize.div_ceil(slow) as u32;
        assert!(
            start.elapsed() < turns * SLOW + 10 * POLL,
            "{:?}",
            start.elapsed()
        );
        assert!(all.most.load(SeqCst) <= slow + 2);
        assert_eq!(all.running.load(SeqCst), 0);
    }

    #[tokio::test(start_paused = true)]
    async fn a_helper_ends_when_the_last_page_leaves() {
        let all = Arc::new(Helpers::default());
        let slow = || all.open(key("a"), 3 * SLOW, || None);
        // Two pages, one of which stays longer.
        slow();
        slow();
        for _ in 0..8 {
            tokio::time::sleep(POLL).await;
            slow();
        }
        assert_eq!(all.running.load(SeqCst), 1);
        tokio::time::sleep(LEFT + POLL).await;
        assert_eq!(all.running.load(SeqCst), 0);
        assert!(all.viewer.cache.jobs.ask(&key("a")));
    }

    #[tokio::test(start_paused = true)]
    async fn a_failure_is_tried_again_later() {
        let failures: [fn() -> _; 2] = [|| None, || panic!("for this test")];
        for failure in failures {
            let all = Arc::new(Helpers::default());
            all.open(key("a"), Duration::ZERO, failure);
            tokio::time::sleep(HOLD).await;
            let jobs = &all.viewer.cache.jobs;
            assert!(!jobs.running(&key("a")) && !jobs.ask(&key("a")));
            assert!(!jobs.running(&key("a")));
            tokio::time::sleep(FAILED).await;
            assert!(jobs.ask(&key("a")));
        }
    }
}
