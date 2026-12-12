//! One public contract for the HTTP dispatcher, CLI parser and stdio discovery.
use serde_json::{Value, json};

pub const GUIDANCE: &str = "A blocking review waits for the reader's answer before work continues. Only a go-ahead covers landing that exact revision. Feedback can arrive earlier. Send fixes as revisions to keep the reader's threads and check-offs.";

const RUBRIC: &[(&str, &str)] = &[
    (
        "high",
        "Read every line. Costly mistakes, contracts and defaults, design choices, uncertain or untested changes, new dependencies, permissions or build steps.",
    ),
    (
        "medium",
        "Read for shape and sample details. Tested implementation, substantial refactors and tests defining critical behaviour.",
    ),
    (
        "low",
        "A glance. Mechanical changes, generated files, formatting and fixtures.",
    ),
];

pub fn guidelines(sets: rvw_core::OptionSets) -> Value {
    json!({"rubric":RUBRIC.iter().copied().collect::<std::collections::BTreeMap<_,_>>(),
        "suggested_note_words":60,"option_sets":sets.sets,
        "policy":{"default_mode":"blocking","require_blocking":false,
            "default_options":{"blocking":sets.blocking,"non_blocking":sets.non_blocking}},
        "guidance":GUIDANCE})
}

pub struct Operation {
    pub action: Action,
    pub name: &'static str,
    pub command: &'static str,
    pub description: &'static str,
    pub required: &'static [&'static str],
    pub optional: &'static [&'static str],
    result: &'static [&'static str],
}

const RECEIPT: &[&str] = &[
    "review_id",
    "revision",
    "url",
    "mode",
    "base",
    "head",
    "options",
    "items",
    "warnings",
    "carried",
    "stats",
];
pub const ERRORS: &[&str] = &[
    "invalid",
    "unauthorized",
    "forbidden",
    "missing",
    "conflict",
    "timeout",
    "internal",
];

macro_rules! operations {
    ($($action:ident, $name:literal, $command:literal, $description:literal, $required:expr, $optional:expr, $result:expr;)+) => {
        #[derive(Clone, Copy, PartialEq, Eq)]
        pub enum Action { $($action,)+ }
        pub static OPERATIONS: &[Operation] = &[$(Operation {
            action: Action::$action, name:$name, command:$command, description:$description,
            required:$required, optional:$optional, result:$result
        },)+];
    }
}

operations! {
    Guidelines, "get_guidelines", "guidelines", "Read the repository's rubric, review policy and default answers.",
        &["repo"], &[], &["rubric","suggested_note_words","policy","option_sets","guidance"];
    Submit, "submit_review", "submit", "Ask for a reading of a snapshot or comparison. Offer answers that explain what happens next.",
        &["repo","head"], &["base","compare","mode","title","summary","agent","session","follows","items","options","key"], RECEIPT;
    Amend, "amend_review", "amend", "Correct the description or reading list before the reader answers.",
        &["review_id","revision"], &["title","summary","items","key"], RECEIPT;
    Revise, "submit_revision", "revise", "Send fixes on a new head while keeping threads and applicable check-offs.",
        &["review_id","head"], &["base","compare","notes","items","options","addresses","key"], RECEIPT;
    Status, "get_review", "status", "Read the current revision, progress, threads and answer.",
        &["review_id"], &[], &["review","revision","threads","pin_pending","url"];
    Wait, "wait_for_feedback", "wait", "Wait for feedback on reviews, a session or a repository. Reuse the cursor to pick up where you left off.",
        &[], &["reviews","session","repo","until","cursor"], &["events","reviews","removed","cursor","more","timed_out"];
    Reply, "reply_to_thread", "reply", "Claim a thread to coordinate work, reply, or mark it addressed or declined.",
        &["thread_id"], &["claim","body","state","key"], &["thread"];
    Withdraw, "withdraw_review", "withdraw", "Take back abandoned work. Its history remains available.",
        &["review_id"], &["key"], &["withdrawn"];
    List, "list_reviews", "list", "Find reviews and outstanding feedback, including standalone threads.",
        &["repo"], &["open_threads","status"], &["reviews","threads"];
    Add, "add_items", "add-items", "Append reading suggestions to a review revision or the repository list.",
        &["items"], &["review_id","revision","repo","key"], &["items"];
    SetList, "set_reading_list", "reading-list set", "Write the repository's reading list while preserving the reader's additions.",
        &["repo","title","items"], &["key"], &["repo","title","items"];
    GetList, "get_reading_list", "reading-list get", "Read the repository's current reading list and authors.",
        &["repo"], &[], &["repo","title","items"];
    RemoveList, "remove_reading_list", "reading-list remove", "Remove a repository list containing only agent additions.",
        &["repo"], &["key"], &["removed"];
    Gate, "gate", "gate", "Check whether a go-ahead covers this commit's tree and no blocking review is pending.",
        &["repo","commit"], &[], &["allowed","tree"];
}

