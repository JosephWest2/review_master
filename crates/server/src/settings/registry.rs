use super::*;
use rvw_core::{Mode, Options, Settings};
use rvw_git::{Budgets, Code};
use serde::Serialize;
use std::sync::LazyLock;

#[derive(Clone, Copy)]
pub(super) enum ObjectRule {
    Rubric,
    OptionSet,
    InlineDefaults,
    Release,
}

#[derive(Serialize, Clone)]
pub struct Declaration {
    pub key: String,
    #[serde(rename = "type")]
    pub(super) kind: &'static str,
    #[serde(skip)]
    pub(super) object_rule: Option<ObjectRule>,
    pub separate_reset: Option<&'static str>,
    pub label: String,
    pub group: String,
    pub section: String,
    pub control: Option<&'static str>,
    pub unit: &'static str,
    pub default: Value,
    pub(super) accepted: Value,
    pub description: String,
    pub aliases: String,
    pub scope: &'static str,
    pub repository_file: bool,
    pub secret: bool,
    pub restart: bool,
}
pub const PATHS: &str = "review.blocking_paths";
pub const BRANCH: &str = "repository.default_branch";
pub const SET: &str = "options.sets.";
pub const SECRET: &str = "assistant.api_key";
pub const EDITOR: &str = "editor.command";
pub const COMPARE: &str = "viewer.explore_compare";
// Its text is a file of its own beside config.toml.
pub const STYLESHEET: &str = "viewer.stylesheet";
pub const STYLESHEET_BYTES: usize = 256 << 10;
pub const ADDRESS: &str = "assistant.address";
// What the person tells every agent. It is passed on as their own words, so no
// repository may set it.
pub const STANDING: &str = "guidance.custom_instructions";
const STANDING_CHARS: usize = 1000;
pub const GUIDELINES: &str = "guidance.guidelines";
pub const RUBRIC: &str = "review.rubric";
// Settings an earlier build declared. Its `rvw config set` wrote them to the user
// file, so a saved one is skipped with a warning. A key never declared is refused.
pub const RETIRED: &[&str] = &[
    "shortcuts.peek",
    "viewer.diff_signs",
    "viewer.fold_unchanged",
    "viewer.peek_lines",
    "viewer.split.sync_scroll",
];
const BOTH: &str = "global or repository";

