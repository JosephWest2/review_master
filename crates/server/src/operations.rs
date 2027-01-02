//! One public contract for the HTTP dispatcher, CLI parser and stdio discovery.
use serde_json::{Value, json};

/// A repeated field could silently select a different review, file or answer.
/// Read the original JSON types before checking an operation or its request id.
/// The installer needs serde_json's raw_value feature. Its Value deserializer
/// can interpret a specially named object field as embedded JSON. Build maps
/// directly so every object stays an object, including inside an array.
pub struct RequestJson {
    pub value: Value,
    /// The first field found twice in one object.
    pub repeated: Option<String>,
}

pub fn duplicate(field: &str) -> String {
    format!("Duplicate field {} in request", rvw_core::quoted(field))
}

impl RequestJson {
    pub fn unique(input: &[u8]) -> serde_json::Result<Value> {
        let request: Self = serde_json::from_slice(input)?;
        match request.repeated {
            Some(field) => Err(serde::de::Error::custom(duplicate(&field))),
            None => Ok(request.value),
        }
    }

    fn new(value: Value) -> Self {
        Self {
            value,
            repeated: None,
        }
    }
}

impl<'de> serde::Deserialize<'de> for RequestJson {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        use serde::de::{MapAccess, SeqAccess, Visitor};
        struct Json;
        impl<'de> Visitor<'de> for Json {
            type Value = RequestJson;

            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a JSON value")
            }
            fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<RequestJson, M::Error> {
                let mut fields = serde_json::Map::new();
                let mut repeated = None;
                while let Some((key, entry)) = map.next_entry::<String, RequestJson>()? {
                    repeated = repeated.or(entry.repeated);
                    if fields.contains_key(&key) {
                        repeated.get_or_insert_with(|| key.clone());
                    }
                    fields.insert(key, entry.value);
                }
                Ok(RequestJson {
                    value: Value::Object(fields),
                    repeated,
                })
            }
            fn visit_seq<S: SeqAccess<'de>>(self, mut seq: S) -> Result<RequestJson, S::Error> {
                let mut items = vec![];
                let mut repeated = None;
                while let Some(entry) = seq.next_element::<RequestJson>()? {
                    repeated = repeated.or(entry.repeated);
                    items.push(entry.value);
                }
                Ok(RequestJson {
                    value: Value::Array(items),
                    repeated,
                })
            }
            fn visit_bool<E>(self, value: bool) -> Result<RequestJson, E> {
                Ok(RequestJson::new(value.into()))
            }
            fn visit_str<E>(self, value: &str) -> Result<RequestJson, E> {
                Ok(RequestJson::new(value.into()))
            }
            fn visit_unit<E>(self) -> Result<RequestJson, E> {
                Ok(RequestJson::new(Value::Null))
            }
            fn visit_i64<E>(self, value: i64) -> Result<RequestJson, E> {
                Ok(RequestJson::new(value.into()))
            }
            fn visit_u64<E>(self, value: u64) -> Result<RequestJson, E> {
                Ok(RequestJson::new(value.into()))
            }
            fn visit_f64<E>(self, value: f64) -> Result<RequestJson, E> {
                Ok(RequestJson::new(value.into()))
            }
        }
        d.deserialize_any(Json)
    }
}

pub const GUIDANCE: &str = "Wait for the reader's answer while the review is blocking. If the reader only wants to stay informed, amend the mode to non_blocking. This keeps the offered answers. Use labels that make each choice clear. An optional detail can explain what you will do next. Feedback can arrive earlier. When asked to listen for pushes, keep waiting with until=push on the review, or on the repository during exploration, including after timeouts and replies. Unanswered pushes are offered again when listening starts. The quote and original.source identify the code the reader saw, even if the checkout changed. Claim the thread and answer there so the reader sees one answer beside the code. With no question, explain the selection. Send fixes as revisions to keep the reader's threads and check-offs.";

/// The core of GUIDANCE and the rubric, which get_guidelines gives in full. It
/// goes out with INDEXING in every session, after the person's own instructions.
/// Some clients cut all of that at 2,048 characters.
pub const SESSION: &str = "Wait for the reader's answer while the review is blocking. If they only want to stay informed, amend the mode to non_blocking. Asked to listen for pushes, keep waiting with until=push, also after timeouts and replies. The quote and original.source are the code the reader saw, even if the checkout changed. Claim the thread and answer there. With no question, explain the selection. Send fixes as revisions to keep threads and check-offs. Notes and the summary are Markdown: say what the code did before, what changes and what could go wrong, at the length that takes, with the line ranges each note explains. More: get_guidelines (rvw guidelines).";

/// Opening a repository is when an agent can make its navigation exact.
pub const INDEXING: &str = "Opening a project says what state its index is in and what to do about it. rvw index build (build_index) fetches the indexer and runs the project's build scripts in the background.";

/// Goes with GUIDANCE and SESSION, so that whichever text an agent reads says it.
pub const EXPLAINING: &str = "To show key files or explain how code works, write a reading list: set_reading_list (rvw reading-list set).";

/// The answer to a call that still asks for a tour.
pub const TOUR: &str = "A tour is a reading list now. Write one with set_reading_list (rvw reading-list set), with a note for each place.";

