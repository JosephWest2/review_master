//! What is still expected of an agent, said in the reply it reads last.
use super::Api;
use crate::operations::Action;
use rvw_core::Mode;
use serde_json::{Value, json};

/// Who asked, and how that agent would make its next call.
pub(crate) struct Caller {
    pub session: String,
    pub command_line: bool,
    /// The command had no session name, so it got one.
    pub unnamed: bool,
    /// An MCP call named its caller instead of using the connection's session.
    pub given: bool,
}

/// A comparison with fewer changed lines is small enough for short notes.
const SMALL_CHANGE: u64 = 50;

impl Api {
    pub(crate) async fn next(&self, action: Action, caller: &Caller, result: &mut Value) {
        use Action::*;
        let id = match action {
            Submit | Amend | Revise => &result["review_id"],
            Status => &result["review"]["id"],
            _ => return,
        };
        let Ok(id) = super::dispatch::review(id) else {
            return;
        };
        let Ok(review) = self.store.get(id).await else {
            return;
        };
        if action != Status {
            result["session"] = json!(review.session);
        }
        let settings = self.settings();
        let session = if caller.unnamed {
            &review.session
        } else {
            &caller.session
        };
        let id = rvw_core::review_id::format(id);
        let calls = Calls {
            caller,
            session,
            id: &id,
            revision: review.latest_revision,
        };
        let mut said = vec![];
        if action == Submit && short_notes(result, self.suggested_note_words(&review.scope).await) {
            said.push(settings.text("guidance.next.short_notes"));
        }
        if review.mode == Mode::Blocking && review.status == rvw_core::Status::Pending {
            if review.open_threads > 0 {
                let text = settings.text("guidance.next.discussions");
                said.push(text.replace("{count}", &review.open_threads.to_string()));
            }
            said.push(settings.text("guidance.next.waiting"));
        }
        said.retain(|text| !text.trim().is_empty());
        if !said.is_empty() {
            result["next"] = json!(calls.fill(&said.join("\n\n")));
        }
    }
}

impl Api {
    /// A repository can have its own suggested length.
    async fn suggested_note_words(&self, repo: &str) -> u64 {
        const KEY: &str = "review.suggested_note_words";
        let settings = self.settings();
        let found = self.code.reader(repo).ok().map(|reader| {
            let settings = settings.clone();
            tokio::task::spawn_blocking(move || settings.in_repository(&reader, KEY))
        });
        let found = match found {
            Some(task) => task.await.ok().and_then(|value| value.ok()),
            None => None,
        };
        found
            .and_then(|value| value.as_u64())
            .unwrap_or_else(|| settings.number(KEY) as u64)
    }
}

/// Most notes on a change of some size are shorter than a quarter of the
/// suggested length. A reading list without a comparison has no stats.
fn short_notes(result: &Value, suggested: u64) -> bool {
    let changed = |side| result["stats"][side].as_u64().unwrap_or(0);
    let notes = result["items"].as_array().map_or(&[][..], Vec::as_slice);
    let short = notes
        .iter()
        .filter(|item| words(item["note"].as_str().unwrap_or_default()) * 4 < suggested)
        .count();
    changed("added") + changed("removed") >= SMALL_CHANGE && short * 2 > notes.len()
}

/// Chinese and Japanese put no spaces between words of about two characters.
fn words(text: &str) -> u64 {
    let unspaced = text
        .chars()
        .filter(|c| ('\u{2e80}'..'\u{ac00}').contains(c));
    (text.split_whitespace().count() + unspaced.count() / 2) as u64
}

struct Calls<'a> {
    caller: &'a Caller,
    session: &'a str,
    id: &'a str,
    revision: u32,
}

impl Calls<'_> {
    fn fill(&self, text: &str) -> String {
        let (id, revision) = (self.id, self.revision);
        let calls = if self.caller.command_line {
            let session = quoted(self.session);
            [
                ("{wait}", format!("rvw wait {id} --session={session}")),
                (
                    "{reply}",
                    format!("rvw reply THREAD_ID --claim --body=TEXT --session={session}"),
                ),
                (
                    "{amend}",
                    format!("rvw amend {id} --revision {revision} --input FILE"),
                ),
                ("{status}", format!("rvw status {id}")),
            ]
        } else {
            let call = |tool: &str, mut args: Value| {
                if self.caller.given {
                    args["caller"] = json!(self.session);
                }
                format!("{tool} {args}")
            };
            [
                ("{wait}", call("wait_for_feedback", json!({"reviews":[id]}))),
                (
                    "{reply}",
                    call(
                        "reply_to_thread",
                        json!({"thread_id":"…","claim":true,"body":"…"}),
                    ),
                ),
                (
                    "{amend}",
                    call(
                        "amend_review",
                        json!({"review_id":id,"revision":revision,"items":["…"]}),
                    ),
                ),
                ("{status}", call("get_review", json!({"review_id":id}))),
            ]
        };
        calls.iter().fold(text.to_owned(), |text, (name, call)| {
            text.replace(name, call)
        })
    }
}

fn quoted(name: &str) -> String {
    if name
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b"-_./:@".contains(&b))
    {
        name.into()
    } else {
        format!("'{}'", name.replace('\'', r"'\''"))
    }
}

#[test]
fn notes_count_as_short_only_on_a_change_that_needs_more() {
    let judge = |lines: u64, lengths: &[usize], suggested| {
        let items: Vec<_> = lengths
            .iter()
            .map(|n| json!({"note":"word ".repeat(*n)}))
            .collect();
        let result = json!({"stats":{"added":lines,"removed":0},"items":items});
        short_notes(&result, suggested)
    };
    assert!(judge(300, &[20, 25, 30, 90], 150));
    assert!(!judge(300, &[20, 25, 60, 90], 150));
    assert!(!judge(49, &[20, 25, 30], 150));
    assert!(!judge(300, &[20, 25, 30], 60));
    assert!(!judge(300, &[], 150));
    let list = json!({"stats":null,"items":[{"note":"Start here"}]});
    assert!(!short_notes(&list, 150));
    assert_eq!(words("以前はロックを取らずに読んでいた。"), 9);
}

#[test]
fn a_session_name_survives_the_shell() {
    assert_eq!(quoted("codex-1"), "codex-1");
    assert_eq!(quoted("Joe's $HOME"), r"'Joe'\''s $HOME'");
}
