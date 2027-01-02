//! The order of what a person ticks off. Each page numbers its choices, and sends all
//! that have no answer once more, in one request, when it goes away. So requests can
//! overtake each other, and an older one can come after the choice that replaced it.
use std::{
    collections::{BTreeMap, VecDeque},
    sync::{Arc, Mutex},
};

/// The choice of one page.
#[derive(Clone, serde::Deserialize)]
pub(crate) struct Turn {
    page: String,
    n: u64,
}

/// Each page that chose something on one list, with its last choice and why some failed.
#[derive(Default)]
pub(crate) struct Taken(VecDeque<(String, u64, BTreeMap<u64, String>)>);

// A late request is seconds late, so the last few are enough.
const KEPT: usize = 64;

impl Taken {
    /// What became of a choice that has come before, or that a later one of its page
    /// replaced. Without it, the choice counts, as do those without a number.
    pub fn outcome(&self, turn: Option<&Turn>) -> Option<Result<(), String>> {
        let Turn { page, n } = turn?;
        let (_, last, failed) = self.0.iter().find(|(known, ..)| known == page)?;
        match failed.get(n) {
            // One that failed still replaces those before it: the person had changed their
            // mind, and hears of the error. Only the newest is tried again.
            Some(why) if n < last => Some(Err(why.clone())),
            None if n <= last => Some(Ok(())),
            _ => None,
        }
    }
    /// Once the choice is stored, or was refused.
    pub fn note(&mut self, turn: Option<Turn>, error: Option<String>) {
        let Some(Turn { page, n }) = turn else {
            return;
        };
        let at = self.0.iter().position(|(known, ..)| *known == page);
        let at = at.unwrap_or_else(|| {
            if self.0.len() == KEPT {
                self.0.pop_front();
            }
            self.0.push_back((page, n, BTreeMap::new()));
            self.0.len() - 1
        });
        let (_, last, failed) = &mut self.0[at];
        *last = n.max(*last);
        match error {
            Some(why) => failed.insert(n, why),
            None => failed.remove(&n),
        };
    }
}

type Line = Arc<tokio::sync::Mutex<Taken>>;

/// Lists are apart, so that a disk that does not answer holds up only its own.
#[derive(Clone, Default)]
pub(crate) struct Turns(Arc<Mutex<VecDeque<(String, Line)>>>);

impl Turns {
    /// Waits for the choices on this list that came before.
    pub async fn line(&self, list: String) -> tokio::sync::OwnedMutexGuard<Taken> {
        let line = {
            let mut lines = self.0.lock().unwrap();
            let at = lines.iter().position(|(known, _)| *known == list);
            let (_, line) = at
                .and_then(|at| lines.remove(at))
                .unwrap_or_else(|| (list.clone(), Line::default()));
            lines.push_back((list, line.clone()));
            if lines.len() > KEPT
                && let Some(idle) = lines.iter().position(|(_, l)| Arc::strong_count(l) == 1)
            {
                lines.remove(idle);
            }
            line
        };
        line.lock_owned().await
    }
}

#[test]
fn a_choice_counts_unless_it_is_stored_or_a_later_one_of_its_page_came() {
    let mut taken = Taken::default();
    let turn = |page: &str, n| {
        let page = page.to_owned();
        Some(Turn { page, n })
    };
    let failed = || Some("no Git".to_owned());
    taken.note(turn("a", 2), None);
    assert_eq!(taken.outcome(turn("a", 1).as_ref()), Some(Ok(())));
    assert_eq!(taken.outcome(turn("a", 2).as_ref()), Some(Ok(())));
    assert_eq!(taken.outcome(turn("a", 3).as_ref()), None);
    // Another window counts for itself.
    assert_eq!(taken.outcome(turn("b", 1).as_ref()), None);
    assert_eq!(taken.outcome(None), None);
    // One that failed is tried again, but not after a later one.
    taken.note(turn("a", 4), failed());
    assert_eq!(taken.outcome(turn("a", 3).as_ref()), Some(Ok(())));
    assert_eq!(taken.outcome(turn("a", 4).as_ref()), None);
    taken.note(turn("a", 5), failed());
    assert_eq!(
        taken.outcome(turn("a", 4).as_ref()),
        Some(Err(failed().unwrap()))
    );
    taken.note(turn("a", 5), None);
    assert_eq!(taken.outcome(turn("a", 5).as_ref()), Some(Ok(())));
}

/// Asking Git first would let a quick choice overtake a slow one.
#[tokio::test]
async fn a_choice_waits_for_the_one_before_it_on_its_list_alone() {
    use serde_json::json;
    let dir = tempfile::tempdir().unwrap();
    let api = crate::Api::open(dir.path(), 0, "a".repeat(64))
        .await
        .unwrap();
    for action in ["check_item", "read_files"] {
        let input = |repo: &str| json!({"repo":repo,"mark":{}});
        let first = api
            .turns
            .line(crate::dispatch::line_of(action, &input("/a")));
        let first = first.await;
        // Neither is a repository, so one that has its turn is refused.
        let mut next = Box::pin(api.take_choice(action, input("/a")));
        let soon = std::time::Duration::from_millis(100);
        assert!(tokio::time::timeout(soon, &mut next).await.is_err());
        assert!(api.take_choice(action, input("/b")).await.is_err());
        drop(first);
        assert!(next.await.is_err());
    }
}
