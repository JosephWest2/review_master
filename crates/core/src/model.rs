use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{Error, Result};

pub type Id = i64;
/// Milliseconds since the Unix epoch, including across daemon restarts.
pub type Time = i64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    Blocking,
    NonBlocking,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Pending,
    Responded,
    Closed,
    Withdrawn,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Choice {
    pub id: String,
    pub label: String,
    pub detail: Option<String>,
    #[serde(default)]
    pub go_ahead: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Options {
    Named(String),
    Inline(Vec<Choice>),
}

#[derive(Debug, Clone)]
pub struct OptionSets {
    pub sets: BTreeMap<String, Vec<Choice>>,
    pub blocking: String,
    pub non_blocking: String,
}

impl Default for OptionSets {
    fn default() -> Self {
        let choice = |id: &str, label: &str, go_ahead| Choice {
            id: id.into(),
            label: label.into(),
            detail: None,
            go_ahead,
        };
        Self {
            sets: BTreeMap::from([
                (
                    "approve_or_reject".into(),
                    vec![
                        choice("approve", "Approve", true),
                        choice("reject", "Request changes", false),
                    ],
                ),
                ("seen".into(), vec![choice("seen", "Seen", false)]),
            ]),
            blocking: "approve_or_reject".into(),
            non_blocking: "seen".into(),
        }
    }
}

impl OptionSets {
    pub(crate) fn resolve(&self, mode: Mode, input: Option<Options>) -> Result<Vec<Choice>> {
        let list = match input {
            Some(Options::Inline(list)) => list,
            other => {
                let name = match other {
                    Some(Options::Named(ref name)) => name,
                    _ if mode == Mode::Blocking => &self.blocking,
                    _ => &self.non_blocking,
                };
                self.sets
                    .get(name)
                    .cloned()
                    .ok_or_else(|| Error::Invalid(format!("Unknown option set {name}")))?
            }
        };
        let mut ids = BTreeSet::new();
        if list.is_empty()
            || list
                .iter()
                .any(|c| c.id.trim().is_empty() || c.label.trim().is_empty() || !ids.insert(&c.id))
        {
            return Err(Error::Invalid(
                "Offer at least one labelled option with a unique, nonempty id".into(),
            ));
        }
        Ok(list)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Priority {
    High,
    Medium,
    Low,
    Unlisted,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub id: String,
    pub priority: Priority,
    pub note: String,
    pub target: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Submission {
    pub kind: String,
    pub scope: String,
    pub agent: String,
    pub mode: Mode,
    pub title: String,
    pub summary: String,
    pub follows: Option<Id>,
    pub payload: Value,
    pub items: Vec<Item>,
    pub options: Option<Options>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RevisionInput {
    pub review: Id,
    pub payload: Value,
    pub notes: String,
    pub items: Option<Vec<Item>>,
    pub options: Option<Options>,
    pub addresses: Vec<Id>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Amendment {
    pub review: Id,
    pub revision: u32,
    pub title: Option<String>,
    pub summary: Option<String>,
    pub items: Option<Vec<Item>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Revision {
    pub number: u32,
    pub title: String,
    pub summary: String,
    pub notes: String,
    pub payload: Value,
    pub rules: Value,
    pub items: Vec<Item>,
    pub changed: BTreeSet<String>,
    pub options: Vec<Choice>,
    pub warnings: Vec<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Receipt {
    pub review: Id,
    pub mode: Mode,
    pub revision: Revision,
    pub carried: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CheckOff {
    pub at: Time,
    pub carried: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Response {
    pub revision: u32,
    pub option: Choice,
    pub note: Option<String>,
    pub data: Value,
    pub at: Time,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Summary {
    pub id: Id,
    pub scope: String,
    pub kind: String,
    pub title: String,
    pub agent: String,
    pub session: String,
    pub follows: Option<Id>,
    pub mode: Mode,
    pub status: Status,
    pub latest_revision: u32,
    pub response: Option<Response>,
    pub read: usize,
    pub unread: usize,
    pub unread_unlisted: usize,
    pub open_threads: usize,
    pub open_must_fix: usize,
    pub updated: Time,
}

/// All agent-visible state in one snapshot. Individual check-offs, drafts
/// and answers still within the undo window are private.
#[derive(Debug, Clone, Serialize)]
pub struct AgentReview {
    pub review: Summary,
    pub revision: Revision,
    pub threads: Vec<Thread>,
}

#[derive(Debug, Clone)]
pub struct Entry {
    pub review: Summary,
    pub held: Option<Held>,
    pub new_activity: bool,
    pub hold_comments: bool,
}

#[derive(Debug, Clone)]
pub struct Held {
    pub response: Response,
    /// None means the review was withdrawn and this answer was never sent.
    pub due: Option<Time>,
}

#[derive(Debug, Clone)]
pub struct View {
    pub entry: Entry,
    pub revision: Revision,
    pub checks: BTreeMap<String, CheckOff>,
    pub response: Option<Response>,
    pub threads: Vec<Thread>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Intent {
    MustFix,
    Suggestion,
    Question,
    Note,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Open,
    Addressed,
    Declined,
    Resolved,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Anchor {
    pub summary: String,
    pub quote: Option<String>,
    pub data: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum Target {
    Review(Id, u32),
    Scope { scope: String, kind: String },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum Author {
    Human { assistant_drafted: bool },
    Agent { session: String },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Comment {
    pub by: Author,
    pub body: String,
    pub at: Time,
    pub draft: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Thread {
    pub id: Id,
    pub kind: String,
    pub scope: String,
    pub review: Option<Id>,
    pub revision: Option<u32>,
    pub intent: Intent,
    pub state: State,
    pub addressed_in: Option<u32>,
    pub claimed_by: Option<String>,
    pub original: Anchor,
    pub anchor: Anchor,
    pub outdated: bool,
    pub comments: Vec<Comment>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Reply {
    pub thread: Id,
    pub claim: bool,
    pub body: Option<String>,
    pub state: Option<State>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Event {
    pub seq: Id,
    pub scope: String,
    pub review: Option<Id>,
    pub kind: String,
    pub by: String,
    pub at: Time,
    #[serde(rename = "type")]
    pub name: String,
    pub data: Value,
}
