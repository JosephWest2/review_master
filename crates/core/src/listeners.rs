//! The waits that would return a push made now. Lives in memory only, apart from
//! the store's version, so an agent coming or going does not reload a window.
use super::*;
use std::{collections::BTreeSet, sync::Mutex};
use tokio::time::Instant;

/// How long an ended wait still counts. Agents wait in a loop, and before the
/// next wait the model takes a turn, or two when it also answers a push. In the
/// runs on #602 and #628 an answer took 5 to 6 seconds.
pub const LISTENING_GAP: Duration = Duration::from_secs(15);

/// What a wait watches: ("review", "rv_1"), ("session", name) or ("repo", path).
pub type Listening = BTreeSet<(&'static str, String)>;

struct Listener {
    session: String,
    watches: Listening,
    ended: Option<Instant>,
}

#[derive(Default)]
struct Entries {
    next: u64,
    waits: BTreeMap<u64, Listener>,
}
impl Entries {
    fn current(&mut self) -> Listening {
        self.waits
            .retain(|_, w| w.ended.is_none_or(|at| at.elapsed() < LISTENING_GAP));
        self.waits
            .values()
            .flat_map(|w| w.watches.iter().cloned())
            .collect()
    }
}

#[derive(Default)]
pub(super) struct Listeners {
    entries: Mutex<Entries>,
    changed: watch::Sender<()>,
}
impl Listeners {
    fn update<T>(&self, change: impl FnOnce(&mut Entries) -> T) -> T {
        let mut entries = self.entries.lock().unwrap();
        let before = entries.current();
        let result = change(&mut entries);
        if entries.current() != before {
            self.changed.send_replace(());
        }
        result
    }
}

/// Dropped with its wait. An unfinished one was cancelled or failed, and would not
/// have returned a push.
pub(super) struct Registration {
    listeners: Arc<Listeners>,
    id: u64,
    pub finished: bool,
}
impl Drop for Registration {
    fn drop(&mut self) {
        self.listeners.update(|entries| {
            if !self.finished {
                entries.waits.remove(&self.id);
            } else if let Some(w) = entries.waits.get_mut(&self.id) {
                w.ended = Some(Instant::now());
            }
        });
    }
}

impl Store {
    pub fn listening(&self) -> Listening {
        self.listeners.entries.lock().unwrap().current()
    }

    /// Wakes when an agent starts to listen or leaves. The end of the gap after a
    /// wait wakes nobody.
    pub fn listening_changes(&self) -> watch::Receiver<()> {
        self.listeners.changed.subscribe()
    }

    pub(super) fn listen(
        &self,
        session: &str,
        watch: &Watch,
        until: Until,
    ) -> Option<Registration> {
        if matches!(until, Until::Response) {
            return None;
        }
        let watches: Listening = match watch {
            Watch::Reviews(ids) => ids
                .iter()
                .map(|&id| ("review", review_id::format(id)))
                .collect(),
            Watch::Session(name) => [("session", name.clone())].into(),
            Watch::Scope(name) => [("repo", name.clone())].into(),
        };
        let id = self.listeners.update(|entries| {
            // The loop's next wait takes over from the one before, so that
            // stopping it shows at once.
            entries
                .waits
                .retain(|_, w| w.ended.is_none() || w.session != session || w.watches != watches);
            entries.next += 1;
            let listener = Listener {
                session: session.into(),
                watches,
                ended: None,
            };
            entries.waits.insert(entries.next, listener);
            entries.next
        });
        Some(Registration {
            listeners: self.listeners.clone(),
            id,
            finished: false,
        })
    }
}
