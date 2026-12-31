use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{Error, Result};

pub type Id = i64;

// Keep SQLite keys numeric. Stored JSON and tool results share the same ids.
macro_rules! ids {
    ($module:ident, $prefix:literal, $format:literal, $radix:literal) => {
        pub mod $module {
            use super::*;
            use serde::{Deserializer, Serializer, de::Error};

            pub fn format(id: Id) -> String {
                format!(concat!($prefix, $format), id)
            }

            pub fn parse<E: Error>(value: &str) -> std::result::Result<Id, E> {
                value
                    .strip_prefix($prefix)
                    // The numeric parser also accepts signs and uppercase hex digits.
                    .filter(|s| s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))
                    .and_then(|s| Id::from_str_radix(s, $radix).ok())
                    .filter(|&id| id > 0)
                    .ok_or_else(|| E::custom("Invalid id"))
            }

            pub fn serialize<S: Serializer>(id: &Id, s: S) -> std::result::Result<S::Ok, S::Error> {
                s.serialize_str(&format(*id))
            }

            pub fn deserialize<'de, D: Deserializer<'de>>(
                d: D,
            ) -> std::result::Result<Id, D::Error> {
                parse(&String::deserialize(d)?)
            }

            pub mod list {
                use super::*;
                pub fn serialize<S: Serializer>(
                    ids: &[Id],
                    s: S,
                ) -> std::result::Result<S::Ok, S::Error> {
                    ids.iter()
                        .copied()
                        .map(format)
                        .collect::<Vec<_>>()
                        .serialize(s)
                }
                pub fn deserialize<'de, D: Deserializer<'de>>(
                    d: D,
                ) -> std::result::Result<Vec<Id>, D::Error> {
                    Vec::<String>::deserialize(d)?
                        .iter()
                        .map(|v| parse(v))
                        .collect()
                }
            }
        }
    };
}
ids!(review_id, "rv_", "{:x}", 16);
ids!(thread_id, "th_", "{}", 10);
ids!(list_id, "rl_", "{}", 10);
pub(crate) mod optional_review {
    use super::*;
    use review_id::{format, parse};
    use serde::{Deserializer, Serializer};
    pub fn serialize<S: Serializer>(id: &Option<Id>, s: S) -> std::result::Result<S::Ok, S::Error> {
        id.map(format).serialize(s)
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(
        d: D,
    ) -> std::result::Result<Option<Id>, D::Error> {
        Option::<String>::deserialize(d)?
            .as_deref()
            .map(parse)
            .transpose()
    }
}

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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(untagged)]
pub enum Options {
    Named(String),
    Inline(Vec<Offer>),
}

// Written out, because serde does not say why no variant of an enum matched.
impl<'de> Deserialize<'de> for Options {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        use serde::de::Error;
        let list = match Value::deserialize(d)? {
            Value::String(name) => return Ok(Self::Named(name)),
            Value::Array(list) => list,
            _ => return Err(Error::custom("Expected a list of options or a set's name")),
        };
        let offer = |(i, value): (usize, Value)| {
            let problem = if !value.is_object() {
                Some("is not an object".into())
            } else {
                ["id", "label", "detail"].into_iter().find_map(|name| {
                    let field = value.get(name);
                    match field {
                        None if name != "detail" => Some(format!("has no {name}")),
                        None | Some(Value::String(_)) => None,
                        Some(Value::Null) if name == "detail" => None,
                        Some(_) => Some(format!("needs a string as its {name}")),
                    }
                })
            };
            if let Some(problem) = problem {
                return Err(Error::custom(format!(
                    "Option {} {problem}. An option takes id, label and detail.",
                    i + 1
                )));
            }
            serde_json::from_value(value).map_err(Error::custom)
        };
        list.into_iter()
            .enumerate()
            .map(offer)
            .collect::<std::result::Result<_, _>>()
            .map(Self::Inline)
    }
}

/// An answer as a caller gives it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Offer {
    #[serde(flatten)]
    pub choice: Choice,
    // Refused once a retry has had its chance to replay. Leaving these out of
    // the saved input keeps the keys of calls made before they were refused.
    #[serde(flatten, skip_serializing)]
    unknown: BTreeMap<String, Value>,
}