pub fn rubric() -> Value {
    json!({"guidance":"Choose the places and reading order that help the reader understand the work. The reader has not seen the task or your discussion, and decides from what you write. Why the change is needed goes in `why`, from the request, the full commit messages or an issue. A reason that none of them states is a guess, so call it one wherever you write it. A note says what happened before, what happens now and what could go wrong, as in: \"An interrupted upload used to start again from zero, so a large file never finished on a weak connection. The client now asks how much the server has and continues there. If the file was edited in between, the two halves would not belong together, so it compares checksums first. A server without checksums still starts over.\" A hard place can take several paragraphs. Give each item the line ranges its note explains. Without a comparison, explain what the place does and why it matters. A folded note shows only its first line, so begin with the point. suggested_note_words is a typical length for a place that needs explaining, not a limit."})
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
    "exhausted",
    "invalid",
    "unauthorized",
    "forbidden",
    "missing",
    "conflict",
    "timeout",
    "internal",
    "transport",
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
    AttachIndex, "attach_index", "index attach", "Attach a prebuilt SCIP file to a Git snapshot for precise definitions, references and documentation. Supply the commit used to generate it and an absolute local file path.",
        &["repo","commit","file"], &["language"], &["commit","tree","documents","occurrences","tool","skipped","skipped_files"];
    DetachIndex, "detach_index", "index detach", "Detach the indexes of one language, one project or both from this snapshot. Without either, detach all.",
        &["repo","commit"], &["language","project"], &["commit","tree","removed"];
    BuildIndex, "build_index", "index build", "Build a precise index of a repository's working tree with the language's own analyzer and attach it, so definitions, uses and hover text are exact instead of the parser's best matches. Without language or project it finds the projects in the repository, below its root too, and builds them one after another, largest first, up to index.max_projects. left_out names the projects beyond that, and building again continues with them. A project inside another of its language normally comes with the outer index. When it does not, it is built next, within the same limit, and list_indexers with this repo shows under parser what still has no index. warnings on a build say what its index will lack, such as names from packages that are not installed, in time to install them first. A project in an example, test or vendored directory is built when project names it. Each indexer is fetched on first use. The build runs in the background and runs the project's build scripts and macros; list_indexers shows its progress. Time and sampled memory limits cover the indexer and the processes it starts. One that starts a session of its own can continue, except in a Java or C# build. If it needs something Review Master does not provide, such as the language's toolchain, the result says what and what would supply it.",
        &["repo"], &["language","project","environment"], &["build","builds","left_out"];
    ListIndexers, "list_indexers", "index list", "List the indexers Review Master can fetch, whether each is installed, and the indexes attached to each current working tree. A running, failed or cancelled attempt is listed separately. misplaced on an index lists files with a name that is not where the indexer put it, each with its first line. The parser answers for those names. partly_covered on an index names the projects inside it that it leaves many files of to the parser, with how many it holds. Building such a project by name can answer for more. unanswered on an index counts the project's files that no index answers for, and its warnings say where they are. parser names the projects without a current index in repo, or without repo only in repositories that have a saved index. Its state is that of the last attempt on this code, or stale or not_built, projects_inside counts the projects below it that its index normally holds too, and missing and warnings say what a build needs and what its index would lack. It goes by the language and project an index is attached for, so an index attached as prebuilt can already answer for files of a project named there. Set wait to hold until a running build finishes.",
        &[], &["repo","wait","environment"], &["indexers","builds","parser"];
    CancelBuild, "cancel_index_build", "index cancel", "Stop the indexer for a repository and the processes it started. One that started a session of its own can continue, except in a Java or C# build. The parser's answers stay.",
        &["repo"], &[], &["build"];
    InstallIndexer, "install_indexer", "index install", "Fetch a language's indexer at its pinned version, checked against its pinned checksum, into Review Master's own data directory. build_index does this itself when needed.",
        &["language"], &["environment"], &["indexer"];
    RemoveIndexer, "remove_indexer", "index remove", "Delete a fetched indexer. Indexes already attached stay.",
        &["language"], &[], &["language","removed"];
    Find, "find_settings", "config search", "Find settings. A query of words, a group or a shortcut such as ctrl+p gives each match's key, label and value. Name settings in keys for all about them, such as accepted values. With no input, the groups and how many settings each has.",
        &[], &["query","keys","repo","modified"], &[];
    Change, "change_settings", "config set", "Apply a batch of settings together. Omit value to unset a key.",
        &["changes"], &["repo"], &["id","changes"];
    GetSetting, "get_setting", "config get", "Show all about a setting, such as its source and accepted values.", &["setting"], &["repo"], &["settings"];
    Unset, "unset_setting", "config unset", "Remove a setting from this layer.", &["setting"], &["repo"], &["id","changes"];
    SettingsList, "list_settings", "config list", "Count the settings in each group, or list the modified ones.", &[], &["repo","modified"], &[];
    Schema, "settings_schema", "config schema", "Print the settings registry.", &[], &[], &["settings"];
    Log, "settings_log", "config log", "Read settings changes and their authors.", &[], &[], &["events"];
    Undo, "undo_settings", "config undo", "Undo a settings change by id or undo the latest.", &[], &["id"], &["id","changes"];
    Guidance, "show_guidance", "guidance show", "Show the instructions, tool descriptions and guidelines an agent receives.", &[], &["repo"], &["instructions","tools","guidelines"];
    Guidelines, "get_guidelines", "guidelines", "Read the repository's rubric, review policy and default answers.",
        &["repo"], &[], &["rubric","suggested_note_words","policy","option_sets","guidance"];
    Submit, "submit_review", "submit", "Ask for a reading of a snapshot or comparison. Offer answers that explain what happens next.",
        &["repo","head"], &["base","compare","mode","title","why","summary","agent","session","follows","items","options","key"], RECEIPT;
    Amend, "amend_review", "amend", "Change whether the agent waits on the latest pending revision, or edit its title, reasons, summary or reading list. A whole submission works as input too: its code, author and answers stay as they are, and a value that differs from the review's is refused.",
        &["review_id","revision"], &["mode","title","why","notes_why","summary","items","repo","head","base","compare","agent","session","follows","options","key"], RECEIPT;
    Revise, "submit_revision", "revise", "Send fixes on a new head while keeping threads and applicable check-offs.",
        &["review_id","head"], &["base","compare","why","notes","items","options","addresses","repo","key"], RECEIPT;
    Status, "get_review", "status", "Read a saved revision's list, choices, rules, answer and thread locations. An item with several ranges has progress: what the reader has ticked. Omit revision for the latest.",
        &["review_id"], &["revision","repo"], &["review","revision","threads","thread_state","pin_pending","url"];
    Wait, "wait_for_feedback", "wait", "Watch reviews or their submitting session for review feedback, or repo for standalone exploration. Use until=push for code the reader sends, including unanswered pushes when listening starts. Repeat with the returned cursor after events or timeouts. Keep a separate cursor per filter. A response whose option is null means that the reader finished without choosing: it approves nothing, and what they wrote says what they want. An answer from the repository is in repository.option instead.",
        &[], &["reviews","session","repo","until","cursor"], &["events","reviews","removed","cursor","more","timed_out"];
    StartThread, "start_thread", "thread start", "Publish one comment as your session. Give review_id and revision, or exploration_id and an anchor. For a viewer note use annotate.",
        &["body"], &["review_id","revision","exploration_id","anchor","repo","key"], &["thread_id"];
    Reply, "reply_to_thread", "reply", "Claim an open thread or release your claim. A push needs a claim before or with the reply. Reply or mark it addressed or declined. Resolve or reopen it at the reader's request.",
        &["thread_id"], &["claim","release","body","state","repo","key"], &["thread"];
    EditHeld, "edit_held_comment", "thread edit", "Change or discard a comment that the reader holds, for the reader. Give the text it has now, and body or discard. No command lists held comments, and a published one stays as it is: a reply corrects it.",
        &["review_id","comment"], &["thread_id","body","discard","repo"], &["discarded"];
    Withdraw, "withdraw_review", "withdraw", "Take back abandoned work. Its history remains available.",
        &["review_id"], &["repo","key"], &["withdrawn"];
    Decide, "record_review_decision", "decide", "Record the reader's response on the latest revision, close the review at their request, or do both. If the reader finished without choosing one, give what they said as note, without option. close with neither records no response. Closing ends the discussion and prevents further revisions.",
        &["review_id","revision"], &["option","note","close","repo","key"], &["review"];
    List, "list_reviews", "list", "Find reviews and available discussions in repo. Use all_repositories instead for summaries across projects.",
        &[], &["repo","all_repositories","open_threads","status"], &["reviews","threads"];
    Add, "add_items", "add-items", "Add entries to a review's reading list, or to one of a repository's. Give either review_id and revision together, or repo. A repository's list then opens in the person's window at the first new entry.",
        &["items"], &["review_id","revision","repo","list_id","quiet","key"], &["items"];
    SetList, "set_reading_list", "reading-list set", "Show and explain code in reading order: the key files of a project, a module, how something works. Each entry is a place with a note that explains it. The list opens in the person's window at its first entry and stays, with what they have read. Another title begins another list, and what the person added stays. For a change to be read or reviewed use submit_review (rvw submit), which has its own list.",
        &["repo","title","items"], &["list_id","quiet","key"], &["list_id","repo","title","items"];
    GetList, "get_reading_list", "reading-list get", "Read a repository's reading list. lists names the others. An item with several ranges has progress: what the reader has ticked.",
        &["repo"], &["list_id"], &["list_id","repo","title","items"];
    RemoveList, "remove_reading_list", "reading-list remove", "Take away a repository list no longer needed. One with entries of the person stays.",
        &["repo"], &["list_id","key"], &["removed"];
    Context, "get_context", "context", "Describe the last window for repo or review_id, including navigation precision, its snapshot, filters, visible lines, selection and pointer target. not_shown is the last show of your session, if it did not reach the screen.",
        &[], &["repo","review_id","view"], &["view","repo","snapshot","at","compare","files"];
    Show, "show", "show", "Open a repo by path and report navigation precision. Point at something now: one place, or the few that answer a question. Set a comparison or filter files. Give repo or review_id, optionally a specific view. To show the key files or explain how code works, use set_reading_list (rvw reading-list set). This starts the desktop app if it does not run. After an error the person does not see the page, so tell them what it says.",
        &[], &["repo","review_id","view","agent","title","locations","at","compare","files"], &["view","locations"];
    Annotate, "annotate", "annotate", "Replace a named set of quoted notes or clear it. Give repo or review_id and optionally a view.",
        &["set"], &["repo","review_id","view","agent","notes","clear"], &["view","set","notes"];
    Gate, "gate", "gate", "Check that this exact tree has the requested answer on the specified latest review revision and no pending blocking review.",
        &["repo","commit","review_id","revision","option"], &[], &["allowed","tree"];
}

