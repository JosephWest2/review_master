use super::*;
use std::{
    collections::{HashMap, VecDeque},
    sync::Mutex,
    time::Duration,
};
use tokio::{sync::watch, time::Instant};

const ROUTING_AGE: Duration = Duration::from_secs(5);

/// The names of a comparison, in the requests of a page and its context.
pub(in crate::viewer) type Shot = [Value; 4];
pub(in crate::viewer) fn shot(names: &Value) -> Shot {
    ["review_id", "revision", "base_revision", "exploration_id"].map(|name| names[name].clone())
}

fn empty_context(shot: Value) -> Value {
    json!({"snapshot":shot,"files":{},"file":null,"note":null,"entry":null,"visible":null,"selection":null,"target":null})
}

// Picker and filter changes compose immediately. Only the viewer can supply
// file and pointer details for a different snapshot.
pub(super) fn update_context(context: &mut Value, shot: Value, files: Value) {
    if context["snapshot"] != shot {
        *context = empty_context(shot);
    }
    context["files"] = files;
}

#[derive(Clone)]
pub(super) struct Window {
    pub id: String,
    pub context: Value,
    /// Who asked for it.
    pub agent: String,
    repo: String,
    browser: Option<i64>,
    /// The desktop app shows it, and not a browser.
    app: bool,
    launching: bool,
    offered: bool,
    /// The person has a field open, so a show waits in a notice there.
    pub writing: bool,
    held: bool,
    used: Instant,
    seen: Instant,
    reported: u64,
    visit: u64,
    last: u64,
    queue: VecDeque<Arc<Value>>,
}

impl Window {
    pub fn new(repo: String, shot: Value) -> Result<Self> {
        let mut bytes = [0; 16];
        getrandom::fill(&mut bytes).map_err(|_| invalid("Cannot allocate a window handle"))?;
        Ok(Self {
            id: format!("vw_{:032x}", u128::from_le_bytes(bytes)),
            agent: String::new(),
            repo,
            context: empty_context(shot),
            browser: None,
            app: true,
            launching: true,
            offered: false,
            writing: false,
            held: false,
            used: Instant::now(),
            seen: Instant::now(),
            reported: 0,
            visit: 0,
            last: 0,
            queue: VecDeque::new(),
        })
    }
    /// A notice in the desktop window offers it, and nobody has opened it yet.
    pub fn waits(&self) -> bool {
        self.offered && self.browser.is_none()
    }
}

