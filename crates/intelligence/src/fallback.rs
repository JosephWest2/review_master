//! Colours for languages without a grammar, from the syntax definitions that
//! editors use. `definitions.tsv` lists them, the package each comes from and
//! the files it is for. One without files is only embedded in others.
use crate::Styles;
use std::{collections::HashMap, time::Duration};
use syntect::parsing::{ParseState, Scope, ScopeStack, SyntaxSet};

/// How long a file may take. One line can keep a definition busy for minutes
/// and nothing can stop it there, so the work has a process of its own.
pub const TIME: Duration = Duration::from_secs(3);

const DEFINITIONS: &str = include_str!("../definitions.tsv");

/// Extensions that other languages use too, with what a line of the file
/// has to start with. A wrong guess would colour a file misleadingly.
const SHARED: [(&str, &[&str]); 9] = [
    ("m", OBJECTIVE_C),
    ("mm", OBJECTIVE_C),
    ("pl", PERL),
    ("t", PERL),
    ("pp", &["class ", "define ", "node "]),
    ("d", &["import ", "module "]),
    ("v", &["endmodule"]),
    ("cls", &["\\"]),
    ("ll", &["define ", "declare ", "target "]),
];
const OBJECTIVE_C: &[&str] = &[
    "#import",
    "#include",
    "@import",
    "@interface",
    "@implementation",
];
const PERL: &[&str] = &["use ", "package ", "#!"];

/// The classes of the client's colours. A byte of 0 has none.
const CLASSES: [&str; 14] = [
    "comment",
    "string",
    "escape",
    "number",
    "constant",
    "keyword",
    "operator",
    "function",
    "type",
    "property",
    "variable",
    "tag",
    "attribute",
    "text.title",
];

/// The first prefix of a scope's name decides its class. "" ends the scopes
/// around it, as code inside a string does. Other scopes leave the class to them.
const SCOPES: [(&str, &str); 35] = [
    ("comment", "comment"),
    ("constant.character.escape", "escape"),
    ("constant.numeric", "number"),
    ("constant", "constant"),
    ("entity.name.constant", "constant"),
    ("entity.name.function", "function"),
    ("entity.name.method", "function"),
    ("entity.name.section", "text.title"),
    ("entity.name.tag", "tag"),
    ("entity.name", "type"),
    ("entity.other.attribute-name", "attribute"),
    ("entity.other.inherited-class", "type"),
    ("keyword.operator", "operator"),
    ("keyword", "keyword"),
    ("markup.heading", "text.title"),
    ("markup.raw", "string"),
    ("meta.embedded", ""),
    ("meta.interpolation", ""),
    ("source.regexp", "string"),
    ("source", ""),
    ("storage", "keyword"),
    ("string.unquoted", ""),
    ("string", "string"),
    ("support.constant", "constant"),
    ("support.function", "function"),
    ("support.type.property-name", "property"),
    ("support.class", "type"),
    ("support.type", "type"),
    ("text", ""),
    ("variable.annotation", "attribute"),
    ("variable.function", "function"),
    ("variable.other.member", "property"),
    ("variable.other.property", "property"),
    ("variable.other.constant", "constant"),
    ("variable", "variable"),
];

/// The definition for a file that has no grammar.
pub fn detect(path: &str, source: &str) -> Option<&'static str> {
    let name = path.rsplit('/').next()?;
    let find = |matches: &dyn Fn(&str) -> bool| {
        DEFINITIONS.lines().find_map(|line| {
            let mut fields = line.split('\t');
            let definition = fields.next()?;
            let mut files = fields.nth(1)?.split(' ');
            files.any(matches).then_some(definition)
        })
    };
    // `page.html.erb` before `erb`.
    let by_extension = name.match_indices('.').find_map(|(i, _)| {
        let extension = &name[i + 1..];
        find(&|file| {
            file.strip_prefix("*.")
                .is_some_and(|e| e.eq_ignore_ascii_case(extension))
        })
        .filter(|_| {
            let shared = SHARED
                .iter()
                .find(|(e, _)| e.eq_ignore_ascii_case(extension));
            shared.is_none_or(|(_, starts)| {
                let mut lines = source.lines();
                lines.any(|line| starts.iter().any(|start| line.starts_with(start)))
            })
        })
    });
    by_extension
        .or_else(|| find(&|file| file == name))
        .or_else(|| {
            let program = crate::interpreter(source.lines().next()?)?;
            find(&|file| file.strip_prefix("#!") == Some(program))
        })
}

/// A class for each byte of the source. Call this where it can be stopped.
pub fn classes(definition: &str, source: &str) -> Option<Vec<u8>> {
    let set: SyntaxSet = syntect::dumps::from_uncompressed_data(include_bytes!(concat!(
        env!("OUT_DIR"),
        "/definitions.bin"
    )))
    .ok()?;
    let scopes = SCOPES.map(|(prefix, class)| {
        let class = CLASSES.iter().position(|c| *c == class);
        (
            Scope::new(prefix).unwrap(),
            class.map_or(0, |i| i as u8 + 1),
        )
    });
    let mut known = HashMap::new();
    let mut class = |stack: &ScopeStack| {
        let mut inner = stack.scopes.iter().rev();
        inner
            .find_map(|scope| {
                *known.entry(*scope).or_insert_with(|| {
                    let found = scopes
                        .iter()
                        .find(|(prefix, _)| prefix.is_prefix_of(*scope));
                    found.map(|(_, class)| *class)
                })
            })
            .unwrap_or(0)
    };
    let mut state = ParseState::new(set.find_syntax_by_name(definition)?);
    let mut stack = ScopeStack::new();
    let mut classes = Vec::with_capacity(source.len());
    for line in source.split_inclusive('\n') {
        let end = classes.len() + line.len();
        // The definitions expect a line to end with a plain line feed.
        let line = line.trim_end_matches(['\r', '\n']);
        let start = classes.len();
        for (at, op) in state.parse_line(&format!("{line}\n"), &set).ok()? {
            classes.resize(start + at.min(line.len()), class(&stack));
            stack.apply(&op).ok()?;
        }
        classes.resize(start + line.len(), class(&stack));
        classes.resize(end, 0);
    }
    Some(classes)
}

/// Checks what `classes` answered from another process.
pub fn styles(classes: Vec<u8>, source: &str) -> Option<Styles> {
    let valid = classes.len() == source.len()
        && classes
            .iter()
            .all(|class| usize::from(*class) <= CLASSES.len());
    valid.then(|| Styles::new(&CLASSES, classes, source))
}
