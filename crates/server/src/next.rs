//! What is still expected of an agent, said in the reply it reads last.
use super::Api;
use crate::operations::Action;
use rvw_core::{Mode, Status, review_id};
use serde_json::{Value, json};

/// Who asked, and how that agent would make its next call.
pub(crate) struct Caller {
    pub session: String,
    pub command_line: bool,
    /// The command had no session name, so it got one.
    pub unnamed: bool,
    /// An MCP call named its session instead of using the connection's.
    pub given: bool,
}

impl Api {
    pub(crate) async fn next(&self, action: Action, caller: &Caller, result: &mut Value) {
        let id = match action {
            Action::Submit | Action::Amend | Action::Revise => &result["review_id"],
            Action::Status => &result["review"]["id"],
            _ => return,
        };
        let Ok(id) = super::dispatch::review(id) else {
            return;
        };
        let Ok(review) = self.store.get(id).await else {
            return;
        };
        if action != Action::Status {
            result["session"] = json!(review.session);
        }
        if review.mode != Mode::Blocking || review.status != Status::Pending {
            return;
        }
        let id = review_id::format(id);
        let wait = if caller.command_line {
            let session = if caller.unnamed {
                &review.session
            } else {
                &caller.session
            };
            format!("rvw wait {id} --session={}", quoted(session))
        } else {
            let mut args = json!({"reviews":[id]});
            if caller.given {
                args["caller"] = json!(caller.session);
            } else if review.session != caller.session {
                args["caller"] = json!(review.session);
            }
            format!("wait_for_feedback {args}")
        };
        let settings = self.settings();
        let mut next = settings
            .text("guidance.next.waiting")
            .replace("{wait}", &wait);
        if review.open_threads > 0 {
            let count = review.open_threads.to_string();
            next += " ";
            next += &settings
                .text("guidance.next.discussions")
                .replace("{count}", &count);
        }
        if !next.trim().is_empty() {
            result["next"] = json!(next.trim());
        }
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
fn a_session_name_survives_the_shell() {
    assert_eq!(quoted("codex-1"), "codex-1");
    assert_eq!(quoted("Joe's $HOME"), r"'Joe'\''s $HOME'");
}
