// The client reads the same table: section, id, then label, the places where the
// command applies, default keys and search words.
use super::*;
use std::sync::LazyLock;

pub const PREFIX: &str = "shortcuts.";
pub(super) const ACCEPTED: &str = "a list of keys such as g, Shift-g, Ctrl-k, Alt-ArrowUp, F8 or Space, where Ctrl is also Cmd on macOS";

type Row = (String, String, Vec<String>, String);
pub(super) static TABLE: LazyLock<BTreeMap<String, BTreeMap<String, Row>>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../../client/src/shortcuts.json")).unwrap()
});

pub(super) fn description(places: &str) -> String {
    let places: Vec<_> = places
        .split(' ')
        .map(|place| match place {
            "choices" => "lists to choose from",
            "code" => "the reader",
            "comment" => "a comment box",
            "desktop" => "the desktop window",
            "divider" => "a focused divider",
            "drag" => "a divider while it is dragged",
            "everywhere" => "every part of the window",
            "find" => "a search",
            "launcher" => "the launcher",
            "pointed" => "a list of locations under the pointer",
            "reference" => "an offline reference",
            "respond" => "the answer window",
            "tree" => "the file tree",
            _ => unreachable!(),
        })
        .collect();
    format!("Applies in {}.", places.join(" and "))
}

// Each name, then other ways to write it.
const NAMED: &[&[&str]] = &[
    &["Enter", "Return"],
    &["Space", "Spacebar"],
    &["Escape", "Esc"],
    &["ArrowUp", "Up", "↑"],
    &["ArrowDown", "Down", "↓"],
    &["ArrowLeft", "Left", "←"],
    &["ArrowRight", "Right", "→"],
    &["Home"],
    &["End"],
    &["PageUp", "PgUp"],
    &["PageDown", "PgDn"],
    &["Insert", "Ins"],
    &["Delete", "Del"],
    &["Backspace"],
];
const MODIFIERS: &[(usize, &[&str])] = &[
    (0, &["Alt", "Option", "⌥"]),
    (1, &["Ctrl", "Control", "Cmd", "Command", "Meta", "⌘", "⌃"]),
    (2, &["Shift", "⇧"]),
];

// The one way to write a key, which the client compares with.
fn key(text: &str) -> std::result::Result<String, String> {
    let mut held = [false; 3];
    let mut rest = text.trim();
    // A separator is itself a key when nothing follows it, as in Ctrl--.
    while let Some(i) = rest
        .char_indices()
        .skip(1)
        .find_map(|(i, c)| matches!(c, '-' | '+').then_some(i))
    {
        let word = rest[..i].to_lowercase();
        let Some((n, _)) = MODIFIERS
            .iter()
            .find(|(_, names)| names.iter().any(|name| name.to_lowercase() == word))
        else {
            break;
        };
        held[*n] = true;
        rest = &rest[i + 1..];
    }
    let word = rest.to_lowercase();
    let is = |name: &&str| name.to_lowercase() == word;
    if word.is_empty() || MODIFIERS.iter().any(|(_, names)| names.iter().any(is)) {
        return Err("has no key to press with it".into());
    }
    let mut chars = word.chars();
    let name = if let Some(names) = NAMED.iter().find(|names| names.iter().any(is)) {
        names[0].to_owned()
    } else if word == "tab" {
        return Err("is not available, because Tab moves between controls".into());
    } else if word
        .strip_prefix('f')
        .and_then(|n| n.parse().ok())
        .is_some_and(|n: u8| word == format!("f{n}") && (1..=24).contains(&n))
    {
        word.to_uppercase()
    } else if let (Some(c), None) = (chars.next(), chars.next())
        && !c.is_whitespace()
        && !c.is_control()
    {
        if held[2] && c.to_uppercase().eq([c]) {
            return Err("needs the character that Shift types, such as ? for Shift and /".into());
        }
        word
    } else {
        let named: Vec<_> = NAMED.iter().map(|names| names[0]).collect();
        return Err(format!(
            "is not a key. Use one character, F1–F24, {}",
            named.join(", ")
        ));
    };
    let modifiers = MODIFIERS.iter().filter(|(n, _)| held[*n]);
    Ok(modifiers
        .map(|(_, names)| names[0])
        .chain([name.as_str()])
        .collect::<Vec<_>>()
        .join("-"))
}

// Writes each key the one way, or says what is wrong with it.
pub(super) fn tidy(setting: &str, value: &mut Value) -> Result<()> {
    tidy_naming(setting, value, |_, text| format!("\"{text}\""))
}

/// `name` says which key is wrong, by its position or its text.
pub(super) fn tidy_naming(
    setting: &str,
    value: &mut Value,
    name: impl Fn(usize, &str) -> String,
) -> Result<()> {
    if !setting.starts_with(PREFIX) || value.is_null() {
        return Ok(());
    }
    let expected = || invalid(format!("{setting} accepts {ACCEPTED}"));
    let mut keys: Vec<String> = vec![];
    for (i, item) in value.as_array().ok_or_else(expected)?.iter().enumerate() {
        let text = item.as_str().ok_or_else(expected)?;
        let key =
            key(text).map_err(|why| invalid(format!("{setting}: {} {why}.", name(i, text))))?;
        if !keys.contains(&key) {
            keys.push(key);
        }
    }
    *value = json!(keys);
    Ok(())
}

// The keys of a command. Other settings have none.
fn bound<'a>(setting: &str, value: &'a Value) -> Vec<&'a str> {
    let list = value.as_array().filter(|_| setting.starts_with(PREFIX));
    list.into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect()
}

// A plus between other characters joins a key, as in the settings window.
// Elsewhere it is the key itself.
fn joined(word: &str) -> String {
    let mut text = String::new();
    let mut chars = word.chars().peekable();
    let mut previous = ' ';
    while let Some(c) = chars.next() {
        let joins = c == '+'
            && (previous == '_' || previous.is_ascii_alphanumeric())
            && chars.peek().is_some();
        text.push(if joins { '-' } else { c });
        previous = c;
    }
    text
}

/// A search for settings. As in the settings window, one character finds the
/// commands on exactly that key, and a key with modifiers finds its command.
pub(super) struct Query {
    words: Vec<(String, Option<String>)>,
    alone: Option<String>,
}
impl Query {
    pub fn new(text: &str) -> Self {
        let text = text.trim();
        let mut chars = text.chars();
        Self {
            words: text
                .split_whitespace()
                .map(|word| (word.to_lowercase(), key(word).ok()))
                .collect(),
            alone: match (chars.next(), chars.next()) {
                (Some(_), None) => key(text).ok(),
                _ => None,
            },
        }
    }
    pub fn is_empty(&self) -> bool {
        self.words.is_empty()
    }
    pub fn is_key(&self, setting: &str, value: &Value) -> bool {
        self.alone
            .as_deref()
            .is_some_and(|k| bound(setting, value).contains(&k))
    }
    pub fn finds(&self, text: &str, setting: &str, value: &Value) -> bool {
        let keys = bound(setting, value);
        self.words.iter().all(|(word, key)| {
            let modified = key.as_deref().is_some_and(|k| {
                MODIFIERS.iter().any(|(_, names)| {
                    k.strip_prefix(names[0])
                        .is_some_and(|rest| rest.starts_with('-'))
                })
            });
            text.contains(word)
                || key.as_deref().is_some_and(|k| keys.contains(&k))
                // Ctrl-p is not part of Ctrl-PageDown, but ctrl alone finds both.
                || !modified
                    && keys
                        .iter()
                        .any(|k| k.to_lowercase().contains(&joined(word)))
        })
    }
}
