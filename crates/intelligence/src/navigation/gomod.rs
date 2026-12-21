//! What navigation reads from a `go.mod`: the module's path, the modules it
//! requires, and its replacements. Nothing is downloaded, so a package from
//! the module cache stays outside.
use super::resolve::directory;
use std::collections::HashMap;

#[derive(Default)]
pub(super) struct Module {
    pub path: String,
    /// Each required module path, with its version.
    pub requires: HashMap<String, String>,
    pub replaces: HashMap<String, Replaced>,
}

/// Where the go command finds a replaced module.
#[derive(Debug, PartialEq)]
pub(super) enum Replaced {
    Dir(String),
    /// Another module, a directory outside the snapshot, or a replacement of
    /// another version than the one this `go.mod` requires.
    Outside,
    /// A replacement of one version, of a module this `go.mod` does not
    /// require: whether the go command selects that version is not known.
    Pinned(String),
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
    let mut replaces = vec![];
    for (verb, words) in directives(text) {
        match (verb, words.as_slice()) {
            ("module", [name, ..]) => module.path = name.to_string(),
            ("require", [name, version, ..]) => {
                module
                    .requires
                    .insert(name.to_string(), version.to_string());
            }
            // `old [version] => new [version]`: only a path is a directory.
            ("replace", [old, .., "=>", new] | [old, .., "=>", new, _]) => {
                let local = new.starts_with("./") || new.starts_with("../");
                let dir = (local || matches!(*new, "." | ".."))
                    .then(|| join(directory(path), new))
                    .flatten();
                let version = Some(words[1]).filter(|v| *v != "=>");
                replaces.push((old.to_string(), version, dir));
            }
            _ => {}
        }
    }
    // A replacement of the required version wins over one of every version.
    replaces.sort_by_key(|r| r.1.is_some());
    for (old, version, dir) in replaces {
        let required = module.requires.get(&old);
        let to = match (version, required, dir) {
            (Some(v), Some(r), _) if v != r => match module.replaces.contains_key(&old) {
                true => continue,
                false => Replaced::Outside,
            },
            (Some(_), None, Some(dir)) if !module.replaces.contains_key(&old) => {
                Replaced::Pinned(dir)
            }
            (Some(_), None, _) => continue,
            (_, _, Some(dir)) => Replaced::Dir(dir),
            (_, _, None) => Replaced::Outside,
        };
        module.replaces.insert(old, to);
    }
    (!module.path.is_empty()).then_some(module)
}