enum Placement<'a> {
    Auto,
    SeparateReset(&'static str),
    Hidden(&'a str),
    Named(&'a str),
    // A slash after the group starts a section: "Appearance / Added text".
    In(&'a str, &'a str),
}

// The group of a setting that names none. A new prefix gets its own.
fn place(prefix: &str) -> String {
    match prefix {
        "editor" | "viewer" => "Reading".into(),
        "notify" | "repository" => "Review".into(),
        "options" => "Review / Answers".into(),
        "browser" => "Server / Browser sessions".into(),
        "guidance" => "Agent guidance".into(),
        "index" => "Indexes".into(),
        _ => title(prefix),
    }
}

fn set_label(name: &str) -> String {
    format!("Option set: {}", title(name))
}

fn title(name: &str) -> String {
    let mut label = name.replace(['_', '.'], " ");
    if let Some(first) = label.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    label
}

// One line for each colour of a scheme, by section: name, custom property, label, description
// and search words. themes.css holds what each property starts from.
type SchemeColor = [&'static str; 5];
#[rustfmt::skip]
const SCHEME_COLORS: &[(&str, &[SchemeColor])] = &[
    ("Code", &[
        ["code_background", "code-paper", "Code background", "Behind the code and mixed into the tint of changed lines.", "paper white black dark light"],
        ["current_line", "current-line", "Current line", "Fill of the line the keyboard is on. It fades out to the right.", "active cursor row highlight"],
        ["current_line_mark", "current-mark", "Current line mark", "Bar beside the line the keyboard is on.", "active cursor"],
        ["diff_sign", "sign-ink", "+ and − signs", "Signs beside added and deleted lines.", "plus minus"],
        ["line_number", "gutter-ink", "Line numbers", "Numbers beside unchanged lines. Changed lines use their own color.", "gutter"],
        ["line_number_background", "gutter", "Line number background", "Behind the line numbers and mixed into their tint on changed lines.", "gutter margin"],
        ["link", "jump", "Name under the pointer", "Underline of a name that can be followed.", "definition jump hover"],
        ["listed_range", "range", "Listed lines", "Bar beside the lines the reading list points at.", "review range amber"],
        ["match", "match", "Search matches", "Fill behind each match.", "find highlight"],
        ["match_current", "match-current", "Current match", "Fill behind the match Find is on, and matches in the overview.", "find highlight"],
        ["match_current_text", "match-current-ink", "Current match text", "Text of the match Find is on.", "find"],
        ["match_text", "match-ink", "Search match text", "Text of each match.", "find"],
        ["overview", "strip", "Overview", "Strip beside the code that shows changes, comments and matches.", "minimap ruler scroll bar"],
        ["selection", "selection", "Selection", "Fill behind selected code.", "select highlight"],
        ["selection_text", "selection-ink", "Selected text", "Text of selected code.", "select"],
        ["usage", "use", "Names in lists of uses", "Fill behind the name in each row.", "references find highlight"],
    ]),
    ("Code: syntax", &[
        ["attribute", "attribute", "Attributes", "Attributes of tags and items. Follows the text.", "html annotation decorator"],
        ["comment", "comment", "Comments", "Comments in code.", "documentation"],
        ["constant", "constant", "Constants", "Constants, true, false and null. Follows Numbers.", "boolean"],
        ["constructor", "constructor", "Constructors", "Names that build a value. Follows Types.", "class new"],
        ["escape", "escape", "Escapes", "Escapes such as \\n inside strings. Follows the text.", "backslash"],
        ["function", "function", "Functions", "Names of functions and methods.", "method call"],
        ["heading", "heading", "Headings", "Headings and other marked text in Markdown. Follows the text.", "title"],
        ["keyword", "keyword", "Keywords", "Words such as if, return and const.", "reserved"],
        ["number", "number", "Numbers", "Numbers in code.", "literal"],
        ["operator", "operator", "Operators", "Signs such as =, + and =>.", "arrow"],
        ["property", "property", "Properties", "Fields and keys.", "member field key json"],
        ["punctuation", "punctuation", "Punctuation", "Brackets, commas and semicolons. Follows the text.", "bracket delimiter"],
        ["string", "string", "Strings", "Text in quotes.", "quote literal character"],
        ["tag", "tag", "Tags", "Names of HTML, XML and JSX elements. Follows the text.", "element"],
        ["type", "type", "Types", "Types, classes and namespaces.", "class struct interface namespace"],
        ["variable", "variable", "Variables", "Variables and parameters. Follows the text.", "parameter identifier local"],
    ]),
    ("Window", &[
        ["backdrop", "scrim", "Backdrop", "Shade over the window behind a dialog.", "overlay dim"],
        ["background", "paper", "Background", "Page, lists and text fields. The code follows it unless Code background is set, and what the lists and the code lie on is a shade of it. One on which the text cannot be read, such as a light one in a dark scheme, is only behind the code.", "white black dark light page"],
        ["hover", "hover", "Hover", "Fill under the pointer.", "pointer button"],
        ["panel", "panel", "Panels", "Side panels and the launcher. The lists beside the code have the color of Background until this is set.", "sidebar file tree"],
        ["popup", "raised", "Pop-ups and buttons", "Fill of dialogs, menus, cards and buttons.", "dialog menu tooltip card"],
        ["scroll_bar", "thumb", "Scroll bars", "Handle of each scroll bar.", "scrollbar thumb"],
        ["selected", "highlight", "Selected item", "Fill behind the selected item, open menus and buttons that are on.", "current active pressed"],
        ["status_bar", "status", "Status bar", "Bar along the bottom of the window.", "footer bottom"],
        ["top_bar", "bar", "Top bar", "Bar along the top, including the desktop window's buttons.", "header title toolbar"],
    ]),
    ("Window: accents and marks", &[
        ["accent", "blue", "Accent", "Links, icons that are on and the mark beside the selected item. Keyboard focus, resize bars and the current line follow it.", "blue link highlight"],
        ["agent_note", "annotation", "Agent notes", "Marks and titles of notes agents leave on code.", "annotation purple"],
        ["blocking", "blocking", "Blocking tag", "Text of the Blocking tag. Follows Warning until it is set.", "badge review amber"],
        ["blocking_background", "blocking-fill", "Blocking tag background", "Fill of the Blocking tag. Follows Warning background until it is set.", "badge review amber"],
        ["comment_mark", "note", "Comment marks", "Marks and titles of comments on code.", "thread bubble amber"],
        ["error", "red", "Error", "Refused input, errors and the review flag. Deleted lines follow it unless they have their own color.", "red invalid danger"],
        ["settings_warning", "gear", "Gear with a warning", "The settings button while something in the settings needs a look. Follows Warning until it is set.", "cog icon amber problem"],
        ["resize_bar", "resize", "Resize bar", "Bar under the pointer between two panes and at the edges of a note. Follows Accent until it is set.", "divider drag splitter handle hover blue"],
        ["focus", "focus", "Keyboard focus", "Outline around the focused control.", "ring outline"],
        ["primary_button", "primary", "Main button", "Fill of the button that sends or saves.", "green submit send"],
        ["primary_button_text", "primary-ink", "Main button text", "Text on the button that sends or saves.", "green submit send"],
        ["success", "green", "Success", "Ticks and answered comments. Added lines follow it unless they have their own color.", "green done read tick"],
        ["warning", "amber", "Warning", "Warnings and badges. The Blocking tag, the gear with a warning, comment marks, listed lines and search matches follow it.", "amber yellow orange"],
        ["warning_background", "caution", "Warning background", "Fill behind badges and warnings.", "amber badge"],
    ]),
    ("Window: text and borders", &[
        ["border", "edge", "Borders", "Edges of panels, buttons, text fields and pop-ups.", "line outline divider"],
        ["border_faint", "line", "Faint borders", "Rules between rows and headings.", "line separator divider"],
        ["text", "ink", "Text", "Main text, including code without a syntax color.", "foreground ink font"],
        ["text_muted", "muted", "Muted text", "Details, hints and icons that are off.", "foreground gray grey"],
        ["text_strong", "strong", "Strong text", "Headings and text on selected items.", "foreground bright white"],
        ["text_subtle", "subtle", "Secondary text", "Text between main and muted.", "foreground gray grey"],
    ]),
];

// One line for each part of the code view that can be hidden: name, label,
// description and search words. parts.css hides it under [data-hide~=name].
#[rustfmt::skip]
const CODE_PARTS: &[[&str; 4]] = &[
    ["added_sign", "+ on added lines", "Sign beside added lines in comparisons.", "plus viewer.diff_signs"],
    ["current_line", "Current line fill", "Fill of the line the keyboard is on.", "active cursor row highlight"],
    ["current_line_mark", "Current line mark", "Bar beside the line the keyboard is on.", "active cursor"],
    ["deleted_sign", "− on deleted lines", "Sign beside deleted lines in comparisons.", "minus viewer.diff_signs"],
    ["italic_comments", "Italic comments", "Slant comments in code.", "italics slanted font style"],
    ["line_number_tint", "Tint behind changed line numbers", "Fill behind the numbers of added and deleted lines.", "gutter margin background"],
    ["line_numbers", "Line numbers", "Numbers beside the code. Lines can be selected and commented on without them.", "gutter margin"],
    ["listed_lines", "Listed lines", "Bar beside the lines the reading list points at.", "review range amber"],
    ["name_underline", "Underline names under the pointer", "Underline of a name that can be followed.", "link definition jump hover"],
    ["old_line_numbers", "Old line numbers in Unified", "Numbers of the old side beside those of the new one. Removed lines keep theirs.", "gutter margin base column"],
    ["overview_changes", "Changes in the overview", "Marks for changed lines in the strip beside the code.", "minimap ruler scroll bar"],
    ["overview_listed_lines", "Listed lines in the overview", "Marks for the reading list's lines in the strip beside the code.", "minimap ruler scroll bar range"],
];

// The same for parts of the window around the code.
#[rustfmt::skip]
const WINDOW_PARTS: &[[&str; 4]] = &[
    ["key_hints", "Keys on buttons", "Shortcuts written on buttons. The keys work without them, and the command list still names them.", "hints shortcuts kbd keyboard"],
    ["status_bar", "Status bar", "Bar along the bottom of the window. Its commands stay in the command list.", "footer bottom"],
];

// The dark ones and then the light ones.
const SCHEMES: [&str; 21] = [
    "One Dark",
    "GitHub Dark",
    "Dracula",
    "Nord",
    "Tokyo Night",
    "Catppuccin Mocha",
    "Gruvbox Dark",
    "Rosé Pine",
    "Solarized Dark",
    "Monokai",
    "Everforest Dark",
    "Kanagawa",
    "Night Owl",
    "GitHub Light",
    "Solarized Light",
    "One Light",
    "Catppuccin Latte",
    "Gruvbox Light",
    "Rosé Pine Dawn",
    "Everforest Light",
    "Ayu Light",
];

// A second set of colours, for a scheme that is on while the system is light.
struct ColorSet {
    group: &'static str,
    label: &'static str,
    description: &'static str,
}
const COLOR_SETS: [ColorSet; 2] = [
    ColorSet {
        group: "Colors",
        label: "",
        description: "",
    },
    ColorSet {
        group: "Light colors",
        label: " (light)",
        description: " On top of the light color scheme, while that is in use.",
    },
];

pub static REGISTRY: LazyLock<BTreeMap<String, Declaration>> = LazyLock::new(|| {
    use Placement::*;
    const TEXT: (&str, Option<ObjectRule>) = ("string", None);
    const LIST: (&str, Option<ObjectRule>) = ("array", None);
    const NUMBER: (&str, Option<ObjectRule>) = ("integer", None);
    const SWITCH: (&str, Option<ObjectRule>) = ("boolean", None);
    let mut map = BTreeMap::new();
    let mut add = |key: &str,
                   placement: Placement,
                   (kind, object_rule),
                   default: Value,
                   accepted: Value,
                   description: &str,
                   aliases: &str,
                   scope,
                   repository_file,
                   restart| {
        let suffix = if restart {
            " Restart the daemon to apply."
        } else {
            ""
        };
        let (prefix, name) = key.split_once('.').unwrap_or(("server", key));
        let (place, label) = match placement {
            In(place, label) => (place.into(), label.into()),
            Hidden(place) => (place.into(), title(name)),
            Named(label) => (place(prefix), label.into()),
            Auto | SeparateReset(_) => (place(prefix), title(name)),
        };
        let (group, section) = place.split_once(" / ").unwrap_or((&place, ""));
        let control = match kind {
            _ if matches!(placement, Hidden(_)) => None,
            "string" if accepted["color"].is_string() => Some("color"),
            "string" if accepted["font"].is_string() => Some("font"),
            "string" if accepted.is_array() => Some("choice"),
            "string" if prefix == "guidance" => Some("prose"),
            "string" if key == STYLESHEET => Some("css"),
            "string" => Some("text"),
            "boolean" => Some("switch"),
            "integer" => Some("number"),
            "array" if prefix == "shortcuts" => Some("shortcut"),
            "array" => Some("list"),
            "object" => Some("json"),
            _ => unreachable!(),
        };
        let unit = match key.rsplit(['.', '_']).next().unwrap() {
            "ms" => "ms",
            "seconds" => "s",
            "minutes" => "min",
            "days" => "days",
            "mb" => "MB",
            "bytes" => "bytes",
            "words" => "words",
            "similarity" | "scale" | "spacing" | "height" | "autoscroll" => "%",
            _ => "",
        };
        let entry = Declaration {
            object_rule,
            separate_reset: match placement {
                SeparateReset(note) => Some(note),
                _ => None,
            },
            label,
            group: group.into(),
            section: section.into(),
            control,
            unit,
            key: key.into(),
            kind,
            default,
            accepted,
            description: format!("{description}{suffix}"),
            aliases: aliases.into(),
            scope,
            repository_file,
            secret: key == SECRET,
            restart,
        };
        assert!(map.insert(key.to_owned(), entry).is_none());
    };
    macro_rules! number {
        ($key:expr,$value:expr,$min:expr,$max:expr,$description:expr,$restart:expr) => {
            number!($key,$value,$min,$max,$description,$restart,Auto)
        };
        ($key:expr,$value:expr,$min:expr,$max:expr,$description:expr,$restart:expr,$placement:expr) => {
            add($key,$placement,NUMBER,json!($value),json!({"minimum":$min,"maximum":$max}),$description,"","global",false,$restart)
        };
    }
    // Where a person dragged an edge to, so not only whole numbers.
    macro_rules! percentage {
        ($key:expr,$value:expr,$min:expr,$max:expr,$description:expr) => {
            add($key,Hidden("Appearance"),("number",None),json!($value),json!({"minimum":$min,"maximum":$max}),$description,"","global",false,false)
        };
    }
    number!(
        "viewer.panel_width",
        0,
        0,
        2000,
        "Side panel width in pixels (minimum 200), or 0 for the default width.",
        false,
        Hidden("Appearance")
    );
    percentage!(
        "viewer.list_height",
        0,
        0,
        85,
        "Percentage of side panel height for the reading list, which always keeps a few rows, or 0 to fit its contents."
    );
    percentage!(
        "viewer.split_width",
        50,
        20,
        80,
        "Percentage of split view width for the left side."
    );
    percentage!(
        "viewer.second_width",
        50,
        20,
        80,
        "Percentage of the width that the second pane takes to the right of the code."
    );
    percentage!(
        "viewer.second_height",
        40,
        20,
        80,
        "Percentage of the height that the second pane takes below the code."
    );
    percentage!(
        "viewer.note_card_height",
        0,
        0,
        100,
        "Percentage of window height that the open card of a note may take after its edge was dragged, or 0 for the height of an unfolded note."
    );
    number!(
        "viewer.note_card_width",
        0,
        0,
        4000,
        "Width of the open card of a note in pixels (minimum 240), or 0 for the width of its place in the bar.",
        false,
        Hidden("Appearance")
    );
    add(
        EDITOR,
        Named("Editor command"),
        LIST,
        json!([]),
        json!("an executable and its arguments, or nothing for the system opener"),
        "What Open in editor starts: a program, then each argument. Arguments may contain {line} and {path}. Without {path}, the path is appended. Run a terminal editor through your terminal.",
        "editor default app program ide",
        "global",
        false,
        false,
    );
    let s = Settings::default();
    number!(
        "viewer.pin_limit",
        3,
        1,
        3,
        "How many definition and usage lists to keep open at once.",
        false,
        Named("Lists kept open")
    );
    number!(
        "viewer.usage_rows",
        8,
        2,
        30,
        "How many uses to show before scrolling, where space permits.",
        false
    );
    number!(
        "viewer.signature_delay_ms",
        0,
        0,
        10000,
        "Delay before showing the definition signature and documentation under the pointer, in milliseconds.",
        false,
        Named("Signature delay")
    );
    number!(
        "review.undo_ms",
        s.undo_ms,
        0,
        3600000,
        "Undo window for a response in milliseconds.",
        false,
        Named("Undo window")
    );
    number!(
        "review.claim_ms",
        s.claim_ms,
        0,
        86400000,
        "How long a thread stays claimed without activity, in milliseconds.",
        false,
        Named("Claim length")
    );
    number!(
        "effect_timeout_ms",
        s.effect_timeout_ms,
        1,
        60000,
        "Milliseconds to wait for a pin or cleanup callback.",
        false,
        Named("Callback timeout")
    );
    number!(
        "server.wait_ms",
        45000,
        1,
        60000,
        "Maximum held feedback wait in milliseconds.",
        false,
        Named("Feedback wait")
    );
    number!(
        "server.retry_ms",
        500,
        100,
        3000,
        "Back-off in milliseconds when all held waits are busy.",
        false,
        Named("Retry delay")
    );
    number!(
        "server.private_read_ms",
        500,
        100,
        2000,
        "Milliseconds to receive private HTTP headers or a request body.",
        false,
        Named("Request read timeout")
    );
    number!(
        "server.port",
        4810,
        0,
        65535,
        "Loopback port. Zero selects a free port. An explicit setting takes precedence over RVW_PORT.",
        true
    );
    number!(
        "server.connections",
        512,
        1,
        4096,
        "Public HTTP connection cap, subject to the open file limit.",
        true
    );
    number!(
        "server.waits",
        4096,
        0,
        4096,
        "Held private wait slots, subject to the open file limit.",
        true,
        Named("Held waits")
    );
    number!(
        "server.short_commands",
        12,
        4,
        12,
        "Private slots reserved for short commands.",
        true
    );
    number!(
        "browser.idle_days",
        s.browser_idle_ms / 86400000,
        1,
        365,
        "Idle days before a browser session expires.",
        false,
        Named("Idle session lifetime")
    );
    number!(
        "browser.ticket_seconds",
        60,
        1,
        300,
        "Lifetime of a new pairing ticket in seconds.",
        false,
        Named("Pairing ticket lifetime")
    );
    let b = Budgets::default();
    number!(
        "git.diff_lines",
        b.diff_lines,
        1,
        b.diff_lines,
        "Maximum lines per side in a text comparison. This view shows no longer file.",
        false
    );
    number!(
        "git.cache_days",
        b.cache_days,
        1,
        365,
        "Days to retain unused worktree verification caches.",
        false,
        Named("Cache lifetime")
    );
    number!(
        "git.file_bytes",
        b.file_bytes,
        1,
        b.file_bytes,
        "Bytes to freeze for one tracked working file.",
        false,
        Named("Working file size")
    );
    number!(
        "git.timeout_ms",
        b.timeout_ms,
        100,
        60000,
        "Time budget for each Git operation in milliseconds.",
        false,
        Named("Operation timeout")
    );
    number!(
        "git.bytes",
        b.bytes,
        1048576,
        b.bytes,
        "Total byte budget per repository read.",
        false,
        Named("Repository read size")
    );
    number!(
        "git.files",
        b.files,
        1,
        10_000_000,
        "Maximum files and folders in a snapshot. A million take about 200 MB of memory.",
        false,
        Named("Files in a snapshot")
    );
    number!(
        "git.diff_bytes",
        b.diff_bytes,
        1,
        b.diff_bytes,
        "Maximum bytes per file for a text diff. This view shows no longer file. A search and an index read files up to 2 MiB.",
        false,
        Named("Diff file size")
    );
    number!(
        "git.untracked",
        b.untracked,
        0,
        b.untracked,
        "Maximum extra untracked files to freeze.",
        false,
        Named("Untracked files")
    );
    number!(
        "git.extra_bytes",
        b.extra_bytes,
        1,
        b.file_bytes,
        "Maximum bytes per extra untracked file.",
        false,
        Named("Untracked file size")
    );
    number!(
        "git.stats_files",
        b.stats_files,
        0,
        b.stats_files,
        "Maximum changed files for line statistics.",
        false,
        Named("Files with line counts")
    );
    number!(
        "git.batch_bytes",
        b.batch_bytes,
        0,
        b.batch_bytes,
        "Byte budget for line counts.",
        false,
        Named("Batch size")
    );
    number!(
        "git.rename_pairs",
        b.rename_pairs,
        0,
        b.rename_pairs,
        "Maximum pairs of files to compare for renames, besides those with the same name.",
        false,
        Named("Rename candidates")
    );
    number!(
        "git.similarity",
        b.similarity,
        1,
        100,
        "Minimum similarity percentage for a file to count as renamed.",
        false,
        Named("Rename similarity")
    );
    for (key, default, description, scope, repo, placement) in [
        (
            "browser.open",
            false,
            "Open pages in your browser instead of the desktop app, also those that agents show.",
            "global",
            false,
            Named("Use a browser instead of the app"),
        ),
        (
            "review.hold_comments",
            s.hold_comments,
            "Hold comments until the reader responds.",
            "global",
            false,
            Auto,
        ),
        (
            "review.auto_resolve",
            s.auto_resolve,
            "Resolve addressed threads automatically.",
            "global",
            false,
            Named("Resolve addressed threads"),
        ),
        (
            "viewer.wrap_lines",
            false,
            "Wrap long lines when a window opens. The y key switches it for that browser.",
            "global",
            false,
            In("Appearance / Code view", "Wrap long lines"),
        ),
        (
            "viewer.code_ligatures",
            true,
            "Use programming ligatures and arrows when the code font supports them.",
            "global",
            false,
            In("Appearance", "Ligatures and arrows"),
        ),
        (
            "review.require_blocking",
            false,
            "Require a blocking review for every submission.",
            BOTH,
            true,
            Named("Require blocking reviews"),
        ),
        (
            "review.require_read",
            false,
            "Require reading all listed items before answering.",
            BOTH,
            true,
            Named("Require reading"),
        ),
    ] {
        add(
            key,
            placement,
            SWITCH,
            json!(default),
            json!([true, false]),
            description,
            "",
            scope,
            repo,
            false,
        );
    }
    // What a window does until someone chooses otherwise in it. The client's
    // behaviour.ts reads all but the ones that can differ by repository.
    let switch = || json!([true, false]);
    let range = |low: u32, high: u32| json!({"minimum":low,"maximum":high});
    const OPENING: &str = "Reading / Opening a review";
    const POINTING: &str = "Reading / Names and lists";
    const NOTICES: &str = "Review / Notices";
    #[rustfmt::skip]
    let behaviour = [
        ("viewer.side_panel", OPENING, "Show the side panel", json!(true), switch(),
            "Applies until you open or close the panel in a window, and again once the window turns narrow or wide. A narrow window starts without it.",
            "sidebar left files reading list"),
        ("viewer.reading_list", OPENING, "Unfold the reading list", json!(true), switch(),
            "Applies until you fold or unfold the list in a window, and again after a repository without a list.", "collapse expand items"),
        ("viewer.hide_read", OPENING, "Hide read items", json!(false), switch(),
            "Leave out items you have checked off. Applies until you use the button on the reading list in a window.",
            "checked done unread filter"),
        ("viewer.expand_notes", OPENING, "Unfold notes", json!(true), switch(),
            "Open the note of an item as a card over the code, where that leaves its lines in view. Applies to the next item or file you open.", "collapse agent note"),
        ("viewer.open_summary", OPENING, "Open the summary", json!("first"),
            json!(["first", "always", "never"]),
            "Whether a review opens on its summary. Choose first for a review or a new revision that nobody has opened yet, unless a link or an agent leads to a place in it, or always for each review you open. It stays in reach either way.",
            "description agent overview why"),
        ("viewer.revisions_in_bar", "Reading", "Revisions above the code", json!(false), switch(),
            "Show the choice of a revision and what changed since the one before above the code, and offer revisions where you choose a comparison. They are always in the summary and the command list.",
            "previous older version toolbar selector compare"),
        ("review.after_check", OPENING, "After checking off", json!("next_with_x"),
            json!(["next_with_x", "always_next", "stay"]),
            "Whether to go to the next unread item, or without a reading list to the next changed file that is not marked as read. Choose next_with_x to go on with the x key and its button only, or always_next to go on from the box of the open item too, once all its ranges are checked.",
            "advance tick read done"),
        ("review.after_answer", OPENING, "After an answer", json!("launcher"),
            json!(["launcher", "next_review", "stay"]),
            "Where to go once an answer is delivered. Choose next_review for the newest waiting review, blocking ones first, or the launcher if none waits.",
            "respond response queue"),
        ("viewer.hover_cards", POINTING, "Cards under the pointer", json!(true), switch(),
            "Show the signature and documentation when the pointer rests on a name. Names can be followed either way.",
            "hover tooltip popup docs"),
        ("viewer.second_pane", POINTING, "Second pane", json!("auto"), json!(["auto", "right", "bottom"]),
            "Where v opens a definition. Auto puts it to the right of the code when both fit at a readable width, and at the bottom otherwise.",
            "beside below place right bottom"),
        ("viewer.close_first", "Reading", "What closes first", json!("pointed"), json!(["pointed", "newest"]),
            "With several things open, what the key that closes takes first. Pointed is what the pointer last rested on, or what you opened or used since. Newest is always what was opened last.",
            "escape q dismiss order focus hover mouse"),
        ("viewer.rest_ms", "Reading", "Moment to rest", json!(150), range(50, 2000),
            "How long the pointer rests on something open before the keys that close, scroll and step are for it, in milliseconds.",
            "hover delay hysteresis focus follows mouse"),
        ("viewer.earlier_lists", POINTING, "Earlier lists", json!(8), range(1, 50),
            "How many closed lists of definitions, uses and matches you can go back to.", "history recent results"),
        ("viewer.refresh_ms", "Reading", "Working tree check", json!(2500), range(500, 600_000),
            "Milliseconds between looks for changes in the working tree on screen.", "poll reload interval live"),
        ("viewer.context_lines", "Reading", "Lines around changes", json!(3), range(0, 100),
            "How many unchanged lines Changes only shows above and below each change.", "context hunk diff fold"),
        ("viewer.jump_position", "Reading", "Where a jump lands", json!("usual"),
            json!(["usual", "top", "center"]),
            "Where a line that was out of view stands after a jump. Choose usual for a third of the way down, with the lines above it in view.",
            "scroll definition go to line middle centre"),
        ("viewer.after_last_change", "Reading", "After the last change", json!("usual"),
            json!(["usual", "first", "stop", "next_file"]),
            "What Next change does there, and Previous change at the first one. Choose first to go round in the file, or next_file to go on into the next changed file. Choose usual to go on only without a reading list, and round otherwise.",
            "wrap around hunk diff"),
        ("viewer.autoscroll", "Reading", "Middle-click scrolling", json!(100), range(0, 300),
            "Speed of scrolling after a click with the middle button, compared with the usual one. Choose 0 to turn it off.",
            "wheel mouse auto scroll"),
        ("viewer.changed_file", "Reading", "When the open file changes", json!("ask"), json!(["ask", "reload"]),
            "Whether a change on disk to the lines you see waits for Reload. With reload it shows by itself, except while a comment, a list or marked text is open.",
            "live update refresh working tree disk"),
        (COMPARE, "Reading", "Compare an opened repository with", json!("none"),
            json!("none, HEAD or the name of a branch, tag or commit"),
            "Applies when you open a repository, not when an agent shows you code. Where the name is missing, the repository opens without a comparison and says so.",
            "explore base diff default branch"),
        ("viewer.list_paths", OPENING, "Folders in the reading list", json!("name"), json!(["name", "folder", "path"]),
            "What each entry shows of its path. Name shows folders only where two files have the same name.",
            "directory file names"),
        ("explorer.order", "Explorer", "Order of files", json!("path"), json!(["path", "folders_first"]),
            "Path mixes folders and files by name. The keys that go through changed files follow this order.",
            "tree sort directories"),
        ("explorer.follow", "Explorer", "Follow the open file", json!(true), switch(),
            "Unfold and scroll the files to the one you open. When off, the command Reveal file does it.",
            "tree reveal scroll select"),
        ("explorer.open", "Explorer", "Unfold the files", json!(true), switch(),
            "Applies until you fold or unfold them in a window.", "tree collapse expand"),
        ("explorer.changed_only", "Explorer", "Changed files only", json!(false), switch(),
            "List only changed files in a comparison. Applies until you change that filter in a window.", "tree filter diff"),
        ("explorer.hide_read", "Explorer", "Hide read files", json!(false), switch(),
            "Leave out the changed files you have marked as read, also when going to the next one. Applies until you use the button above the files in a window.",
            "tree viewed done unread filter skip"),
        ("explorer.join_folders", "Explorer", "Join single folders", json!(true), switch(),
            "Show a folder that holds nothing but another folder on one row with it.", "tree compact flatten nested"),
        ("search.match_case", "Search", "Match case", json!(false), switch(),
            "Applies until you use the button, or search for a name with f, in a window.", "find sensitive capital"),
        ("search.whole_word", "Search", "Whole word", json!(false), switch(),
            "Applies until you use the button, or search for a name with f, in a window.", "find"),
        ("search.regex", "Search", "Regular expression", json!(false), switch(),
            "Applies until you use the button, or search for a name with f, in a window.", "find pattern"),
        ("search.changed_only", "Search", "Changed files only", json!(false), switch(),
            "Search only changed files when searching all files of a comparison. Applies until you change it in a window.",
            "find diff filter"),
        ("launcher.sort", "Launcher", "Order", json!("newest"), json!(["newest", "oldest", "title"]),
            "Order of reviews. Applies each time the launcher opens.", "sort queue"),
        ("launcher.mode", "Launcher", "Reviews shown", json!("any"), json!(["any", "blocking", "non_blocking"]),
            "Applies each time the launcher opens.", "filter queue"),
        ("launcher.flagged_only", "Launcher", "Flagged reviews only", json!(false), switch(),
            "Applies each time the launcher opens.", "filter queue"),
        ("launcher.show_resolved", "Launcher", "Unfold resolved reviews", json!(false), switch(),
            "Applies each time the launcher opens.", "history answered closed queue"),
        ("notify.brief_ms", NOTICES, "Short messages", json!(3000), range(500, 60_000),
            "How long a message such as Copied stays, in milliseconds.", "toast duration notice"),
        ("notify.setting_ms", NOTICES, "Changed settings", json!(15_000), range(500, 3_600_000),
            "How long the notice of a changed setting stays, in milliseconds. It also waits for a page that is out of sight.", "duration undo agent"),
        ("notify.seconds", NOTICES, "Other notices", json!(0), range(0, 600),
            "How many seconds other notices stay, such as one of a new review, or 0 to keep them until you close them. Errors, warnings and what asks you to do something always stay.", "duration timeout dismiss close hide"),
        ("notify.blocking", NOTICES, "Blocking reviews", json!(true), switch(),
            "Show a notice when a blocking review or a new revision of one arrives.", "alert waiting agent"),
        ("notify.non_blocking", NOTICES, "Non-blocking reviews", json!(false), switch(),
            "Show a notice when a non-blocking review or a new revision of one arrives.", "alert"),
        ("notify.desktop_alerts", NOTICES, "Desktop alerts", json!(true), switch(),
            "Show these reviews as desktop notifications too, in a browser where you allow them for this page. The desktop window has none.",
            "alert system notification"),
        ("viewer.markdown", OPENING, "Markdown files", json!("rendered"),
            json!(["automatic", "rendered", "source"]),
            "How they open, from the next review or repository on. Rendered shows the page, and the source where the page has none of the lines that are meant, such as old ones. Automatic shows the source for links to lines and in a comparison, except for added files, and the page otherwise.",
            "document preview md"),
    ];
    for (key, place, label, default, accepted, description, aliases) in behaviour {
        let kind = match default {
            Value::Bool(_) => SWITCH,
            Value::Number(_) => NUMBER,
            _ => TEXT,
        };
        // A repository may say how its own files open, as for the layout.
        let repository = matches!(key, "viewer.markdown" | COMPARE);
        let scope = if repository || matches!(place, NOTICES) && default.is_boolean() {
            BOTH
        } else {
            "global"
        };
        add(
            key,
            In(place, label),
            kind,
            default,
            accepted,
            description,
            aliases,
            scope,
            repository,
            false,
        );
    }
    for (key, label, default, choices, description, words) in [
        (
            "viewer.code_font",
            "Code font",
            "Commit Mono",
            vec![
                "Commit Mono",
                "JetBrains Mono",
                "Fira Code",
                "Source Code Pro",
                "IBM Plex Mono",
                "System monospace",
            ],
            "Font for source code, shortcuts and code examples in all windows.",
            "monospace typeface",
        ),
        (
            "viewer.interface_font",
            "Interface font",
            "Inter",
            vec!["Inter", "System"],
            "Font for everything except code.",
            "typeface ui",
        ),
    ] {
        add(
            key,
            In("Appearance", label),
            TEXT,
            json!(default),
            json!({"font": "the name of an installed font", "choices": choices}),
            &format!("{description} A font that is not installed falls back to a system one."),
            &format!("{words} font family appearance"),
            "global",
            false,
            false,
        );
    }
    add(
        STYLESHEET,
        In("Appearance / Your own CSS", "Stylesheet"),
        TEXT,
        json!(""),
        json!("CSS, up to 256 KiB"),
        "Applied after everything else in all windows. It is the file style.css beside config.toml. The user guide lists the names that stay the same between versions.",
        "css style theme customize user stylesheet appearance",
        "global",
        false,
        false,
    );
    add(
        "viewer.stylesheet_enabled",
        In("Appearance / Your own CSS", "Use the stylesheet"),
        SWITCH,
        json!(true),
        json!("true or false"),
        "Turn this off to see the app without your CSS. The text is kept.",
        "css style disable appearance",
        "global",
        false,
        false,
    );
    for (key, label, default, [minimum, maximum], description, words, scope) in [
        (
            "viewer.interface_scale",
            "Interface size",
            100,
            [75, 150],
            "Size of text and controls around the code. Zooming the window scales the code as well.",
            "ui scale zoom text font size larger smaller",
            "global",
        ),
        (
            "viewer.code_scale",
            "Code size",
            100,
            [50, 300],
            "Size of source code in both panes and their cards. It does not follow the interface size.",
            "scale zoom text font size larger smaller",
            "global",
        ),
        (
            "viewer.line_spacing",
            "Line spacing",
            100,
            [75, 200],
            "Height of each line of code, relative to its size.",
            "line height leading density",
            "global",
        ),
        (
            "viewer.list_spacing",
            "List spacing",
            100,
            [75, 200],
            "Height of each row in the files, the reading list, search results, uses and Comments.",
            "row height density compact explorer",
            "global",
        ),
        (
            "viewer.prose_scale",
            "Text size of notes and documents",
            100,
            [75, 200],
            "Size of notes, summaries, comments and rendered documents. It follows the interface size too.",
            "prose comment summary markdown font larger smaller",
            "global",
        ),
        (
            "viewer.note_height",
            "Height of an unfolded note",
            40,
            [10, 80],
            "Share of the window that the card of a note may take before it scrolls. The code it is about stands below that. It takes less in a low window, above all with the second pane at the bottom. Dragging the lower edge of a card sets another height, and a double click there goes back to this one.",
            "agent reading expand",
            "global",
        ),
        (
            "viewer.document_width",
            "Width of Markdown pages",
            90,
            [0, 200],
            "Width of the text on Markdown pages, in characters (minimum 40), or 0 for the full width of the pane.",
            "document prose column wide",
            "global",
        ),
        (
            "viewer.card_lines",
            "Documentation in cards",
            9,
            [1, 40],
            "Lines of documentation on the card of a name. A card above or below the name shows about half as many.",
            "hover tooltip popup docs height",
            "global",
        ),
        (
            "viewer.tab_width",
            "Tab width",
            4,
            [1, 16],
            "Columns between tab stops in code.",
            "tabs indentation size",
            BOTH,
        ),
    ] {
        add(
            key,
            In("Appearance", label),
            NUMBER,
            json!(default),
            json!({"minimum": minimum, "maximum": maximum}),
            description,
            &format!("{words} appearance"),
            scope,
            scope == BOTH,
            false,
        );
    }
    let code = CODE_PARTS.iter().map(|row| ("Appearance / Code view", row));
    let window = WINDOW_PARTS.iter().map(|row| ("Appearance / Window", row));
    for (section, [name, label, description, words]) in code.chain(window) {
        add(
            &format!("viewer.show.{name}"),
            In(section, label),
            SWITCH,
            json!(true),
            json!([true, false]),
            description,
            &format!("show hide {words} appearance"),
            "global",
            false,
            false,
        );
    }
    for (side, default) in [("added", "Green"), ("deleted", "Red")] {
        let strengths = || json!(["Off", "Faint", "Normal"]);
        let line = format!("viewer.{side}_color");
        let light_line = format!("viewer.light_colors.{side}_color");
        for (suffix, label, value, accepted, description) in [
            (
                "color",
                "lines",
                json!(default),
                colors(side, None, false),
                "Line color",
            ),
            (
                "line_tint",
                "line tint",
                json!("Normal"),
                strengths(),
                "Line tint",
            ),
            (
                "highlight",
                "word highlight",
                json!("Normal"),
                strengths(),
                "Word highlight strength",
            ),
            (
                "highlight_color",
                "word highlight color",
                json!("Line"),
                colors(&format!("{side}-highlight"), Some(&line), false),
                "Word highlight color",
            ),
            (
                "underline",
                "underline",
                json!("Line"),
                colors(&format!("{side}-underline"), Some(&line), true),
                "Word underline",
            ),
            (
                "keep_syntax",
                "",
                json!(false),
                json!([true, false]),
                "Keep syntax colors on changed words",
            ),
        ] {
            let label = if suffix == "keep_syntax" {
                format!("Keep syntax colors on {side} words")
            } else {
                format!("{} {label}", title(side))
            };
            for set in &COLOR_SETS {
                let light = set.group != "Colors";
                let mut accepted = accepted.clone();
                // Strengths are the same for both sets.
                if light && accepted["color"].is_null() {
                    continue;
                }
                if light && !accepted["follows"].is_null() {
                    accepted["follows"] = json!(light_line);
                }
                add(
                    &if light {
                        format!("viewer.light_colors.{side}_{suffix}")
                    } else {
                        format!("viewer.{side}_{suffix}")
                    },
                    In(
                        &format!("{} / Code: {side} text", set.group),
                        &format!("{label}{}", set.label),
                    ),
                    if value.is_boolean() { SWITCH } else { TEXT },
                    value.clone(),
                    accepted,
                    &format!(
                        "{description} for {side} text in comparisons.{}",
                        set.description
                    ),
                    "diff colours highlights appearance",
                    "global",
                    false,
                    false,
                );
            }
        }
    }
    for (set, (section, rows)) in COLOR_SETS
        .iter()
        .flat_map(|set| SCHEME_COLORS.iter().map(move |rows| (set, rows)))
    {
        let prefix = set.group.to_lowercase().replace(' ', "_");
        for [name, property, label, description, words] in *rows {
            add(
                &format!("viewer.{prefix}.{name}"),
                In(
                    &format!("{} / {section}", set.group),
                    &format!("{label}{}", set.label),
                ),
                TEXT,
                json!("Scheme"),
                scheme_color(property),
                &format!("{description}{}", set.description),
                &format!("appearance colour theme {words}"),
                "global",
                false,
                false,
            );
        }
    }
    for (section, rows) in &*shortcuts::TABLE {
        for (id, (label, places, keys, words)) in rows {
            add(
                &format!("{}{id}", shortcuts::PREFIX),
                In(&format!("Shortcuts / {section}"), label),
                LIST,
                json!(keys),
                json!(shortcuts::ACCEPTED),
                &shortcuts::description(places),
                &format!("keyboard keys hotkey binding {words}"),
                "global",
                false,
                false,
            );
        }
    }
    add(
        "viewer.color_scheme",
        In("Appearance", "Color scheme"),
        TEXT,
        json!("One Dark"),
        json!(SCHEMES),
        "Color scheme for all of every window, with syntax highlighting. Colors begins with it and changes single colors of it. With a light color scheme it is the one for dark.",
        "theme colours palette appearance light dark mode",
        "global",
        false,
        false,
    );
    add(
        "viewer.light_scheme",
        In("Appearance", "Light color scheme"),
        TEXT,
        json!("None"),
        json!([&["None"][..], &SCHEMES].concat()),
        "Color scheme while the operating system is set to light, with colors of its own under Light colors. The other one is then for dark. None uses that one always.",
        "theme colours palette appearance light dark mode follow system automatic",
        "global",
        false,
        false,
    );
    let mut glow = scheme_color("glow");
    glow["choices"] = json!(["Scheme", "Off"]);
    glow["transparent"] = json!("Off");
    add(
        "viewer.glow",
        In("Appearance", "Glow"),
        TEXT,
        json!("Scheme"),
        glow,
        "Light on the background at the top left of the window. Scheme is a color of the color scheme's own, such as purple in Dracula. Any other color keeps its hue, and is made as light or as dark as the text on it needs.",
        "color colour gradient background backdrop tint",
        BOTH,
        false,
        false,
    );
    add(
        "viewer.motion",
        In("Appearance", "Motion"),
        TEXT,
        json!("System"),
        json!(["System", "Full", "Reduced", "None"]),
        "How much moves in all windows. Reduced keeps fades and leaves out movement. System follows the operating system's setting for reduced motion.",
        "animation transition fade slide effects accessibility",
        "global",
        false,
        false,
    );
    add(
        "viewer.reference_format",
        Auto,
        TEXT,
        json!("location"),
        json!(["location", "with_text"]),
        "Copy the path, line numbers and commit with the l key. Choose with_text to include the source lines.",
        "clipboard",
        "global",
        false,
        false,
    );
    add(
        "viewer.default_layout",
        Auto,
        TEXT,
        json!("unified"),
        json!([
            "unified",
            "changes_only",
            "split",
            "split_changes_only",
            "new",
            "new_changes_only"
        ]),
        "How a changed file opens. The values with changes_only leave out unchanged lines, and changes_only itself is unified.",
        "side by side diff view unified split",
        BOTH,
        true,
        false,
    );
    add(
        "review.default_mode",
        Auto,
        TEXT,
        json!("blocking"),
        json!(["blocking", "non_blocking"]),
        "Mode when the submission leaves it open.",
        "wait",
        BOTH,
        true,
        false,
    );
    add(
        "review.blocking_paths",
        Auto,
        LIST,
        json!([]),
        json!(
            "up to 1024 relative paths of 1–4096 bytes without control characters or dot segments"
        ),
        "Paths requiring a blocking review, including their descendants.",
        "policy",
        BOTH,
        true,
        false,
    );
    add(
        "review.suggested_note_words",
        Named("Suggested note length"),
        NUMBER,
        json!(150),
        json!({"minimum":1,"maximum":10000}),
        "Typical length, in words, of a note on a place that needs explaining. Agents write less for a simple place and more for a hard one.",
        "",
        BOTH,
        true,
        false,
    );
    add(
        "repository.default_branch",
        Auto,
        TEXT,
        json!(""),
        json!(
            "a local branch name of letters, digits and - _ . / without two dots in a row, or nothing for origin/HEAD, main or master"
        ),
        "Branch to read project settings from.",
        "",
        BOTH,
        false,
        false,
    );
    add(
        RUBRIC,
        Auto,
        ("object", Some(ObjectRule::Rubric)),
        operations::rubric(),
        json!("an object of named guidance texts"),
        "Advice for authors of reading lists.",
        "repository policy",
        BOTH,
        true,
        false,
    );
    add(
        GUIDELINES,
        Auto,
        TEXT,
        json!(format!(
            "{} {}",
            operations::GUIDANCE,
            operations::EXPLAINING
        )),
        json!("text"),
        "How to run the review loop.",
        "workflow",
        BOTH,
        true,
        false,
    );
    add(
        STANDING,
        Named("Your standing instructions"),
        TEXT,
        json!(""),
        json!("text of up to 1,000 characters"),
        "What you want every agent to do when it works through Review Master. Agents get it as your instruction when they connect, open a project or submit a review. For example: \"Always use a SCIP indexer. Install it as needed.\"",
        "custom prompt context rules always index",
        "global",
        false,
        false,
    );
    add(
        "guidance.instructions",
        Auto,
        TEXT,
        json!(format!(
            "{} {} {}",
            operations::SESSION,
            operations::EXPLAINING,
            operations::INDEXING
        )),
        json!("text"),
        "MCP server instructions and CLI help.",
        "",
        "global",
        false,
        false,
    );
    add(
        "guidance.navigation",
        Auto,
        TEXT,
        json!(
            "No index covers this code as it is now, so definitions and uses are approximate. Review Master's window offers the person one, once per project, so leave the offer to it. Build one if their request or standing instructions ask for an index or for exact definitions: rvw index build (build_index). It runs the project's own build scripts and macros{download}, in the background, and takes seconds for a small project, minutes and several GB of memory for a large one. After a build of the whole repository, the index is also kept up to date while a window shows the project."
        ),
        json!("text"),
        "Guidance when a project opens without a precise index.",
        "",
        "global",
        false,
        false,
    );
    for (state, text, help) in [
        (
            "attached",
            "Precise index attached.",
            "Definitions and uses are exact.",
        ),
        (
            "stale",
            "{reason} Definitions and uses are approximate until it is built again. Do that if the person's request or standing instructions ask for an index: rvw index build (build_index). It runs the project's own build scripts and macros{download}, in the background.",
            "The index is of an earlier state. {reason} says what changed.",
        ),
        (
            "kept",
            "{reason} Definitions and uses are approximate for now. The person has agreed to an index here, so Review Master builds it by itself once the code has been unchanged for a moment while a window shows it. There is nothing to offer or to start. If you need it sooner: rvw index build (build_index).",
            "There is no current index, and one is built without being asked for.",
        ),
        (
            "declined",
            "Definitions and uses are approximate here. The person does not want an index of this repository, so do not offer one. Build one only if they ask for it: rvw index build (build_index).",
            "The person said no to an index of the repository, or to any (index.build).",
        ),
        (
            "building",
            "An index is being built, so there is nothing to offer or to start. Definitions and uses are approximate until it is attached. rvw index list --wait (list_indexers with wait) returns when the build ends.",
            "A build is running or queued.",
        ),
        (
            "failed",
            "The last index build failed, so definitions and uses are approximate. Tell the person why, and build again only once that has changed: {reason}",
            "The last build failed. {reason} is its error.",
        ),
        (
            "cancelled",
            "The last index build was cancelled, so definitions and uses are approximate. Build one if the person asks for it: rvw index build (build_index).",
            "The last build was cancelled.",
        ),
        (
            "missing",
            "No index can be built here yet, so definitions and uses are approximate. Missing {missing}. {supply} Tell the person, or install it if they have asked for that.",
            "A program that the build needs is not there. {missing} names it and {supply} says where it comes from.",
        ),
        (
            "other_code",
            "Definitions and uses are approximate here. This code differs from the working tree, and an index is built only for that.",
            "The code shown is not the one in the working tree.",
        ),
        (
            "no_git",
            "Definitions and uses are approximate here. An index needs a Git working tree, and this directory is in none.",
            "The directory is not in a Git repository.",
        ),
        (
            "unavailable",
            "Definitions and uses are approximate here. The indexer for this language has no release for this platform.",
            "No index can be built for the language on this machine.",
        ),
        (
            "download",
            " and downloads the indexer first",
            "Takes the place of {download} in an offer if an indexer is not installed.",
        ),
    ] {
        add(
            &format!("guidance.index.{state}"),
            In("Agent guidance / State of the index", &title(state)),
            TEXT,
            json!(text),
            json!("text"),
            help,
            "precise navigation scip",
            "global",
            false,
            false,
        );
    }
    for op in operations::OPERATIONS {
        add(
            &format!("guidance.tools.{}", op.name),
            In("Agent guidance / Tool descriptions", op.name),
            TEXT,
            json!(op.description),
            json!("text"),
            "Description in command help and tool discovery.",
            "",
            "global",
            false,
            false,
        );
    }
    for (code, text) in [
        ("pin_failed", "Retention failed. The daemon will retry."),
        ("pin_abandoned", "This revision could not be retained."),
        (
            "unlisted_changes",
            "Some changed lines are in no item. That is fine for imports, formatting and other lines the reader can skip. It only matters if something worth reading was left out.",
        ),
        ("range_outside_change", "This range is outside the change."),
        ("paths_omitted", "Some paths could not be captured."),
        (
            "maybe_changed",
            "These files may have changed. Only their Git filter or encoding could tell, and it is not run here, so the reader sees what Git's index has, and an approval cannot open the gate. If you edited one, stage it with git add and submit again a few seconds later.",
        ),
    ] {
        add(
            &format!("guidance.warnings.{code}"),
            In("Agent guidance / Warnings", &title(code)),
            TEXT,
            json!(text),
            json!("text"),
            match code {
                "unlisted_changes" => {
                    "Advice about changes outside the reading list. Leave empty to hide it."
                }
                "range_outside_change" => {
                    "Advice about ranges that only show context. Leave empty to hide it."
                }
                _ => "Warning in a review result. An empty message keeps the warning details.",
            },
            match code {
                "unlisted_changes" | "range_outside_change" => "coverage",
                _ => "",
            },
            "global",
            false,
            false,
        );
    }
    for (name, text, help) in [
        (
            "list",
            "This is on screen now, open at the first of these entries. It needs no show.",
            "Added to the reply when a reading list or new entries came on screen. Leave empty to hide it.",
        ),
        (
            "waiting",
            "The reader will answer this review, and their questions and requests come to you only through `{wait}`. Call it now and repeat it with the returned cursor until the answer arrives. If you end your reply before that, say that you are no longer listening and ask them to write to you once they have answered.",
            "Added to a submission's reply and to a review's status while a blocking review has no answer. {wait} becomes the call for the agent's interface. Leave empty to hide it.",
        ),
        (
            "discussions",
            "Open discussions: {count}.",
            "Added after the text about waiting when the review has open discussions. Leave empty to hide it.",
        ),
    ] {
        add(
            &format!("guidance.next.{name}"),
            In("Agent guidance / What is next", &title(name)),
            TEXT,
            json!(text),
            json!("text"),
            help,
            "",
            "global",
            false,
            false,
        );
    }
    let defaults = Code::default_options();
    for (key, label, name) in [
        (
            "options.default.blocking",
            "Answers for blocking reviews",
            defaults.blocking,
        ),
        (
            "options.default.non_blocking",
            "Answers for non-blocking reviews",
            defaults.non_blocking,
        ),
    ] {
        add(
            key,
            Named(label),
            TEXT,
            json!(name),
            json!("name of an available option set"),
            "Answers offered when none are specified.",
            "",
            BOTH,
            true,
            false,
        );
    }
    for (name, choices) in defaults.sets {
        add(
            &format!("{SET}{name}"),
            Named(&set_label(&name)),
            ("object", Some(ObjectRule::OptionSet)),
            json!({"options":choices}),
            json!("options array of labelled choices with unique ids, optional description"),
            "Named review answers. Add another with options.sets.<name>.",
            "",
            BOTH,
            true,
            false,
        );
    }
    const CONNECTION: Placement<'static> =
        SeparateReset("Keeps the assistant connection and provider key.");
    for (key, description, placement) in [
        (
            "assistant.provider",
            "Assistant provider. Empty keeps the assistant off.",
            CONNECTION,
        ),
        (
            ADDRESS,
            "Provider address. Changing or resetting this address removes the provider key, even if you undo.",
            CONNECTION,
        ),
        ("assistant.model", "Model for the assistant.", Auto),
        ("assistant.fast_model", "Model for short requests.", Auto),
        ("assistant.effort", "Reasoning effort.", Auto),
    ] {
        add(
            key,
            placement,
            TEXT,
            json!(""),
            json!("text"),
            description,
            "",
            "global",
            false,
            false,
        );
    }
    add(
        SECRET,
        Hidden("Assistant"),
        TEXT,
        Value::Null,
        json!("nonempty key with assistant.address set"),
        "Write-only provider key in the system keyring.",
        "credential token",
        "global",
        false,
        false,
    );
    add(
        "assistant.inline",
        Auto,
        TEXT,
        json!("panel"),
        json!(["panel", "own"]),
        "Use the panel or separate defaults for inline questions.",
        "",
        "global",
        false,
        false,
    );
    add(
        "assistant.inline_defaults",
        Auto,
        ("object", Some(ObjectRule::InlineDefaults)),
        json!({}),
        json!("optional model, effort and selector choices"),
        "Separate inline model and effort settings.",
        "",
        "global",
        false,
        false,
    );
    for recipe in crate::indexing::RECIPES {
        add(
            &recipe.setting(),
            In(
                "Indexes / Indexer releases",
                &format!("{} release", recipe.indexer),
            ),
            ("object", Some(ObjectRule::Release)),
            recipe.release(),
            if matches!(recipe.format, crate::indexing::Format::Node(_)) {
                json!(
                    "version, url and sha256.any for the script and each entry in packages, plus node with version, url and sha256 by platform"
                )
            } else {
                json!(
                    "version, a url with {version} and {platform}, and a sha256 for each platform"
                )
            },
            &format!(
                "The {} release that index builds fetch, where from, and its checksums.",
                recipe.indexer
            ),
            "indexer download source mirror checksum version",
            "global",
            false,
            false,
        );
    }
    for (key, default, ceiling, description) in crate::scip::LIMITS {
        number!(key, default, 1, ceiling, description, false);
    }
    number!(
        "index.max_projects",
        8,
        1,
        64,
        "Projects one index build request may build, largest first. Building again continues with the rest.",
        false,
        Named("Projects per build")
    );
    number!(
        "index.max_commits",
        5,
        0,
        1000,
        "Commits whose indexes each repository keeps, the last built first. Those in a review, with a comment or in an open window stay too, and those attached by hand. Applies after each build.",
        false,
        Named("Indexed commits kept")
    );
    number!(
        "index.memory_mb",
        8192,
        256,
        1048576,
        "Memory an index build may use, in megabytes, before it is stopped.",
        false,
        Named("Build memory")
    );
    number!(
        "index.timeout_minutes",
        60,
        1,
        1440,
        "Minutes an index build may run before it is stopped.",
        false,
        Named("Build timeout")
    );
    add(
        "index.build",
        Named("Automatic index builds"),
        TEXT,
        json!("offer"),
        json!(["offer", "always", "never"]),
        "Whether a window builds an index of the code it shows and keeps it up to date. Offer asks once per project and saves the answer for that repository and its worktrees. Building runs the project's build scripts.",
        "precise navigation scip automatic ask consent trust",
        BOTH,
        false,
        false,
    );
    number!(
        "index.rebuild_seconds",
        30,
        0,
        3600,
        "How many seconds the code has to be unchanged before an index is built without being asked for, while a window shows the repository. 0 never does, and offers none.",
        false,
        Named("Rebuild after changes")
    );
    #[cfg(test)]
    add(
        "future.shortcuts",
        Auto,
        ("object", None),
        json!({}),
        json!("object"),
        "Shortcut bindings.",
        "",
        "global",
        false,
        false,
    );
    map
});

pub fn declaration(key: &str) -> Result<Declaration> {
    if let Some(d) = REGISTRY.get(key) {
        return Ok(d.clone());
    }
    if let Some(name) = key.strip_prefix(SET)
        && !name.is_empty()
        && name.len() <= 128
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
    {
        let mut d = REGISTRY["options.sets.seen"].clone();
        d.key = key.into();
        d.label = set_label(name);
        d.default = Value::Null;
        return Ok(d);
    }
    Err(invalid(
        "Unknown setting. Look for it with find_settings (rvw config search).",
    ))
}

const COLOR: &str = "CSS color by name, hex, rgb(), hsl(), hwb(), lab(), lch(), oklab(), oklch() or color(), with literal values only";

// The palette names are scheme colours themselves, so offering them here
// would let two settings follow each other.
fn scheme_color(property: &str) -> Value {
    json!({
        "choices": ["Scheme"],
        "color": COLOR,
        "property": property,
        "palette": [],
        "follows": null,
        "transparent": null,
    })
}

// Palette names refer to scheme properties. A linked colour inherits
// its line's colour when unset, and may offer a transparent override.
fn colors(property: &str, line: Option<&str>, off: bool) -> Value {
    let palette = ["Green", "Red", "Blue", "Amber"];
    let mut choices = palette.to_vec();
    if line.is_some() {
        choices.push("Line");
    }
    if off {
        choices.push("Off");
    }
    json!({
        "choices": choices,
        "color": COLOR,
        "property": property,
        "palette": palette,
        "follows": line,
        "transparent": off.then_some("Off"),
    })
}

impl Declaration {
    // Keep the spelling in the settings file and editor. Every reader paints
    // the same parsed value, even when its CSS parser has different rules.
    pub(super) fn color_hex(&self, value: &Value) -> Option<String> {
        self.accepted.get("color")?;
        if self.accepted["choices"].as_array()?.contains(value) {
            return None;
        }
        let rgba = color::parse_color(value.as_str()?)
            .ok()?
            .to_alpha_color::<color::Srgb>()
            .to_rgba8();
        let [r, g, b, a] = rgba.to_u8_array();
        Some(format!("#{r:02x}{g:02x}{b:02x}{a:02x}"))
    }

    fn accepts(&self) -> String {
        let list = |values: &Value| {
            let words = values.as_array().unwrap().iter();
            words
                .map(|v| v.as_str().map_or(v.to_string(), str::to_owned))
                .collect::<Vec<_>>()
                .join(", ")
        };
        match &self.accepted {
            Value::String(text) => text.clone(),
            Value::Array(_) => list(&self.accepted),
            font if font["font"].is_string() => format!(
                "{} or {}",
                list(&font["choices"]),
                font["font"].as_str().unwrap()
            ),
            range if range["color"].is_null() => {
                format!("{}–{}", range["minimum"], range["maximum"])
            }
            color => format!(
                "{} or a {}",
                list(&color["choices"]),
                color["color"].as_str().unwrap()
            ),
        }
    }

    pub fn check(&self, v: &Value) -> Result<()> {
        let ok = match self.kind {
            "integer" => v.as_u64().is_some_and(|n| {
                n >= self.accepted["minimum"].as_u64().unwrap()
                    && n <= self.accepted["maximum"].as_u64().unwrap()
            }),
            "number" => v.as_f64().is_some_and(|n| {
                n >= self.accepted["minimum"].as_f64().unwrap()
                    && n <= self.accepted["maximum"].as_f64().unwrap()
            }),
            "boolean" => v.is_boolean(),
            _ if self.accepted["color"].is_string() => {
                self.accepted["choices"].as_array().unwrap().contains(v)
                    || self.color_hex(v).is_some()
            }
            _ if self.accepted["font"].is_string() => v.as_str().is_some_and(|s| {
                !s.trim().is_empty() && s.len() <= 200 && !s.chars().any(char::is_control)
            }),
            "string" => v.as_str().is_some_and(|s| match self.key.as_str() {
                SECRET => !s.trim().is_empty(),
                STYLESHEET => s.len() <= STYLESHEET_BYTES,
                STANDING => s.chars().count() <= STANDING_CHARS,
                COMPARE => {
                    !s.is_empty()
                        && s.len() <= 1024
                        && !s.starts_with('-')
                        && !s.contains("..")
                        && !s.contains([':', '\\', '{', '}'])
                        && !s.chars().any(|c| c.is_whitespace() || c.is_control())
                }
                "repository.default_branch" => {
                    !s.contains("..")
                        && s.bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b"-_./".contains(&b))
                }
                _ => true,
            }),
            "array" if self.key == EDITOR => v.as_array().is_some_and(|args| {
                args.iter().enumerate().all(|(i, arg)| {
                    arg.as_str()
                        .is_some_and(|s| !s.contains('\0') && (i != 0 || !s.trim().is_empty()))
                })
            }),
            "array" if self.key == PATHS => v.as_array().is_some_and(|a| {
                a.len() <= 1024
                    && a.iter().all(|p| {
                        p.as_str().is_some_and(|p| {
                            p.len() <= 4096
                                && !p
                                    .chars()
                                    .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
                                && p.split('/').all(|s| !matches!(s, "" | "." | ".."))
                        })
                    })
            }),
            "array" => v
                .as_array()
                .is_some_and(|items| items.iter().all(Value::is_string)),
            "object" => v.as_object().is_some_and(|o| match self.object_rule {
                None => true,
                Some(ObjectRule::Rubric) => o.values().all(Value::is_string),
                Some(ObjectRule::Release) => crate::indexing::valid_release(&self.key[6..], v),
                Some(ObjectRule::InlineDefaults) => o.iter().all(|(k, v)| match k.as_str() {
                    "model" | "effort" => v.is_string(),
                    "selectors" => v
                        .as_object()
                        .is_some_and(|s| s.values().all(Value::is_string)),
                    _ => false,
                }),
                Some(ObjectRule::OptionSet) => {
                    o.keys()
                        .all(|k| matches!(k.as_str(), "options" | "description"))
                        && o.get("description").is_none_or(Value::is_string)
                        && v["options"].as_array().is_some_and(|a| {
                            a.iter().all(|c| {
                                c.as_object().is_some_and(|c| {
                                    c.keys()
                                        .all(|k| matches!(k.as_str(), "id" | "label" | "detail"))
                                })
                            })
                        })
                        && serde_json::from_value(v["options"].clone()).is_ok_and(|list| {
                            Code::default_options()
                                .resolve(Mode::Blocking, Some(Options::Inline(list)))
                                .is_ok()
                        })
                }
            }),
            _ => false,
        };
        if ok && self.accepted.as_array().is_none_or(|a| a.contains(v)) {
            Ok(())
        } else {
            Err(invalid(format!("{} accepts {}", self.key, self.accepts())))
        }
    }
}