pub(in crate::viewer) struct Windows {
    entries: Mutex<HashMap<String, Window>>,
    writer: tokio::sync::Mutex<()>,
    wake: watch::Sender<u64>,
    /// A window has taken up what was shown to it.
    taken: tokio::sync::Notify,
}
impl Default for Windows {
    fn default() -> Self {
        Self {
            entries: Default::default(),
            writer: Default::default(),
            wake: watch::channel(0).0,
            taken: Default::default(),
        }
    }
}
impl Windows {
    fn entries(&self) -> std::sync::MutexGuard<'_, HashMap<String, Window>> {
        let mut entries = self.entries.lock().unwrap();
        entries.retain(|_, w| {
            let limit = if w.browser.is_some() {
                Duration::from_secs(35)
            } else if w.offered {
                ROUTING_AGE
            } else {
                Duration::from_secs(60)
            };
            w.held || w.seen.elapsed() < limit
        });
        entries
    }
    // A concurrent call must not queue a move behind an opener that can
    // still fail. Release the writer while waiting and recheck reader focus.
    pub(super) async fn reserve(
        &self,
        repo: &str,
        review: &Value,
        id: Option<&str>,
        browsers: bool,
    ) -> Result<(tokio::sync::MutexGuard<'_, ()>, Option<Window>)> {
        let mut wake = self.wake.subscribe();
        loop {
            let writer = self.writer.lock().await;
            let selected = self.select(repo, review, id, browsers)?;
            let Some(w) = selected.as_ref().filter(|w| w.launching) else {
                return Ok((writer, selected));
            };
            let remaining = ROUTING_AGE.saturating_sub(w.seen.elapsed());
            if id.is_some() && remaining.is_zero() {
                return Ok((writer, selected));
            }
            drop(writer);
            let _ = tokio::time::timeout(remaining, wake.changed()).await;
        }
    }

    /// The window that was used last. Without `browsers`, only one of the app.
    fn select(
        &self,
        repo: &str,
        review: &Value,
        id: Option<&str>,
        browsers: bool,
    ) -> Result<Option<Window>> {
        let entries = self.entries();
        let matching = |w: &&Window| {
            w.repo == repo && (review.is_null() || w.context["snapshot"]["review_id"] == *review)
        };
        if let Some(id) = id {
            return entries
                .get(id)
                .filter(matching)
                .cloned()
                .map(Some)
                .ok_or_else(|| {
                    invalid("That window is no longer showing this repository or review")
                });
        }
        Ok(entries
            .values()
            .filter(matching)
            .filter(|w| browsers || w.app)
            // A failed launch or killed renderer may never send close.
            // Keep its replay queue, but stop routing new calls there.
            .filter(|w| w.seen.elapsed() < ROUTING_AGE)
            .max_by_key(|w| w.used)
            .cloned())
    }
    pub fn shows(&self, repo: &str) -> bool {
        let entries = self.entries();
        entries
            .values()
            .any(|w| w.repo == repo && w.browser.is_some())
    }
    /// Whether a window that is still there shows one of these.
    pub fn show(&self, shots: &[Shot]) -> bool {
        self.entries().values().any(|w| {
            w.seen.elapsed() < ROUTING_AGE && shots.contains(&shot(&w.context["snapshot"]))
        })
    }
    #[cfg(test)]
    pub fn open(&self, repo: &str, snapshot: Value) {
        let mut window = Window::new(repo.into(), snapshot).unwrap();
        window.browser = Some(1);
        self.entries().insert(window.id.clone(), window);
    }
    pub fn notes_changed(&self) {
        self.wake.send_modify(|epoch| *epoch += 1);
    }
    /// The explorations in the windows that are still there.
    pub fn explorations(&self) -> Vec<String> {
        let entries = self.entries();
        let shown = entries.values().map(|w| &w.context["snapshot"]);
        shown
            .filter_map(|shot| Some(shot["exploration_id"].as_str()?.to_owned()))
            .collect()
    }
    #[cfg(test)]
    pub fn open_exploration(&self, id: &str) {
        let window = Window::new("test".into(), json!({"exploration_id":id})).unwrap();
        self.entries().insert(window.id.clone(), window);
    }
    #[cfg(test)]
    pub fn forget(&self) {
        self.entries().clear();
    }
    pub(super) fn publish(
        &self,
        window: Window,
        opening: bool,
        // With what it leaves on screen.
        command: Option<(Value, Option<Value>)>,
        shot: Value,
        mut files: Value,
    ) -> Result<Value> {
        if command.is_none() && !opening {
            return Ok(files);
        }
        let mut entries = self.entries();
        let id = window.id.clone();
        if opening {
            entries.insert(id.clone(), window.clone());
        }
        let w = entries
            .get_mut(&id)
            .ok_or_else(|| invalid("Window closed"))?;
        if let Some((mut command, arriving)) = command {
            if w.visit != window.visit || w.context["snapshot"] != window.context["snapshot"] {
                return Err(invalid("Window moved. Check its context again"));
            }
            if w.queue.len() >= 32 {
                return Err(invalid("Window has not caught up yet"));
            }
            // A cancellation can be acknowledged while quotes are checked.
            if w.context["files"] != window.context["files"] {
                files = w.context["files"].clone();
                if command["filter"] == true {
                    apply_filters(&mut files, &command["files"]);
                }
            }
            w.last += 1;
            command["seq"] = json!(w.last);
            command["visit"] = json!(w.visit);
            // A window opened by get_context has no opening command.
            command["opening"] = json!(opening);
            w.queue.push_back(Arc::new(command));
            update_context(&mut w.context, shot, files.clone());
            put(&mut w.context, &arriving.unwrap_or_default());
            self.wake.send_modify(|_| {});
        }
        Ok(files)
    }
    /// What a window has on screen once it has taken up all that was shown to it. One
    /// that nobody sees can take longer.
    pub(super) async fn after_last(&self, id: &str, repo: &str) -> Option<Value> {
        let settled = async {
            loop {
                let taken = self.taken.notified();
                tokio::pin!(taken);
                taken.as_mut().enable();
                let context = {
                    let entries = self.entries();
                    // Nothing about another project that the person went to.
                    let w = entries.get(id).filter(|w| w.repo == repo)?;
                    w.queue.is_empty().then(|| w.context.clone())
                };
                if context.is_some() {
                    return context;
                }
                taken.await;
            }
        };
        tokio::time::timeout(Duration::from_secs(1), settled)
            .await
            .ok()?
    }
    fn pending(&self, id: &str, browser: i64) -> Option<Value> {
        let mut entries = self.entries();
        let w = entries.get_mut(id)?;
        if w.browser != Some(browser) {
            return None;
        }
        w.seen = Instant::now();
        w.queue.front().map(|v| v.as_ref().clone())
    }
}

