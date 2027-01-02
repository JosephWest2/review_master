//! What is still expected of an agent, said in the reply it reads last.
use super::Api;
use crate::operations::Action;
use rvw_core::{Mode, Status, review_id};
use serde_json::{Value, json};

/// Who asked, and how that agent would make its next call.
pub(crate) struct Caller {
    pub session: String,
    pub command_line: bool,
    /// The call named its session. Otherwise the name was made up for one
    /// command, or is the one of the MCP connection.
    pub named: bool,
}

/// The window tells of the last show of each session that is not on the screen. An agent
/// hears of its own. An unnamed command has another session each time, so it hears of the
/// last one.
fn own_show(caller: &Caller, result: &mut Value) {
    let Some(shows) = result.get("not_shown").filter(|shows| !shows.is_string()) else {
        return;
    };
    let shows = shows.as_array().cloned().unwrap_or_default();
    let any = caller.command_line && !caller.named;
    let own = shows
        .iter()
        .rfind(|s| any || s["session"] == caller.session)
        .map(|s| s["show"].clone());
    if let Some(own) = own {
        result["not_shown"] = own;
    } else if let Some(fields) = result.as_object_mut() {
        fields.remove("not_shown");
    }
}

impl Api {
    pub(crate) async fn next(&self, action: Action, caller: &Caller, result: &mut Value) {
        own_show(caller, result);
        if matches!(action, Action::SetList | Action::Add) {
            let next = self.settings();
            let next = next.text("guidance.next.list");
            if result["view"].is_string() && result["offered"] != true && !next.trim().is_empty() {
                result["next"] = json!(next.trim());
            }
            return;
        }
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
        // Another agent can amend or revise, and goes on under the name it gives.
        // Without one, this may be the review's own agent on a new connection.
        let session = if caller.named {
            &caller.session
        } else {
            &review.session
        };
        if action != Action::Status {
            result["session"] = json!(session);
        }
        if review.mode != Mode::Blocking || review.status != Status::Pending {
            return;
        }
        // Someone who only reads the review has nothing to wait for.
        if action == Action::Status && review.session != caller.session {
            return;
        }
        let id = review_id::format(id);
        let wait = if caller.command_line {
            format!("rvw wait {id} --session={}", quoted(session))
        } else {
            let mut args = json!({"reviews":[id]});
            if caller.named || *session != caller.session {
                args["caller"] = json!(session);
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

/// For a POSIX shell and for fish, which reads a backslash inside single
/// quotes as an escape. Outside them both read two backslashes as one.
fn quoted(name: &str) -> String {
    if name
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b"-_./:@".contains(&b))
    {
        name.into()
    } else {
        let mut text = String::from("'");
        for c in name.chars() {
            match c {
                '\'' | '\\' => text.extend(['\'', '\\', c, '\'']),
                _ => text.push(c),
            }
        }
        text + "'"
    }
}

#[test]
fn a_session_name_survives_the_shell() {
    assert_eq!(quoted("codex-1"), "codex-1");
    assert_eq!(quoted("Joe's $HOME"), r"'Joe'\''s $HOME'");
    assert_eq!(quoted(r"a\\b c\"), r"'a'\\''\\'b c'\\''");
}