fn field(name: &str) -> Value {
    match name {
        "repo" => {
            json!({"type":"string","description":"Absolute path inside the working tree or exploration directory."})
        }
        "changes" => {
            json!({"type":"array","minItems":1,"items":{"type":"object","required":["key"],"additionalProperties":false,"properties":{"key":{"type":"string"},"value":{},"if_revision":{"type":"integer","description":"Only change this global setting if its revision still matches."}}}})
        }
        "keys" => json!({"type":"array","items":{"type":"string"}}),
        "language" => {
            json!({"enum":crate::indexing::RECIPES.iter().map(|r| r.language).chain(["javascript"]).collect::<Vec<_>>(),"description":"Indexer language. A build defaults to all."})
        }
        "project" => {
            json!({"type":"string","description":"Project directory relative to the repository, or . for its root."})
        }
        "cursor" => {
            json!({"type":["string","null"],"description":"The cursor your last wait returned, for the same filter. Omitted or null, as before the first event, starts from the beginning."})
        }
        "wait" => {
            json!({"type":["boolean","integer"],"minimum":0,"description":"Hold until no build is running, for this many seconds, or 60 when true. 60 is the most."})
        }
        "list_id" => {
            json!({"type":"string","pattern":"^rl_[0-9]+$","description":"From set_reading_list. Omit for your last list, or to read or add, the newest if you have none."})
        }
        "quiet" => {
            json!({"type":"boolean","description":"Save the repository's list without putting it on screen."})
        }
        "environment" => {
            json!({"type":"object","additionalProperties":{"type":"string"},"description":"Variables from your shell for the indexer, such as PATH, RUSTUP_HOME, CARGO_HOME and JAVA_HOME. The rvw command and MCP server send these themselves."})
        }
        "id" => json!({"type":"integer","minimum":1}),
        "modified" => json!({"type":"boolean"}),
        "mode" => {
            json!({"enum":["blocking","non_blocking"],"description":"blocking: the reader will answer, and you wait for that before you go on. Right when someone asks for a review or says they will review it. non_blocking: you go on, and no answer is needed."})
        }
        "compare" => {
            json!({"enum":["direct","merge_base"],"description":"merge_base (default): compare head against the commit where it left base, so later commits on base do not show. direct: against base itself."})
        }
        "head" => {
            json!({"type":"string","description":"Commit, branch or tag to read, or WORKTREE for the working tree as it is now, uncommitted changes included."})
        }
        "base" => {
            json!({"type":["string","null"],"description":"Commit, branch or tag to compare head against. Omit for a reading of head alone, with no comparison."})
        }
        "key" => {
            json!({"type":"string","description":"Retry key. Repeating the call with the same key and input returns the first result instead of acting again, even if a branch it names has moved since; the same key with other input is refused. Keys belong to one session and one tool."})
        }
        "status" => json!({"enum":["pending","responded","withdrawn","closed"]}),
        "until" => {
            json!({"enum":["any","actionable","response","push"],"description":"What ends the wait. actionable (default): events the caller may need to act on, leaving out the caller's own actions and what they caused. push: only unanswered pushed selections, plus review closure or withdrawal when watching reviews. response: when watching reviews, only an answer, or a review that was closed, withdrawn or removed; nothing with repo. any: every event."})
        }
        "state" => json!({"enum":["addressed","declined","resolved","open"]}),
        "release" => {
            json!({"type":"boolean","description":"Release your session's claim and leave the thread open. Can include a reply without a state change."})
        }
        "review_id" | "follows" => json!({"type":"string","pattern":"^rv_[0-9a-f]+$"}),
        "exploration_id" => {
            json!({"type":"string","pattern":"^[0-9a-f]{64}$","description":"Saved standalone snapshot, from rvw context or get_context."})
        }
        "anchor" => {
            let pair = json!({"type":"array","minItems":2,"maxItems":2,"items":{"type":"integer","minimum":1}});
            let point = json!({"type":"object","additionalProperties":false,"required":["line","column"],
                "properties":{"line":{"type":"integer","minimum":1},"column":{"type":"integer","minimum":1}}});
            let side = json!({"enum":["head","base"]});
            json!({
                "type":"object","required":["path"],"additionalProperties":false,
                "description":"Omit for a whole review. Give a path for a file, with optional side (default head), one-based inclusive lines and Unicode scalar columns. Or give path and the selection from get_context.",
                "properties":{
                    "path":{"type":"string"},"side":side,"lines":pair,"columns":pair,
                    "selection":{"type":"object","additionalProperties":false,"required":["side","start","end","whole"],
                        "properties":{"side":side,"start":point,"end":point,"whole":{"type":"boolean"}}}
                }
            })
        }
        "thread_id" => json!({"type":"string","pattern":"^th_[0-9]+$"}),
        "claim" | "open_threads" => json!({"type":"boolean"}),
        "all_repositories" => {
            json!({"type":"boolean","description":"Set true instead of repo to list summaries across all repositories, without answers or discussion text."})
        }
        "revision" => json!({"type":"integer","minimum":1}),
        "why" => {
            json!({"type":"string","description":"Why the change is needed: what goes wrong today, for whom, and how one would notice. Take it from the request, the full commit messages or an issue. If they don't say, write that the reason isn't stated, and mark anything you infer from the code or tests as a guess. Leave this out only when the title already gives the reason or none is needed, as for a rename. The reader sees it first. Markdown."})
        }
        "summary" => {
            json!({"type":"string","description":"What changes overall, and what else to know before reading the code. The reason goes in why. Markdown."})
        }
        "notes" | "body" => json!({"type":"string","description":"Markdown."}),
        "comment" => json!({"type":"string","description":"The whole text as it is held."}),
        "discard" => {
            json!({"type":"boolean","description":"Remove it. A thread with no other comment goes too."})
        }
        "option" => {
            json!({"type":"string","description":"ID of an answer offered on this revision."})
        }
        "note" => {
            json!({"type":"string","description":"What the reader wrote for the whole review."})
        }
        "close" => {
            json!({"type":"boolean","description":"End the review, preserving any delivered answer."})
        }
        "reviews" | "addresses" => {
            json!({"type":"array","items":field(if name=="reviews" {"review_id"}else{"thread_id"})})
        }
        "options" => {
            json!({"oneOf":[{"type":"string"},{"type":"array","items":{"type":"object","additionalProperties":false,"required":["id","label"],"properties":{
            "id":{"type":"string"},"label":{"type":"string"},"detail":{"type":"string"}}}}]})
        }
        "items" => {
            let range = |description: &str| json!({"type":"array","items":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"integer","minimum":1}},"description":description});
            json!({"type":"array","description":"Items in reading order. Consecutive items with the same section title appear together.","items":{"type":"object","additionalProperties":false,"required":["path"],"properties":{
                "path":{"type":"string","description":"File, relative to the repository root."},
                "note":{"type":"string","description":"For a reader who has not seen the task or your discussion and decides from this note. For a change: what happened before, what happens now and what could go wrong. Markdown, including tables, code fences and mermaid diagrams. HTML and images are dropped, so put code such as Vec<T> in backticks."},
                "lines":range("Ranges to read in head, such as [[12,30],[44,52]]. One-based and inclusive. Omit for the whole file."),
                "base_lines":range("Ranges to read in base, for removed code."),
                "section":{"type":"string","pattern":"\\S","description":"Optional section title. Omit for an ungrouped item."},
                "id":{"type":"string","pattern":"^[A-Za-z0-9_-]*$","description":"Your name for the item. To keep the reader's tick, repeat it in a later list with the same path and lines. A change there can clear the tick."},
                "missing":{"type":"boolean","description":"In what you read back: its lines are not there any more, and the ranges have their old numbers."},
                "gone":{"type":"array","items":{"type":"integer","minimum":0},"description":"In what you read back: the ranges, counted from 0 through lines and then base_lines, whose lines are not there any more. They have their old numbers."}
            }}})
        }
        _ => json!({"type":"string"}),
    }
}