/// The request of a page that has the notice. It ends with the page, whether the person
/// goes elsewhere or the page crashes, so that nobody has to say so.
struct Offer(Api, String);

impl Drop for Offer {
    fn drop(&mut self) {
        let windows = &self.0.viewer.actions;
        let mut entries = windows.entries();
        if let Some(w) = entries.get_mut(&self.1)
            && std::mem::take(&mut w.held)
            && w.browser.is_none()
        {
            entries.remove(&self.1);
            windows.wake.send_modify(|_| {});
        }
    }
}

impl Api {
    /// The page with the notice asks to hold it in a moment, if it has not done so.
    pub(crate) fn offered(&self, id: &str) {
        if let Some(w) = self.viewer.actions.entries().get_mut(id) {
            w.offered = true;
            w.seen = Instant::now();
        }
    }

    /// What an agent shows from now on needs a new window. The pages of the last one
    /// can have gone without a word.
    pub(crate) fn app_closed(&self) {
        let windows = &self.viewer.actions;
        windows
            .entries()
            .retain(|_, w| !w.app || w.browser.is_none());
        windows.wake.send_modify(|_| {});
    }

    /// Only the private launcher reports an outcome. Registration wins
    /// even if the system opener subsequently exits with an error.
    pub fn finish_launch(&self, id: &str, success: bool) {
        if !success {
            self.cancel_viewer_ticket(id);
        }
        let windows = &self.viewer.actions;
        let mut entries = windows.entries();
        if let Some(w) = entries.get_mut(id)
            && w.launching
        {
            if success {
                w.launching = false;
            } else {
                entries.remove(id);
            }
            windows.wake.send_modify(|_| {});
        }
    }

