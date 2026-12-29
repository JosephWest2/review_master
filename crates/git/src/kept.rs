//! What was read last, for the next request. All of it is also on disk or in Git, under a
//! name that says what it is, so nothing here can be out of date.
use super::*;
use std::{
    collections::VecDeque,
    sync::{Mutex, MutexGuard},
};

/// Snapshots by the name of their manifest or commit. Versions of one repository share
/// most of their memory.
static SNAPSHOTS: Mutex<VecDeque<Kept<String, Snapshot>>> = Mutex::new(VecDeque::new());
static COMPARISONS: Mutex<VecDeque<Kept<Pair, Arc<diff::Changes>>>> = Mutex::new(VecDeque::new());

/// Two manifests, and the limits on the search for renames.
type Pair = (String, String, [usize; 3]);
fn pair(at: &str, base: &str, budgets: &Budgets) -> Pair {
    let limits = [budgets.rename_pairs, budgets.similarity, budgets.diff_bytes];
    (at.into(), base.into(), limits)
}

struct Kept<K, T> {
    key: K,
    value: T,
    used: Instant,
}

fn get<K: PartialEq, T: Clone>(
    mut all: MutexGuard<VecDeque<Kept<K, T>>>,
    key: impl Fn(&K) -> bool,
) -> Option<T> {
    let at = all.iter().position(|kept| key(&kept.key))?;
    let mut kept = all.remove(at)?;
    kept.used = Instant::now();
    let value = kept.value.clone();
    all.push_back(kept);
    Some(value)
}

fn put<K: PartialEq, T>(mut all: MutexGuard<VecDeque<Kept<K, T>>>, key: K, value: T) {
    all.retain(|kept| kept.key != key);
    let used = Instant::now();
    all.push_back(Kept { key, value, used });
    // Enough for two comparisons and the version that comes next.
    if all.len() > 8 {
        all.pop_front();
    }
}

pub(crate) fn snapshot(key: &str) -> Option<Snapshot> {
    get(SNAPSHOTS.lock().unwrap(), |k| k == key)
}
/// The one with all files that was asked for last.
pub(crate) fn newest(any: bool) -> Option<Snapshot> {
    let all = SNAPSHOTS.lock().unwrap();
    let mut whole = all.iter().rev().filter(|kept| !kept.value.partial);
    whole.next().filter(|_| any).map(|kept| kept.value.clone())
}
pub(crate) fn keep(key: &str, snapshot: &Snapshot) {
    put(SNAPSHOTS.lock().unwrap(), key.into(), snapshot.clone());
}
pub(crate) fn changes(at: &str, base: &str, budgets: &Budgets) -> Option<Arc<diff::Changes>> {
    let pair = pair(at, base, budgets);
    get(COMPARISONS.lock().unwrap(), |k| *k == pair)
}
pub(crate) fn keep_changes(at: &str, base: &str, budgets: &Budgets, changes: &Arc<diff::Changes>) {
    let pair = pair(at, base, budgets);
    put(COMPARISONS.lock().unwrap(), pair, changes.clone());
}

/// Lets go of what nobody asked for in this time, and says whether that was anything.
pub fn forget(unused: Duration) -> bool {
    fn old<K, T>(mut all: MutexGuard<VecDeque<Kept<K, T>>>, unused: Duration) -> bool {
        let before = all.len();
        all.retain(|kept| kept.used.elapsed() < unused);
        all.len() < before
    }
    let comparisons = old(COMPARISONS.lock().unwrap(), unused);
    old(SNAPSHOTS.lock().unwrap(), unused) || comparisons
}
