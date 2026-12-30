//! The order of what a person ticks off. Each page numbers its choices, and sends all
//! that have no answer once more, in one request, when it goes away. So requests can
//! overtake each other, and an older one can come after the choice that replaced it.
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
};

/// The choice of one page.
#[derive(serde::Deserialize)]
pub(crate) struct Turn {
    page: String,
    n: u64,
}

/// The last choice taken up of each page that chose something on one list.
#[derive(Default)]
pub(crate) struct Taken(VecDeque<(String, u64)>);

// A late request is seconds late, so the last few are enough.
const KEPT: usize = 64;

impl Taken {
    /// Whether to act on it. A number says nothing about another page's choices, nor
    /// about those without one.
    pub fn take(&mut self, turn: Option<Turn>) -> bool {
        let Some(Turn { page, n }) = turn else {
            return true;
        };
        if let Some((_, last)) = self.0.iter_mut().find(|(known, _)| *known == page) {
            let newer = n > *last;
            *last = n.max(*last);
            return newer;
        }
        self.0.push_back((page, n));
        if self.0.len() > KEPT {
            self.0.pop_front();
        }
        true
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
fn only_an_older_choice_of_the_same_page_is_left_out() {
    let mut taken = Taken::default();
    let mut take = |page: &str, n| {
        let page = page.to_owned();
        taken.take(Some(Turn { page, n }))
    };
    assert!(take("a", 2));
    assert!(!take("a", 1) && !take("a", 2));
    // Another window counts for itself.
    assert!(take("b", 1) && take("a", 3));
    assert!(taken.take(None));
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