    pub(crate) async fn viewer_owner(
        &self,
        browser: i64,
        action: &str,
        mut input: Value,
    ) -> Result<Value> {
        if action == "viewer_notes" {
            return self.checked_sets(input["snapshot"].take()).await;
        }
        let id = input["view"]
            .as_str()
            .filter(|s| {
                s.starts_with("vw_")
                    && s.len() == 35
                    && s[3..].bytes().all(|b| b.is_ascii_hexdigit())
            })
            .ok_or_else(|| invalid("Expected a window handle"))?
            .to_string();
        let windows = &self.viewer.actions;
        if action == "viewer_offered" {
            let entries = windows.entries();
            let w = entries
                .get(&id)
                .ok_or_else(|| invalid("This window request expired"))?;
            let title = w.queue.front().map(|command| &command["title"]);
            return Ok(json!({"repo":w.repo,"agent":w.agent,"title":title}));
        }
        if matches!(action, "viewer_offer" | "viewer_open") {
            {
                let mut entries = windows.entries();
                let w = entries
                    .get_mut(&id)
                    .filter(|w| w.browser.is_none())
                    .ok_or_else(|| invalid("This window request expired"))?;
                let offers = action == "viewer_offer";
                w.offered = offers;
                w.held = offers;
                if !offers {
                    self.store.use_scope(w.repo.clone());
                    // As a page that a command opens, until it is there.
                    w.launching = true;
                    w.seen = Instant::now();
                    return Ok(json!({}));
                }
            }
            let _offer = Offer(self.clone(), id);
            return std::future::pending().await;
        }
        if action == "viewer_close" {
            let mut entries = windows.entries();
            if entries.get(&id).is_some_and(|w| {
                w.browser.is_none() || (input["opening"] != true && w.browser == Some(browser))
            }) {
                entries.remove(&id);
                windows.wake.send_modify(|_| {});
            }
            return Ok(json!({}));
        }
        if action == "viewer_start" {
            let entries = windows.entries();
            let w = entries
                .get(&id)
                .filter(|w| w.browser.is_none())
                .ok_or_else(|| invalid("This window request expired"))?;
            let from = w.queue.front().map(|v| &v["from"]);
            // Whether what comes next has a place for the reader.
            let leads = w.queue.iter().any(|v| {
                !v["item"].is_null() || v["locations"].as_array().is_some_and(|l| !l.is_empty())
            });
            return Ok(json!({"snapshot":from.unwrap_or(&w.context["snapshot"]),"leads":leads}));
        }
        let context = input["context"].take();
        let shot = &context["snapshot"];
        let known = windows
            .entries()
            .get(&id)
            .filter(|w| w.context["snapshot"] == *shot)
            .map(|w| w.repo.clone());
        let repo = match known {
            Some(repo) => repo,
            None => {
                // Agents find the window before all files are listed.
                let mut fields = shot.as_object().cloned().unwrap_or_default();
                let (repo, revision) = self.shown_subject(&mut fields, true).await?;
                if !exploration::partial(&revision.payload) {
                    self.shown(repo.clone(), revision);
                }
                repo
            }
        };
        let report: u64 = decode(input["report"].take())?;
        let visit = decode::<Option<u64>>(input["visit"].take())?.unwrap_or_default();
        let ack: u64 = decode(input["ack"].take())?;
        if !context["files"].is_object() {
            return Err(invalid("Expected filters"));
        }
        let mut entries = windows.entries();
        let w = if let Some(w) = entries.get_mut(&id) {
            w
        } else {
            let mut w = Window::new(repo.clone(), shot.clone())?;
            w.id = id.clone();
            w.last = ack;
            entries.entry(id).or_insert(w)
        };
        if report > w.reported {
            w.reported = report;
            if w.browser != Some(browser) {
                windows.wake.send_modify(|_| {});
            }
            w.launching = false;
            w.browser = Some(browser);
            w.app = input["app"] == true;
            w.seen = Instant::now();
            if input["active"] == true {
                w.used = w.seen;
            }
            // A file choice can cancel a comparison change while the reader
            // stays on its source. Start the next command there, keeping the
            // destination and quotes it was checked against.
            let stayed = w
                .queue
                .front()
                .is_some_and(|v| v["seq"] == ack && v["from"] == *shot && v["snapshot"] != *shot);
            w.queue.retain(|v| v["seq"].as_u64().unwrap() > ack);
            if stayed && let Some(next) = w.queue.front_mut() {
                Arc::make_mut(next)["from"] = shot.clone();
            }
            // A round trip can land on the same snapshot between reports.
            if visit != w.visit
                || w.queue
                    .front()
                    .is_some_and(|first| first["from"] != *shot && first["snapshot"] != *shot)
            {
                w.queue.clear();
            }
            w.visit = visit;
            w.writing = input["writing"] == true;
            if w.queue.is_empty() {
                w.context = context;
                w.repo = repo;
                windows.taken.notify_waiters();
            } else {
                // The reader may have cancelled a filter along with a jump.
                // Only outstanding patches still apply to the displayed filters.
                let mut files = context["files"].clone();
                for command in &w.queue {
                    if command["filter"] == true {
                        apply_filters(&mut files, &command["files"]);
                    }
                }
                w.context["files"] = files;
            }
        }
        Ok(json!({}))
    }