fn field(name: &str) -> Value {
    match name {
        "mode" => json!({"enum":["blocking","non_blocking"]}),
        "compare" => json!({"enum":["direct","merge_base"]}),
        "base" => json!({"type":["string","null"]}),
        "status" => json!({"enum":["pending","responded","withdrawn","closed"]}),
        "until" => json!({"enum":["any","actionable","response"]}),
        "state" => json!({"enum":["addressed","declined"]}),
        "review_id" | "follows" => json!({"type":"string","pattern":"^rv_[0-9a-f]+$"}),
        "thread_id" => json!({"type":"string","pattern":"^th_[0-9]+$"}),
        "claim" | "open_threads" => json!({"type":"boolean"}),
        "revision" => json!({"type":"integer","minimum":1}),
        "reviews" | "addresses" => {
            json!({"type":"array","items":field(if name=="reviews" {"review_id"}else{"thread_id"})})
        }
        "options" => {
            json!({"oneOf":[{"type":"string"},{"type":"array","items":{"type":"object","additionalProperties":false,"required":["id","label"],"properties":{
            "id":{"type":"string"},"label":{"type":"string"},"detail":{"type":"string"},"go_ahead":{"type":"boolean"}}}}]})
        }
        "items" => {
            let range = json!({"type":"array","items":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"integer","minimum":1}}});
            json!({"type":"array","items":{"type":"object","additionalProperties":false,"required":["path","priority"],"properties":{
                "id":{"type":"string","pattern":"^[A-Za-z0-9_-]*$"},"path":{"type":"string"},"note":{"type":"string"},
                "priority":{"enum":RUBRIC.iter().map(|e|e.0).collect::<Vec<_>>()},
                "lines":range,"base_lines":range,"symbol":{"type":"string"},"missing":{"type":"boolean"}
            }}})
        }
        _ => json!({"type":"string"}),
    }
}

impl Operation {
    pub fn fields(&self) -> impl Iterator<Item = &'static str> {
        self.required
            .iter()
            .chain(self.optional)
            .copied()
            .chain(["caller"])
    }

    pub fn input(&self) -> Value {
        let mut schema = json!({"type":"object","additionalProperties":false,"required":self.required,"properties":{}});
        for key in self.fields() {
            schema["properties"][key] = field(key);
        }
        schema["properties"]["caller"]["description"] =
            json!("Caller session name when RVW_SESSION or --session is unavailable.");
        match self.action {
            Action::Wait => {
                schema["oneOf"] =
                    json!([{"required":["reviews"]},{"required":["session"]},{"required":["repo"]}])
            }
            Action::Add => {
                schema["oneOf"] = json!([{"required":["review_id","revision"],"not":{"required":["repo"]}},{"required":["repo"],"not":{"anyOf":[{"required":["review_id"]},{"required":["revision"]}]}}])
            }
            _ => {}
        }
        schema
    }

    pub fn output(&self) -> Value {
        let mut schema = json!({"type":"object","required":self.result,"properties":{}});
        for key in self.result {
            let ty = match (*key, self.action) {
                ("base" | "stats", _) => json!(["object", "null"]),
                ("cursor", _) => json!(["string", "null"]),
                ("revision", Action::Status) | ("reviews", Action::Wait) => json!("object"),
                ("revision" | "suggested_note_words", _) => json!("integer"),
                ("removed", Action::RemoveList)
                | ("allowed" | "withdrawn" | "pin_pending" | "more" | "timed_out", _) => {
                    json!("boolean")
                }
                (
                    "reviews" | "options" | "items" | "warnings" | "carried" | "threads" | "events"
                    | "removed",
                    _,
                ) => json!("array"),
                ("head" | "review" | "thread" | "rubric" | "policy" | "option_sets", _) => {
                    json!("object")
                }
                _ => json!("string"),
            };
            schema["properties"][key] = json!({"type":ty});
        }
        schema
    }

    pub fn tool(&self) -> Value {
        json!({"name":self.name,"description":self.description,"inputSchema":self.input(),"outputSchema":self.output(),"_meta":{"rvw/errors":ERRORS}})
    }
}