impl Operation {
    /// Commands that name a review or thread take its repository as a check,
    /// so that --repo works on all of them. For the gate it is the subject.
    pub fn checks_repo(&self) -> bool {
        self.action != Action::Gate
            && self.optional.contains(&"repo")
            && self
                .fields()
                .any(|f| matches!(f, "review_id" | "reviews" | "thread_id"))
    }

    pub fn viewer(&self) -> bool {
        matches!(
            self.action,
            Action::Context | Action::Show | Action::Annotate
        )
    }

    pub fn mcp(&self) -> bool {
        !matches!(
            self.action,
            Action::Gate
                | Action::EditHeld
                | Action::GetSetting
                | Action::Unset
                | Action::SettingsList
                | Action::Schema
                | Action::Log
                | Action::Undo
                | Action::Guidance
        )
    }
    /// Whether a call that succeeded may have changed something.
    pub fn changes(&self) -> bool {
        !matches!(
            self.action,
            Action::ListIndexers
                | Action::Find
                | Action::GetSetting
                | Action::SettingsList
                | Action::Schema
                | Action::Log
                | Action::Guidance
                | Action::Guidelines
                | Action::Status
                | Action::Wait
                | Action::List
                | Action::GetList
                | Action::Context
                | Action::Gate
        )
    }
    pub fn settings(&self) -> bool {
        self.command.starts_with("config ") || self.action == Action::Guidance
    }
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
        if self.checks_repo() {
            let subject = if self.required.contains(&"thread_id") {
                "thread"
            } else {
                "review"
            };
            schema["properties"]["repo"]["description"] = json!(if self
                .required
                .iter()
                .any(|f| matches!(*f, "review_id" | "thread_id"))
            {
                format!("Absolute path of the repository the {subject} belongs to, as a check.")
            } else {
                format!("Absolute path. With a {subject}, the repository it belongs to.")
            });
        }
        if self.action == Action::Amend {
            // The tool's description says what a submission's own fields do here.
            for name in ["head", "base", "compare", "options"] {
                schema["properties"][name]
                    .as_object_mut()
                    .unwrap()
                    .remove("description");
            }
            schema["properties"]["why"]["description"] = json!(
                "Why the whole change is needed, as on submit_review. The reason for this revision alone is notes_why. Markdown."
            );
            schema["properties"]["notes_why"]["description"] =
                json!("Why this revision was needed, given as why on submit_revision. Markdown.");
        }
        if self.action == Action::Revise {
            schema["properties"]["why"]["description"] = json!(
                "Why this revision is needed, such as the comment or failure it answers. The reader sees it under this revision, after the reason for the whole change, which amend_review can edit. Markdown."
            );
            schema["properties"]["base"]["description"] = json!(
                "Commit, branch or tag to compare head against. Omit to keep the previous revision's base; null removes the comparison."
            );
            schema["properties"]["compare"]["description"] = json!(
                "merge_base: compare head against the commit where it left base, so later commits on base do not show. direct: against base itself. Omit to keep the previous revision's."
            );
        }
        if matches!(self.action, Action::AttachIndex | Action::DetachIndex) {
            let language = &mut schema["properties"]["language"];
            language["enum"]
                .as_array_mut()
                .unwrap()
                .push(json!(crate::indexing::PREBUILT));
            language["description"] = json!(if self.action == Action::AttachIndex {
                "Omit to infer it from the producer. prebuilt is the slot for a producer that is not known."
            } else {
                "Omit for all. prebuilt is the slot of files from a producer that is not known."
            });
        }
        if self.action == Action::SetList {
            schema["properties"]["list_id"]["description"] = json!(
                "The list to write again. Omit for a new one, or for your own of the same title."
            );
        }
        if self.action == Action::Wait {
            schema["properties"]["session"]["description"] = json!(
                "Watch the reviews this session submitted. It names that session, not the caller."
            );
        }
        if self.viewer() {
            if self.action == Action::Show {
                schema["properties"]["at"] =
                    json!({"type":"string","description":"Branch, tag, commit or working-tree."});
                schema["properties"]["compare"] = json!({"type":["string","integer"],"description":"As at, or none, review base or earlier revision number."});
                let paths = json!({"type":["string","array","null"],"items":{"type":"string"},"description":"A regular expression, or a list of file patterns such as [\"*.yaml\", \"docs/\"]."});
                schema["properties"]["files"] = json!({"type":["object","null"],"description":"Omit to keep, null to clear, including individual filters.","additionalProperties":false,"properties":{
                    "include":paths,"exclude":paths,"contains":{"type":["string","null"]},"lacks":{"type":["string","null"]},"changed":{"type":["boolean","null"]}
                }});
            }
            if self.action == Action::Annotate {
                schema["properties"]["clear"] = json!({"type":"boolean"});
            }
            if self.action != Action::Context {
                let mut item = json!({"type":"object","additionalProperties":false,"required":["path","lines"],"properties":{
                    "path":{"type":"string"},"side":{"enum":["head","base"]},
                    "lines":{"type":"array","items":{"type":"integer","minimum":1},"minItems":2,"maxItems":2},
                    "quote":{"type":"string","description":"Unique text starting on the first line. It finds a place whose lines moved, and a note needs it. Without it a location opens by its lines."}
                }});
                let name = if self.action == Action::Show {
                    item["properties"]["reason"] = field("reason");
                    "locations"
                } else {
                    item["required"].as_array_mut().unwrap().push(json!("body"));
                    item["properties"]["body"] = field("body");
                    "notes"
                };
                schema["properties"][name] =
                    json!({"type":"array","items":item,"minItems":1,"maxItems":256});
            }
        }
        schema["properties"]["caller"]["description"] =
            json!("Session name for work that spans calls.");
        schema
    }

    /// Result fields that a reply can leave out.
    fn sometimes(&self) -> &'static [&'static str] {
        match self.action {
            Action::AttachIndex => &["language", "project"],
            Action::BuildIndex => &["note"],
            Action::Find | Action::SettingsList => {
                &["settings", "groups", "rejected", "warnings", "file_error"]
            }
            Action::GetSetting | Action::Schema | Action::Log => &["warnings", "file_error"],
            Action::Change | Action::Unset | Action::Undo => {
                &["restart", "message", "undo_of", "warnings"]
            }
            Action::Guidelines => &["descriptions", "repository", "warnings"],
            Action::Submit => &["repository", "standing_instructions"],
            Action::Amend => &["repository", "why", "notes_why"],
            Action::Revise => &["repository"],
            Action::Wait => &["retry_after_ms"],
            Action::Gate => &["reason"],
            Action::GetList => &["lists"],
            Action::Add => &[
                "list_id",
                "title",
                "view",
                "opening",
                "offered",
                "not_shown",
                "next",
                "standing_instructions",
            ],
            Action::SetList => &[
                "view",
                "opening",
                "offered",
                "not_shown",
                "next",
                "standing_instructions",
            ],
            Action::Context | Action::Show | Action::Annotate => &[
                "repo",
                "opening",
                "offered",
                "snapshot",
                "at",
                "compare",
                "head_commit",
                "base_commit",
                "files",
                "file",
                "note",
                "entry",
                "visible",
                "selection",
                "target",
                "not_shown",
                "standing_instructions",
            ],
            _ => &[],
        }
    }

    pub fn output(&self) -> Value {
        let mut schema = json!({"type":"object","required":self.result,"properties":{}});
        for key in self.result.iter().chain(self.sometimes()) {
            let ty = match (*key, self.action) {
                ("locations" | "notes", _) => json!("array"),
                ("files" | "snapshot", _) => json!("object"),
                ("compare", _) => json!(["string", "integer"]),
                ("file" | "head_commit" | "base_commit", _) => json!(["string", "null"]),
                ("note", _) if self.viewer() => json!(["string", "null"]),
                ("entry" | "visible" | "selection" | "target", _) => json!(["object", "null"]),
                ("not_shown", _) if self.viewer() => json!("object"),
                ("undo_of", _) => json!(["integer", "null"]),
                ("id" | "documents" | "occurrences" | "skipped" | "retry_after_ms", _) => {
                    json!("integer")
                }
                ("groups" | "descriptions" | "repository", _) => json!("object"),
                ("rejected", _) => json!("array"),
                ("settings" | "changes", _) => json!("array"),
                ("tools" | "guidelines" | "build" | "indexer", _) => json!("object"),
                ("indexers" | "builds" | "parser" | "left_out", _) => json!("array"),
                ("base" | "stats", _) => json!(["object", "null"]),
                ("cursor", _) => json!(["string", "null"]),
                ("revision", Action::Status) | ("reviews", Action::Wait) => json!("object"),
                ("revision" | "suggested_note_words", _) => json!("integer"),
                ("removed", Action::RemoveList | Action::DetachIndex | Action::RemoveIndexer)
                | (
                    "allowed" | "withdrawn" | "pin_pending" | "more" | "timed_out" | "restart"
                    | "opening" | "offered" | "discarded",
                    _,
                ) => json!("boolean"),
                (
                    "reviews" | "options" | "items" | "warnings" | "carried" | "threads" | "events"
                    | "lists" | "removed",
                    _,
                ) => json!("array"),
                ("head" | "review" | "thread" | "rubric" | "policy" | "option_sets", _) => {
                    json!("object")
                }
                _ => json!("string"),
            };
            schema["properties"][key] = json!({"type":ty});
        }
        if self.viewer() {
            schema["properties"]["navigation"] = json!({"type":"array","items":{"type":"object"}});
        }
        if self.sometimes().contains(&"offered") {
            schema["properties"]["offered"]["description"] = json!(
                "The person is typing in the window, or has a review open and this is a repository's reading list, so this is not on screen yet. A notice there offers it. With opening, the view ends if the notice goes and nobody opened it. Otherwise get_context says in not_shown whether it still waits."
            );
        }
        if self.viewer() {
            schema["properties"]["entry"]["description"] = json!(
                "The reading list's entry that is open, with its note in note. sides are those that show the version its lines are from."
            );
        }
        if matches!(self.action, Action::SetList | Action::Add) {
            schema["properties"]["not_shown"]["description"] =
                json!("The list is saved, and this is why it is not on screen.");
        }
        if self.action == Action::AttachIndex {
            schema["properties"]["skipped_files"] =
                json!({"type":"array","items":{"type":"string"}});
        }
        if matches!(self.action, Action::Find | Action::SettingsList) {
            for (name, text) in [
                (
                    "settings",
                    "value_start replaces a long value, withheld says why a value is left out, and layer is left out for a default. Name a setting in keys for the rest.",
                ),
                (
                    "groups",
                    "With no input: settings per group. A group's name as a query finds these and any others that mention it.",
                ),
            ] {
                schema["properties"][name]["description"] = json!(text);
            }
        }
        if self.result == RECEIPT || self.action == Action::Status {
            schema["properties"]["next"] =
                json!({"type":"string","description":"What is still expected of you."});
        }
        if self.result == RECEIPT {
            schema["properties"]["session"] = json!({"type":"string","description":"The name to go on under: the one this call gave. When it gave none, the name the review was submitted under, so that its agent can go on after reconnecting."});
        }
        let properties = if self.action == Action::Status {
            schema["properties"]["review"] = json!({
                "type":"object","description":"Current summary, including progress and the latest revision's response.",
                "required":["latest_revision"],"properties":{"latest_revision":field("revision")}
            });
            schema["properties"]["thread_state"]["const"] = json!("current");
            schema["properties"]["threads"]["description"] = json!(
                "Locations on the inspected revision, with current states, claims and published comments."
            );
            schema["properties"]["revision"] = json!({
                "type":"object","description":"The inspected revision and its delivered response, if any.",
                "required":["revision","title","why","summary","notes_why","notes","items","options","rules","warnings","response"],
                "properties":{
                    "revision":field("revision"),"title":field("title"),"summary":field("summary"),"notes":field("notes"),
                    "why":{"type":"string","description":"Why the change is needed. Markdown."},
                    "notes_why":{"type":"string","description":"Why this revision was needed. Markdown."},
                    "options":{"type":"array","description":"Repository choices appear in repository.options."},
                    "repository":{"type":"object"},"rules":{"type":["object","null"]},
                    "warnings":{"type":"array"},"response":{"type":["object","null"]}
                }
            });
            &mut schema["properties"]["revision"]["properties"]
        } else {
            &mut schema["properties"]
        };
        if self.result.contains(&"items") || self.action == Action::Status {
            properties["items"] = json!({"type":"array","items":{"type":"object",
                "required":["id","path","note"],"properties":{
                    "id":{"type":"string"},"path":{"type":"string"},"note":{"type":"string"},
                    "section":{"type":"string"}
                }
            }});
        }
        if matches!(self.action, Action::Status | Action::GetList) {
            properties["items"]["items"]["properties"]["progress"] = json!({
                "type":"object","required":["read","ranges"],
                "description":"What the reader has ticked in an item with several ranges. Read only.",
                "properties":{
                    "read":{"type":"boolean","description":"The whole item is checked off."},
                    "ranges":{"type":"array","items":{"type":"object","required":["side","index","lines","read"],"properties":{
                        "side":{"enum":["head","base"]},
                        "index":{"type":"integer","description":"Position in the item's lines (head) or base_lines (base), from 0."},
                        "lines":{"type":"array"},"read":{"type":"boolean"}
                    }}}
                }
            });
        }
        if self.result == RECEIPT || self.action == Action::Status {
            properties["policy_notice"] = json!({"type":["object","null"],"properties":{
                "paths":{"type":"array","items":{"type":"string"}}
            }});
        }
        schema
    }

    /// Where a result breaks the declared format, or has a field that the
    /// format leaves out. Clients that validate structured results reject the
    /// whole reply, and an agent learns the fields from the schema, so debug
    /// builds check every result they return.
    pub fn mismatch(&self, result: &Value) -> Option<String> {
        let schema = self.output();
        let declared = &schema["properties"];
        let fields = result.as_object().into_iter().flatten();
        let extra: Vec<_> = fields
            .map(|(key, _)| key.as_str())
            .filter(|key| declared.get(key).is_none())
            .collect();
        if !extra.is_empty() {
            return Some(format!("{} is not declared", extra.join(", ")));
        }
        mismatch(&schema, result, "")
    }

    pub fn tool(&self) -> Value {
        json!({"name":self.name,"description":self.description,"inputSchema":self.input(),"outputSchema":self.output(),"_meta":{"rvw/errors":ERRORS}})
    }
}