    pub(crate) async fn viewer_events(&self, browser: i64, mut v: Value) -> Result<Value> {
        let hold = Duration::from_millis(self.settings.snapshot().number("server.wait_ms") as u64);
        let version = decode(v["version"].take())?;
        let after = decode(v["after"].take())?;
        let Some(id) = v["view"].as_str() else {
            return self.store.owner_events(version, after, hold).await;
        };
        let windows = &self.viewer.actions;
        let mut wake = windows.wake.subscribe();
        let mut indexes = self.viewer.indexes.subscribe();
        let mut marks = self.viewer.marks.subscribe();
        let mut listeners = self.store.listening_changes();
        let ready = windows.pending(id, browser).is_some()
            || v["unseen"] == true
            || v.get("listening")
                .is_some_and(|l| *l != json!(self.store.listening()))
            || v["annotations"] != *wake.borrow()
            || v.get("indexes").is_some_and(|n| n != indexes.borrow().0)
            || v.get("marks").is_some_and(|n| *n != *marks.borrow());
        let mut data = if ready {
            self.store
                .owner_events(version, after, Duration::ZERO)
                .await?
        } else {
            tokio::select! {
                data=self.store.owner_events(version,after,hold.min(Duration::from_secs(2)))=>data?,
                _=wake.changed()=>self.store.owner_events(version,after,Duration::ZERO).await?,
                _=listeners.changed()=>self.store.owner_events(version,after,Duration::ZERO).await?,
                _=indexes.changed()=>self.store.owner_events(version,after,Duration::ZERO).await?,
                _=marks.changed()=>self.store.owner_events(version,after,Duration::ZERO).await?,
            }
        };
        // The notices call a setting what Settings calls it.
        for notice in data["events"].as_array_mut().into_iter().flatten() {
            notice["mine"] = json!(notice["by"] == format!("browser:{browser}"));
            for change in notice["changes"].as_array_mut().into_iter().flatten() {
                if let Ok(d) =
                    crate::settings::declaration(change["key"].as_str().unwrap_or_default())
                {
                    change["label"] = json!(d.label);
                    change["choice"] = json!(d.control == Some("choice"));
                }
            }
        }
        data["registered"] = json!(
            windows
                .entries()
                .get(id)
                .is_some_and(|w| w.browser == Some(browser))
        );
        let repo = windows.entries().get(id).map(|w| w.repo.clone());
        data["build"] = repo.map_or(Value::Null, |repo| {
            let mut told = self.builds.told(&repo);
            told["gave_up"] = json!(self.gave_up(&repo));
            told["offer"] = json!(self.offers(&repo));
            told
        });
        data["annotations"] = json!(*wake.borrow());
        let current = indexes.borrow();
        data["indexes"] = json!(current.0);
        if v["indexes"].as_u64().and_then(|n| n.checked_add(1)) == Some(current.0) {
            data["index_repo"] = json!(current.1);
        }
        data["marks"] = json!(*marks.borrow());
        data["show"] = json!(windows.pending(id, browser));
        data["listening"] = json!(self.store.listening());
        Ok(data)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn concurrent_move_rechecks_focus_after_a_failed_launch() {
        let windows = Windows::default();
        let opening = Window::new("repo".into(), json!({"exploration_id":"new"})).unwrap();
        let id = opening.id.clone();
        windows.entries().insert(id.clone(), opening);
        let wait = windows.reserve("repo", &Value::Null, None, false);
        tokio::pin!(wait);
        tokio::select! {
            biased;
            _ = &mut wait => panic!("selected an unconfirmed launch"),
            _ = std::future::ready(()) => {}
        }
        assert!(windows.writer.try_lock().is_ok());
        let mut reader = Window::new("repo".into(), json!({"exploration_id":"reader"})).unwrap();
        reader.browser = Some(1);
        reader.launching = false;
        windows.entries().insert(reader.id.clone(), reader.clone());
        windows.entries().remove(&id);
        windows.wake.send_modify(|_| {});
        let (_writer, selected) = wait.await.unwrap();
        assert_eq!(selected.unwrap().id, reader.id);
        assert!(
            windows
                .select("repo", &Value::Null, Some(&id), false)
                .is_err()
        );
    }

    #[test]
    fn a_browser_that_is_open_gets_a_show_only_when_asked_for() {
        let windows = Windows::default();
        let mut tab = Window::new("repo".into(), json!({"exploration_id":"tab"})).unwrap();
        (tab.launching, tab.browser, tab.app) = (false, Some(1), false);
        windows.entries().insert(tab.id.clone(), tab.clone());
        let found = |id, browsers| {
            let found = windows.select("repo", &Value::Null, id, browsers);
            found.unwrap().map(|w| w.id)
        };
        assert_eq!(found(None, false), None);
        assert_eq!(found(None, true), Some(tab.id.clone()));
        // An agent can name it.
        assert_eq!(found(Some(&tab.id), false), Some(tab.id.clone()));
    }

    #[test]
    fn show_checked_during_an_earlier_visit_cannot_be_published() {
        let windows = Windows::default();
        let shot = json!({"review_id":"rv_1","revision":2});
        let selected = Window::new("repo".into(), shot.clone()).unwrap();
        let mut returned = selected.clone();
        returned.visit = 2;
        windows.entries().insert(returned.id.clone(), returned);
        assert!(
            windows
                .publish(selected, false, Some((json!({}), None)), shot, json!({}))
                .is_err()
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_window_that_is_silent_shows_nothing() {
        let windows = Windows::default();
        let snapshot = json!({"review_id":"rv_1","revision":2});
        let shots = [shot(&snapshot)];
        windows.open("test", snapshot);
        assert!(windows.show(&shots) && !windows.show(&[shot(&json!({"review_id":"rv_1"}))]));
        tokio::time::advance(ROUTING_AGE).await;
        assert!(!windows.show(&shots));
    }

    #[tokio::test(start_paused = true)]
    async fn an_agent_starting_to_listen_ends_a_held_poll() {
        let dir = tempfile::tempdir().unwrap();
        let api = Api::open(dir.path(), 0, "a".repeat(64)).await.unwrap();
        let first = api.viewer_events(1, json!({"view":"vw_1"})).await.unwrap();
        assert_eq!(first["listening"], json!([]));
        let poll = async |heard: Option<&Value>| {
            let mut input = json!({"view":"vw_1","version":first["version"],"after":first["after"],
                "annotations":first["annotations"],"indexes":first["indexes"]});
            if let Some(heard) = heard {
                input["listening"] = heard.clone();
            }
            let start = tokio::time::Instant::now();
            let data = api.viewer_events(1, input).await.unwrap();
            (data["listening"].clone(), start.elapsed())
        };
        let none = json!([]);
        let heard = json!([["repo", "/repo"]]);
        let wait = async {
            tokio::task::yield_now().await;
            let watch = rvw_core::Watch::Scope("/repo".into());
            let until = rvw_core::Until::Push;
            let store = api.store.clone();
            let long = Duration::from_secs(3600);
            tokio::spawn(async move { store.wait("s".into(), watch, None, until, long).await });
        };
        // The paused clock moves only when every task is idle. This one never is, so
        // a poll cannot reach its own end. The limit guards against a hang.
        let busy = async || {
            let start = std::time::Instant::now();
            while start.elapsed() < Duration::from_secs(30) {
                tokio::task::yield_now().await;
            }
        };
        let (held, _) = tokio::select! {
            both = async { tokio::join!(poll(Some(&none)), wait) } => both,
            _ = busy() => panic!("not woken"),
        };
        assert_eq!(held.0, heard);
        // A change between two polls answers the next one at once.
        let next = tokio::select! {
            next = poll(Some(&none)) => next,
            _ = busy() => panic!("held"),
        };
        assert_eq!(next.0, heard);
        let hold = Duration::from_secs(2);
        // A tab that nobody sees does not wait.
        let mut unseen = json!({"view":"vw_1","unseen":true,"listening":heard});
        for key in ["version", "after", "annotations", "indexes"] {
            unseen[key] = first[key].clone();
        }
        let answer = tokio::select! {
            answer = api.viewer_events(1, unseen) => answer.unwrap(),
            _ = busy() => panic!("held"),
        };
        assert!(answer["run"].is_u64() && answer["run"] == first["run"]);
        // Nothing changed. A page from before an update does not send the field.
        assert!(poll(Some(&heard)).await.1 >= hold);
        assert!(poll(None).await.1 >= hold);
    }

    #[tokio::test(start_paused = true)]
    async fn successful_launch_is_reused_until_five_seconds_without_registration() {
        let dir = tempfile::tempdir().unwrap();
        let api = Api::open(dir.path(), 0, "a".repeat(64)).await.unwrap();
        let windows = &api.viewer.actions;
        let shot = json!({"exploration_id":"new"});
        let opening = Window::new("repo".into(), shot.clone()).unwrap();
        let id = opening.id.clone();
        let start = opening.seen;
        windows
            .publish(
                opening,
                true,
                Some((json!({}), None)),
                shot.clone(),
                json!({}),
            )
            .unwrap();
        // Time spent in the system opener counts toward the routing lifetime.
        tokio::time::advance(Duration::from_secs(1)).await;
        api.finish_launch(&id, true);
        tokio::time::advance(Duration::from_millis(3999)).await;
        {
            let (_writer, selected) = windows
                .reserve("repo", &Value::Null, None, false)
                .await
                .unwrap();
            assert_eq!(
                selected.map(|w| w.id),
                Some(id.clone()),
                "reuse at {:?}",
                start.elapsed()
            );
        }
        tokio::time::advance(Duration::from_millis(1)).await;
        let (_writer, selected) = windows
            .reserve("repo", &Value::Null, None, false)
            .await
            .unwrap();
        assert!(selected.is_none(), "still routing at {:?}", start.elapsed());
        let fresh = Window::new("repo".into(), shot.clone()).unwrap();
        let fresh_id = fresh.id.clone();
        windows.publish(fresh, true, None, shot, json!({})).unwrap();
        api.finish_launch(&fresh_id, true);
        assert_eq!(
            windows
                .select("repo", &Value::Null, None, false)
                .unwrap()
                .unwrap()
                .id,
            fresh_id
        );
        assert!(
            windows
                .select("repo", &Value::Null, Some(&id), false)
                .is_ok()
        );
    }

    #[tokio::test(start_paused = true)]
    async fn an_offer_lasts_as_long_as_its_notice() {
        let dir = tempfile::tempdir().unwrap();
        let api = Api::open(dir.path(), 0, "a".repeat(64)).await.unwrap();
        let windows = &api.viewer.actions;
        let launch = || {
            let window = Window::new("repo".into(), json!({"exploration_id":"new"})).unwrap();
            let id = window.id.clone();
            windows.entries().insert(id.clone(), window);
            api.offered(&id);
            api.finish_launch(&id, true);
            id
        };
        let find = |id: &str| windows.entries().get(id).cloned();
        let hold = |id: &str| {
            let (api, input) = (api.clone(), json!({"view":id}));
            tokio::spawn(async move { api.viewer_owner(1, "viewer_offer", input).await })
        };
        // The page goes away, however it does.
        let id = launch();
        let held = hold(&id);
        tokio::time::sleep(Duration::from_secs(600)).await;
        assert!(find(&id).unwrap().waits());
        held.abort();
        assert!(held.await.is_err());
        assert!(find(&id).is_none());
        // The page went away before it asked.
        let id = launch();
        tokio::time::sleep(ROUTING_AGE).await;
        assert!(find(&id).is_none());
        // The person opens it, and the page with the notice goes away for that.
        let id = launch();
        let held = hold(&id);
        tokio::time::sleep(Duration::from_secs(600)).await;
        let open = api.viewer_owner(1, "viewer_open", json!({"view":id}));
        open.await.unwrap();
        held.abort();
        assert!(held.await.is_err());
        assert!(!find(&id).unwrap().waits());
        let start = api.viewer_owner(1, "viewer_start", json!({"view":id}));
        start.await.unwrap();
    }

    #[test]
    fn missed_polls_preserve_replay_without_taking_new_calls() {
        let windows = Windows::default();
        let mut live =
            Window::new("repo".into(), json!({"review_id":"rv_1","revision":1})).unwrap();
        live.browser = Some(1);
        live.used -= Duration::from_secs(10);
        let mut opening = Window::new("repo".into(), json!({"exploration_id":"new"})).unwrap();
        opening.seen -= Duration::from_secs(8);
        windows
            .entries()
            .insert(opening.id.clone(), opening.clone());
        assert!(
            windows
                .select("repo", &Value::Null, None, false)
                .unwrap()
                .is_none()
        );
        assert!(
            windows
                .select("repo", &Value::Null, Some(&opening.id), false)
                .unwrap()
                .is_some()
        );
        let mut lost = Window::new("repo".into(), json!({"exploration_id":"old"})).unwrap();
        lost.browser = Some(2);
        lost.seen -= Duration::from_secs(8);
        lost.queue.push_back(Arc::new(json!({"seq":1})));
        let id = lost.id.clone();
        windows.entries().insert(id.clone(), lost);
        windows.entries().insert(live.id.clone(), live.clone());
        let recent = || {
            windows
                .select("repo", &Value::Null, None, false)
                .unwrap()
                .unwrap()
                .id
        };
        assert_eq!(recent(), live.id);
        assert!(windows.pending(&id, 1).is_none());
        assert_eq!(windows.pending(&id, 2).unwrap()["seq"], 1);
        assert_eq!(recent(), id);
    }

    #[test]
    fn filters_are_expressions_or_lists_of_patterns() {
        let filters = super::super::filters;
        let old = json!({"include":"\\.rs$"});
        let next = |patch| filters(&old, Some(&patch));
        let exclude = json!({"exclude":["docs/","*.{md"]});
        assert_eq!(
            next(exclude).unwrap(),
            json!({"include":"\\.rs$","exclude":["docs/","*.{md"]})
        );
        assert_eq!(next(json!({"include":[]})).unwrap(), json!({}));
        assert!(next(json!({"include":"*.rs"})).is_err());
        assert!(next(json!({"include":[1]})).is_err());
    }

    #[test]
    fn cancellation_during_quote_check_keeps_only_live_filters_and_the_new_patch() {
        let windows = Windows::default();
        let shot = json!({"review_id":"rv_1","revision":1});
        let mut selected = Window::new("repo".into(), shot.clone()).unwrap();
        selected.context["files"] = json!({"include":"old"});
        let mut live = selected.clone();
        live.context["files"] = json!({"changed":true});
        let id = live.id.clone();
        windows.entries().insert(id.clone(), live);
        let command = json!({"filter":true,"files":{"exclude":"new"}});
        let files = windows
            .publish(
                selected,
                false,
                Some((command, None)),
                shot,
                json!({"include":"old","exclude":"new"}),
            )
            .unwrap();
        assert_eq!(files, json!({"changed":true,"exclude":"new"}));
        assert_eq!(windows.entries()[&id].context["files"], files);
    }
}
