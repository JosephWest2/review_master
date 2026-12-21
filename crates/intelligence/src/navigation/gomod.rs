//! What navigation reads from a `go.mod`: the module's path, the modules it
//! requires, and its replacements. Versions are never compared and nothing
//! is downloaded, so a package from the module cache stays outside.
use super::resolve::directory;
use std::collections::{HashMap, HashSet};

#[derive(Default)]
pub(super) struct Module {
    pub path: String,
    pub requires: HashSet<String>,
    /// Each replaced module path, with the directory of the snapshot that
    /// replaces it, or None for another module or a directory outside.
    pub replaces: HashMap<String, Option<String>>,
}

/// Where the go command finds an imported package.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Found {
    /// A directory of the snapshot it builds from.
    Dir(String),
    /// Outside the snapshot, but modules here declare its path: the
    /// package's directories in them, any of which may match the download.
    Copies(Vec<String>),
    Outside,
}

/// Each directive as its verb and words, with `verb ( ... )` blocks expanded.
fn directives(text: &str) -> Vec<(&str, Vec<&str>)> {
    let mut out = Vec::new();
    let mut block: Option<&str> = None;
    for line in text.lines() {
        let line = line.split("//").next().unwrap_or_default().trim();
        let words: Vec<&str> = (line.split_whitespace())
            .map(|w| w.trim_matches(['"', '`']))
            .collect();
        match (block, words.as_slice()) {
            (_, []) => {}
            (Some(_), [")"]) => block = None,
            (Some(verb), _) => out.push((verb, words)),
            (None, [verb, "("]) => block = Some(verb),
            (None, [verb, rest @ ..]) => out.push((verb, rest.to_vec())),
        }
    }
    out
}

/// `base/rel` without `.` and `..`, or None when it leaves the snapshot.
fn join(base: &str, rel: &str) -> Option<String> {
    let mut parts: Vec<&str> = base.split('/').filter(|p| !p.is_empty()).collect();
    for part in rel.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            _ => parts.push(part),
        }
    }
    Some(parts.join("/"))
}

/// The module a `go.mod` at `path` declares, or None without a `module` line.
pub(super) fn module(path: &str, text: &str) -> Option<Module> {
    let mut module = Module::default();
    for (verb, words) in directives(text) {
        match (verb, words.as_slice()) {
            ("module", [name, ..]) => module.path = name.to_string(),
            ("require", [name, ..]) => _ = module.requires.insert(name.to_string()),
            // `old [version] => new [version]`: only a path is a directory.
            ("replace", [old, .., "=>", new] | [old, .., "=>", new, _]) => {
                let local = new.starts_with("./") || new.starts_with("../");
                let dir = (local || matches!(*new, "." | ".."))
                    .then(|| join(directory(path), new))
                    .flatten();
                module.replaces.insert(old.to_string(), dir);
            }
            _ => {}
        }
    }
    (!module.path.is_empty()).then_some(module)
}