// The subset of JSON Schema that output() uses.
fn mismatch(schema: &Value, value: &Value, at: &str) -> Option<String> {
    if let Some(types) = schema.get("type") {
        let fits = |t: &Value| match t.as_str() {
            Some("object") => value.is_object(),
            Some("array") => value.is_array(),
            Some("string") => value.is_string(),
            Some("integer") => value.is_i64() || value.is_u64(),
            Some("boolean") => value.is_boolean(),
            Some("null") => value.is_null(),
            _ => true,
        };
        let ok = match types {
            Value::Array(list) => list.iter().any(fits),
            t => fits(t),
        };
        if !ok {
            return Some(format!("{at:/<1} is {value}, declared {types}"));
        }
    }
    if let Some(expected) = schema.get("const").filter(|c| *c != value) {
        return Some(format!("{at:/<1} is {value}, declared {expected}"));
    }
    if let Some(object) = value.as_object() {
        for key in schema["required"].as_array().into_iter().flatten() {
            let key = key.as_str().unwrap_or_default();
            if !object.contains_key(key) {
                return Some(format!("{at}/{key} is missing"));
            }
        }
        for (key, inner) in schema["properties"].as_object().into_iter().flatten() {
            if let Some(found) = object.get(key) {
                let found = mismatch(inner, found, &format!("{at}/{key}"));
                if found.is_some() {
                    return found;
                }
            }
        }
    }
    if let (Some(items), Some(list)) = (schema.get("items"), value.as_array()) {
        return list
            .iter()
            .enumerate()
            .find_map(|(i, item)| mismatch(items, item, &format!("{at}/{i}")));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn description(action: Action, field: &str) -> String {
        let op = OPERATIONS.iter().find(|op| op.action == action).unwrap();
        op.tool()["inputSchema"]["properties"][field]["description"]
            .as_str()
            .unwrap_or_default()
            .to_owned()
    }

    /// Any test that calls an operation in a debug build fails on such a field.
    #[test]
    fn a_result_field_the_schema_lacks_is_a_mismatch() {
        let op = OPERATIONS.iter().find(|op| op.action == Action::RemoveList);
        let check = |result| op.unwrap().mismatch(&result);
        assert_eq!(check(json!({"removed":true})), None);
        assert_eq!(
            check(json!({"removed":true,"left":1})).unwrap(),
            "left is not declared"
        );
    }

    /// An agent learns these from the schema alone, so losing one is a wrong call.
    #[test]
    fn input_schemas_state_the_conventions_an_agent_needs() {
        let amend = OPERATIONS.iter().find(|op| op.action == Action::Amend);
        for op in OPERATIONS.iter().filter(|op| op.action == Action::Submit) {
            for field in op.fields() {
                assert!(amend.unwrap().fields().any(|f| f == field), "{field}");
            }
        }
        for action in [Action::Submit, Action::Revise] {
            assert!(description(action, "head").contains("WORKTREE"));
        }
        assert!(description(Action::Show, "at").contains("working-tree"));
        assert!(description(Action::Submit, "base").contains("Omit for a reading of head alone"));
        assert!(description(Action::Submit, "compare").contains("merge_base (default)"));
        assert!(description(Action::Revise, "compare").contains("Omit to keep"));
        assert!(description(Action::StartThread, "exploration_id").contains("rvw context"));
        let revise = description(Action::Revise, "base");
        assert!(revise.contains("Omit to keep the previous revision's base"));
        assert!(revise.contains("null removes"));
        assert!(description(Action::Submit, "head").contains("uncommitted changes included"));
        assert!(description(Action::Revise, "why").starts_with("Why this revision"));
        assert!(description(Action::Amend, "why").contains("whole change"));
        assert!(description(Action::Amend, "notes_why").contains("this revision"));
        let until = description(Action::Wait, "until");
        for meaning in [
            "actionable (default)",
            "leaving out the caller's own actions and what they caused",
            "push: only unanswered pushed selections",
            "response: when watching reviews, only an answer, or a review that was closed, withdrawn or removed; nothing with repo",
            "any: every event",
        ] {
            assert!(until.contains(meaning), "{meaning}");
        }
        let session = description(Action::Wait, "session");
        assert!(session.contains("reviews this session submitted"));
        assert!(session.contains("not the caller"));
        for op in OPERATIONS
            .iter()
            .filter(|op| op.fields().any(|f| f == "key"))
        {
            let key = description(op.action, "key");
            for meaning in [
                "same key and input returns the first result",
                "same key with other input is refused",
                "Keys belong to one session and one tool.",
            ] {
                assert!(key.contains(meaning), "{meaning}");
            }
        }
    }
}
