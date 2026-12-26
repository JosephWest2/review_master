//! Colours for languages without a grammar, from the syntax definitions that
//! editors use. `definitions.tsv` lists them, the package each comes from and
//! the files it is for. One without files is only embedded in others.
use crate::Styles;
use std::collections::HashMap;
use syntect::parsing::{ParseState, Scope, ScopeStack, SyntaxSet};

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

/// Gives a class for each byte of the source, line by line, for as long as
/// `ready` takes them. One odd line can keep a definition busy for minutes, and
/// only ending the process stops it there.
pub fn classes(definition: &str, source: &str, mut ready: impl FnMut(&[u8]) -> bool) -> Option<()> {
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
    let mut classes = Vec::new();
    for line in source.split_inclusive('\n') {
        classes.clear();
        let end = line.len();
        // The definitions expect a line to end with a plain line feed.
        let line = line.trim_end_matches(['\r', '\n']);
        for (at, op) in state.parse_line(&format!("{line}\n"), &set).ok()? {
            classes.resize(at.min(line.len()), class(&stack));
            stack.apply(&op).ok()?;
        }
        classes.resize(line.len(), class(&stack));
        classes.resize(end, 0);
        if !ready(&classes) {
            return None;
        }
    }
    Some(())
}

/// Checks what `classes` gave in another process. The rest of the source is
/// plain when it did not reach the end.
pub fn styles(mut classes: Vec<u8>, source: &str) -> Option<Styles> {
    let valid = classes.len() <= source.len()
        && classes
            .iter()
            .all(|class| usize::from(*class) <= CLASSES.len());
    classes.resize(source.len(), 0);
    valid.then(|| Styles::new(&CLASSES, classes, source))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Grammar;

    #[test]
    fn a_file_finds_its_definition_and_never_that_of_a_grammar() {
        for (path, source, definition) in [
            ("lib/a.rb", "", Some("Ruby")),
            ("Gemfile", "", Some("Ruby")),
            ("bin/run", "#!/usr/bin/env ruby", Some("Ruby")),
            ("rb", "", None),
            ("A.KT", "", Some("Kotlin")),
            ("a.html.erb", "", Some("HTML (Rails)")),
            // Other languages than the definition's use these names too.
            ("a.css.erb", "", None),
            ("app.conf", "", None),
            ("nginx.conf", "", Some("nginx")),
            ("a.m", "// c\n#import <A.h>\n", Some("Objective-C")),
            ("a.m", "function y = f(x)\n", None),
            ("a.v", "module a;\nendmodule\n", Some("SystemVerilog")),
            ("a.v", "module main\n", None),
            // No licence, and a colouring of its own.
            ("a.fs", "", None),
            ("a.ftl", "", None),
        ] {
            assert_eq!(detect(path, source), definition, "{path} {source}");
        }
        for line in DEFINITIONS.lines() {
            let [_, _, files] = line.split('\t').collect::<Vec<_>>()[..] else {
                panic!("{line}");
            };
            for file in files.split(' ') {
                let (path, first) = match file.strip_prefix("#!") {
                    Some(program) => ("run".into(), format!("#!/bin/{program}")),
                    None => (file.replace('*', "a"), String::new()),
                };
                assert_eq!(Grammar::detect(&path, &first), None, "{file}");
            }
        }
    }

    #[test]
    fn scopes_become_the_colours_of_the_client() {
        type Words = &'static [(&'static str, &'static str)];
        let cases: [(&str, &str, Words); 6] = [
            (
                "Ruby",
                "# 🥝 c\r\ndef area(x)\r\n  \"a #{x + 42}\\n\"\r\nend\r\n",
                &[
                    ("# 🥝 c", "comment"),
                    ("def", "keyword"),
                    ("area", "function"),
                    ("\"a ", "string"),
                    ("42", "number"),
                    ("\\n", "escape"),
                    ("end", "keyword"),
                ],
            ),
            (
                "Kotlin",
                "fun area(): Int = 1 // c\n",
                &[
                    ("fun", "keyword"),
                    ("area", "function"),
                    ("// c", "comment"),
                ],
            ),
            (
                "Swift",
                "let a = \"b\" // c\n",
                &[("let", "keyword"), ("\"b\"", "string"), ("// c", "comment")],
            ),
            (
                "Scala",
                "class A { val b = 1 }\n",
                &[("class", "keyword"), ("A", "type"), ("1", "number")],
            ),
            // The grammar for CSS lost the comment here.
            (
                "SCSS",
                "$a: 1px !default; // c\n",
                &[("$a", "variable"), ("1", "number"), ("// c", "comment")],
            ),
            // Less has no usable licence, so its block is plain. The next is not.
            (
                "Vue Component",
                "<style lang=\"less\">\n// c\n</style>\n<script>\nlet a;\n</script>\n",
                &[("style", "tag"), ("// c", ""), ("let", "keyword")],
            ),
        ];
        for (definition, source, words) in cases {
            let mut all = Vec::new();
            classes(definition, source, |line| {
                all.extend_from_slice(line);
                true
            })
            .unwrap();
            assert!(styles(all.clone(), &source[1..]).is_none());
            for (word, class) in words {
                let start = source.find(word).unwrap();
                let found = all[start..start + word.len()].iter();
                let wanted = CLASSES.iter().position(|c| c == class);
                let wanted = wanted.map_or(0, |i| i as u8 + 1);
                assert!(found.copied().all(|c| c == wanted), "{definition} {word}");
            }
        }
    }
}