impl From<Choice> for Offer {
    fn from(choice: Choice) -> Self {
        Self {
            choice,
            unknown: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct OptionSets {
    pub sets: BTreeMap<String, Vec<Choice>>,
    pub blocking: String,
    pub non_blocking: String,
}

impl OptionSets {
    pub fn repository_options(&self, mode: Mode, input: Option<&Options>) -> bool {
        match input {
            Some(Options::Inline(_)) => return false,
            Some(Options::Named(name)) => name,
            None if mode == Mode::Blocking => &self.blocking,
            None => &self.non_blocking,
        }
        .starts_with("repository:")
    }

    pub fn resolve(&self, mode: Mode, input: Option<Options>) -> Result<Vec<Choice>> {
        let list = match input {
            Some(Options::Inline(list)) => {
                for offer in &list {
                    if let Some(field) = offer.unknown.keys().next() {
                        return Err(Error::Invalid(format!(
                            "Unknown field {} in option {}. An option takes id, label and detail.",
                            quoted(field),
                            quoted(&offer.choice.id)
                        )));
                    }
                }
                list.into_iter().map(|offer| offer.choice).collect()
            }
            other => {
                let name = match other {
                    Some(Options::Named(ref name)) => name,
                    _ if mode == Mode::Blocking => &self.blocking,
                    _ => &self.non_blocking,
                };
                self.sets
                    .get(name)
                    .cloned()
                    .ok_or_else(|| Error::Invalid(format!("Unknown option set {}", quoted(name))))?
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

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Item {
    #[serde(default)]
    pub id: String,
    /// Set by the store. Older records may have no attribution.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub added_by: Option<Author>,
    /// Consecutive items with the same title form a section in reading order.
    #[serde(default, alias = "priority", skip_serializing_if = "Option::is_none")]
    pub section: Option<String>,
    pub note: String,
    pub target: Value,
    /// The version that the lines of an entry in a repository's list are from. The kind
    /// sets it, and finds the lines in another version with it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<Value>,
}

impl Item {
    /// The ranges a reader can tick one by one, with their lines. A missing
    /// target has none, because there is no code to show for them.
    pub fn ranges(&self) -> Vec<(RangeRef, Value)> {
        if self.target["missing"] == true {
            return vec![];
        }
        [(Side::Head, "lines"), (Side::Base, "base_lines")]
            .into_iter()
            .flat_map(|(side, field)| {
                let ranges = self.target[field].as_array().into_iter().flatten();
                ranges
                    .enumerate()
                    .map(move |(index, lines)| (RangeRef { side, index }, lines.clone()))
            })
            .collect()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    Head,
    Base,
}

/// A range by its position in the target's `lines` or `base_lines`. It means
/// something only together with that exact target.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct RangeRef {
    pub side: Side,
    pub index: usize,
}

/// Ticked ranges of the items that are only partly read. An item is never
/// both here and among the check-offs.
pub type Partial = BTreeMap<String, BTreeSet<RangeRef>>;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReadingList {
    /// 0 before it is stored. Older keyed calls and documents have none.
    #[serde(default, skip_serializing_if = "unstored", with = "list_id")]
    pub id: Id,
    pub scope: String,
    pub kind: String,
    pub title: String,
    pub items: Vec<Item>,
}

fn unstored(id: &Id) -> bool {
    *id == 0
}

/// One of a repository's lists, without its entries.
#[derive(Debug, Clone, Serialize)]
pub struct ListSummary {
    #[serde(rename = "list_id", with = "list_id")]
    pub id: Id,
    #[serde(rename = "repo")]
    pub scope: String,
    pub title: String,
    /// None for one that the reader began.
    pub session: Option<String>,
    /// When an agent wrote it last.
    pub at: Time,
    pub read: usize,
    pub total: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct ListView {
    pub list: ReadingList,
    pub checks: BTreeMap<String, CheckOff>,
    pub partial: Partial,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Submission {
    pub kind: String,
    pub scope: String,
    pub agent: String,
    pub mode: Mode,
    pub title: String,
    // Keep the input of older keyed calls identical on replay.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub why: String,
    pub summary: String,
    #[serde(default, with = "optional_review")]
    pub follows: Option<Id>,
    pub payload: Value,
    pub items: Vec<Item>,
    pub options: Option<Options>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RevisionInput {
    #[serde(rename = "review_id", with = "review_id")]
    pub review: Id,
    pub payload: Value,
    // Keep the input of older keyed calls identical on replay.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub why: String,
    pub notes: String,
    pub items: Option<Vec<Item>>,
    pub options: Option<Options>,
    #[serde(default, with = "thread_id::list")]
    pub addresses: Vec<Id>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Amendment {
    #[serde(rename = "review_id", with = "review_id")]
    pub review: Id,
    pub revision: u32,
    // Keep the input of older keyed amendments identical on replay.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mode: Option<Mode>,
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    /// The revision's own reason. `why` is the reason for the whole change.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notes_why: Option<String>,
    pub summary: Option<String>,
    pub items: Option<Vec<Item>>,
}

/// What an amendment repeats from a submission but cannot change.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Submitted {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
    #[serde(with = "optional_review", skip_serializing_if = "Option::is_none")]
    pub follows: Option<Id>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub options: Option<Options>,
    #[serde(skip_serializing_if = "Value::is_null")]
    pub payload: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReviewDecision {
    #[serde(rename = "review_id", with = "review_id")]
    pub review: Id,
    pub revision: u32,
    pub option: Option<String>,
    pub note: Option<String>,
    #[serde(default)]
    pub close: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Revision {
    #[serde(rename = "revision")]
    pub number: u32,
    pub title: String,
    /// Why the change under review is needed. Older revisions have no reasons.
    #[serde(default)]
    pub why: String,
    pub summary: String,
    /// Why this revision was needed.
    #[serde(default)]
    pub notes_why: String,
    pub notes: String,
    pub payload: Value,
    #[serde(deserialize_with = "crate::legacy::rules")]
    pub rules: Value,
    /// Effective requirement, including path matches. Older revisions only saved the rules.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blocking_required: Option<bool>,
    pub items: Vec<Item>,
    pub changed: BTreeSet<String>,
    pub options: Vec<Choice>,
    pub default_options: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub repository_options: bool,
    pub warnings: Vec<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Removal {
    pub warnings: Vec<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Receipt {
    #[serde(rename = "review_id", with = "review_id")]
    pub review: Id,
    pub mode: Mode,
    #[serde(flatten)]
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub browser_session: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_session: Option<String>,
    pub revision: u32,
    /// None when the reader finished without choosing one.
    pub option: Option<Choice>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub repository_options: bool,
    pub note: Option<String>,
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub data: Value,
    #[serde(rename = "answered_at")]
    pub at: Time,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Progress {
    pub read: usize,
    pub unread: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Summary {
    #[serde(with = "review_id")]
    pub id: Id,
    pub scope: String,
    pub kind: String,
    pub title: String,
    pub agent: String,
    pub session: String,
    #[serde(default, with = "optional_review")]
    pub follows: Option<Id>,
    pub mode: Mode,
    pub status: Status,
    pub latest_revision: u32,
    pub response: Option<Response>,
    pub items: Progress,
    pub open_threads: usize,
    #[serde(default)]
    pub new_activity: bool,
    pub updated: Time,
}

/// The cross-repository list has no answer, session, item or discussion content.
#[derive(Debug, Serialize)]
pub struct InboxSummary {
    #[serde(with = "review_id")]
    pub id: Id,
    pub scope: String,
    pub title: String,
    pub mode: Mode,
    pub status: Status,
    pub latest_revision: u32,
    pub items: Progress,
    pub open_threads: usize,
    pub new_activity: bool,
    pub updated: Time,
}

/// All agent-visible state in one snapshot. Drafts, held comments
/// and answers still within the undo window are private.
#[derive(Debug, Clone, Serialize)]
pub struct AgentReview {
    pub pin_pending: bool,
    /// Current summary, including the latest revision's answer.
    pub review: Summary,
    pub revision: Revision,
    pub checks: BTreeMap<String, CheckOff>,
    pub partial: Partial,
    /// Delivered answer to the selected revision.
    pub response: Option<Response>,
    pub threads: Vec<Thread>,
}

#[derive(Deserialize)]
pub struct ReaderAnswer {
    pub option: Option<String>,
    pub displayed: Option<Choice>,
    pub note: Option<String>,
    #[serde(default)]
    pub flag: Option<bool>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Entry {
    pub review: Summary,
    pub flagged: bool,
    pub held: Option<Held>,
    pub new_activity: bool,
    pub hold_comments: bool,
    /// Whether the reader opened the latest revision, in any window.
    pub opened: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Held {
    pub response: Response,
    /// The review was flagged with this answer. Undo takes both back.
    pub flag: bool,
    /// None means the review ended without sending this answer.
    pub due: Option<Time>,
}

#[derive(Debug, Clone, Serialize)]
pub struct View {
    pub held_comments: usize,
    pub pin_pending: bool,
    pub entry: Entry,
    pub revision: Revision,
    pub checks: BTreeMap<String, CheckOff>,
    pub partial: Partial,
    pub response: Option<Response>,
    /// The latest answer to a revision before this one.
    pub answered: Option<Response>,
    /// What the agent said of the revisions between the two, newest first.
    pub since: Vec<Sent>,
    pub threads: Vec<Thread>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Sent {
    pub revision: u32,
    pub why: String,
    pub notes: String,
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quote: Option<String>,
    /// Where the reader selected a push, before mapping it onto the review.
    /// Alone, without `data`, it places a comment on code outside the review.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<Value>,
    pub data: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Target {
    Review {
        #[serde(with = "review_id")]
        review: Id,
        revision: u32,
    },
    /// For reading lists: the caller's own last one there, or else the newest.
    Scope { scope: String, kind: String },
    List {
        scope: String,
        #[serde(with = "list_id")]
        list: Id,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "by", rename_all = "snake_case")]
pub enum Author {
    Human {
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        assistant_drafted: bool,
    },
    Agent {
        session: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Comment {
    #[serde(flatten)]
    pub by: Author,
    pub body: String,
    pub at: Time,
    pub draft: bool,
    #[serde(default)]
    pub push: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Thread {
    #[serde(with = "thread_id")]
    pub id: Id,
    pub kind: String,
    pub scope: String,
    #[serde(default, with = "optional_review")]
    pub review: Option<Id>,
    pub revision: Option<u32>,
    /// Only present on discussions saved before plain comments.
    #[serde(rename = "intent", default, skip_serializing_if = "Option::is_none")]
    pub legacy_intent: Option<String>,
    pub state: State,
    /// Present when an agent set the current state, independently of later replies or claims.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state_session: Option<String>,
    /// Set in what a person sees, when their reply or their change of the state is the latest.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub person_last: bool,
    pub addressed_in: Option<u32>,
    pub claimed_by: Option<String>,
    /// Set in what a person sees of a push: the last agent whose wait returned it. An agent
    /// that claims it and gives it back, or lets the claim run out, does not have it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub received_by: Option<String>,
    pub original: Anchor,
    pub anchor: Anchor,
    pub outdated: bool,
    pub comments: Vec<Comment>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Reply {
    #[serde(rename = "thread_id", with = "thread_id")]
    pub thread: Id,
    #[serde(default)]
    pub claim: bool,
    // Keep the original serialized input for saved calls made before release existed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub release: bool,
    pub body: Option<String>,
    pub state: Option<State>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Event {
    pub seq: Id,
    pub scope: String,
    #[serde(default, with = "optional_review")]
    pub review: Option<Id>,
    pub kind: String,
    pub by: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
    pub at: Time,
    #[serde(rename = "type")]
    pub name: String,
    #[serde(flatten)]
    pub data: Value,
}

/// A name from a request, as a refusal gives it back: its start, if it is long.
/// An agent token has 64 characters, so little of it comes back.
pub fn quoted(name: &str) -> String {
    let start: String = name.chars().take(20).collect();
    let more = if start.len() < name.len() { "…" } else { "" };
    format!("{start:?}{more}")
}

/// Why a value from a request does not fit. Serde repeats all of it, up to what
/// it expected in its place, which can be names in the same marks.
pub fn misfit(error: &serde_json::Error) -> String {
    let text = error.to_string();
    let value = text.find(['"', '`']).and_then(|mark| {
        let ends = ["expected", "there are"].map(|e| format!("{}, {e} ", &text[mark..=mark]));
        Some((mark + 1, ends.iter().filter_map(|e| text.rfind(e)).max()?))
    });
    let long = value.and_then(|(start, end)| {
        let cut = text.get(start..end)?.char_indices().nth(20)?.0 + start;
        // Not in the middle of an escaped character.
        let kept = text[..cut].trim_end_matches('\\');
        Some(format!("{kept}{}…{}", &text[end..=end], &text[end + 1..]))
    });
    long.unwrap_or(text)
}

#[test]
fn a_misfit_keeps_what_was_expected() {
    use serde_json::json;
    #[derive(Debug, Deserialize)]
    #[serde(deny_unknown_fields, rename_all = "lowercase")]
    #[allow(dead_code)]
    enum Side {
        Head,
        Base,
    }
    #[derive(Debug, Deserialize)]
    #[serde(deny_unknown_fields)]
    #[allow(dead_code)]
    struct Place {
        path: Option<String>,
        lines: Option<u32>,
        side: Option<Side>,
    }
    let says = |value| misfit(&serde_json::from_value::<Place>(value).unwrap_err());
    let long = "n".repeat(1000);
    let cut = "n".repeat(20);
    for (value, message) in [
        (
            json!({"line":1}),
            "unknown field `line`, expected one of `path`, `lines`, `side`".into(),
        ),
        (
            json!({&long:1}),
            format!("unknown field `{cut}`…, expected one of `path`, `lines`, `side`"),
        ),
        (
            json!({"side":"both"}),
            "unknown variant `both`, expected `head` or `base`".into(),
        ),
        (
            json!({"side":long}),
            format!("unknown variant `{cut}`…, expected `head` or `base`"),
        ),
        (
            json!({"lines":"a, \"b"}),
            r#"invalid type: string "a, \"b", expected u32"#.into(),
        ),
        (
            json!({"lines":format!("a\", expected `b`, {long}")}),
            r#"invalid type: string "a\", expected `b`, n"…, expected u32"#.into(),
        ),
        (
            json!({"lines":-1}),
            "invalid value: integer `-1`, expected u32".into(),
        ),
    ] {
        assert_eq!(says(value), message);
    }
}
