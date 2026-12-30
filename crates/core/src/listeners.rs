//! The waits that would return a push made now. Lives in memory only, apart from
//! the store's version, so an agent coming or going does not reload a window. A wait
//! that has ended does not count, because nobody knows whether the agent waits again.
use super::*;
use std::{collections::BTreeSet, sync::Mutex};

/// What a wait watches: ("review", "rv_1"), ("session", name) or ("repo", path).
pub type Listening = BTreeSet<(&'static str, String)>;

#[derive(Default)]
struct Entries {
    next: u64,
    waits: BTreeMap<u64, Listening>,
}
impl Entries {
    fn current(&self) -> Listening {
        self.waits.values().flatten().cloned().collect()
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

/// Dropped with its wait.
pub(super) struct Registration {
    listeners: Arc<Listeners>,
    id: u64,
}
impl Drop for Registration {
    fn drop(&mut self) {
        self.listeners
            .update(|entries| entries.waits.remove(&self.id));
    }
}

impl Store {
    pub fn listening(&self) -> Listening {
        self.listeners.entries.lock().unwrap().current()
    }

    /// Wakes when an agent starts to listen or stops.
    pub fn listening_changes(&self) -> watch::Receiver<()> {
        self.listeners.changed.subscribe()
    }

    pub(super) fn listen(&self, watch: &Watch, until: Until) -> Option<Registration> {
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
            entries.next += 1;
            entries.waits.insert(entries.next, watches);
            entries.next
        });
        Some(Registration {
            listeners: self.listeners.clone(),
            id,
        })
    }
}
