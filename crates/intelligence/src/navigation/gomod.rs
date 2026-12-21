//! What navigation reads from a `go.mod`: the module's path, the modules it
//! requires, and its replacements. Nothing is downloaded, so a package from
//! the module cache stays outside.
use super::resolve::directory;
use std::collections::HashMap;

#[derive(Default)]
pub(super) struct Module {
    pub path: String,
    /// Each required module path, with its version if it is required once.
    pub requires: HashMap<String, Option<String>>,
    pub replaces: HashMap<String, Replaced>,
}

/// Where the go command finds a replaced module.
#[derive(Debug, PartialEq)]
pub(super) enum Replaced {
    Dir(String),
    /// Another module, a directory outside the snapshot, or a replacement of
    /// another version than the one this `go.mod` requires.
    Outside,
    /// The directories that may replace it, depending on the version the
    /// go command selects.
    List(Vec<String>),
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

/// Whether `v` is written as a tidy `go.mod` writes a version. Another form
/// is a query that only the module proxy can answer.
fn canonical(v: &str) -> bool {
    let v = v.strip_suffix("+incompatible").unwrap_or(v);
    let (core, pre) = v.split_once('-').map_or((v, None), |(c, p)| (c, Some(p)));
    let numbers: Vec<&str> = core.strip_prefix('v').unwrap_or("").split('.').collect();
    let number =
        |n: &&str| n.bytes().all(|b| b.is_ascii_digit()) && (*n == "0" || !n.starts_with('0'));
    numbers.len() == 3
        && numbers.iter().all(number)
        && pre.is_none_or(|p| {
            !p.is_empty()
                && p.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-.".contains(&b))
        })
}

/// The module a `go.mod` at `path` declares, or None without a `module` line.
pub(super) fn module(path: &str, text: &str) -> Option<Module> {
    let mut module = Module::default();
    let mut replaces = HashMap::<String, Vec<_>>::new();
    for (verb, words) in directives(text) {
        match (verb, words.as_slice()) {
            ("module", [name, ..]) => module.path = name.to_string(),
            ("require", [name, version, ..]) => {
                let once = !module.requires.contains_key(*name);
                (module.requires).insert(name.to_string(), once.then(|| version.to_string()));
            }
            // `old [version] => new [version]`: only a path is a directory.
            ("replace", [old, .., "=>", new] | [old, .., "=>", new, _]) => {
                let local = new.starts_with("./") || new.starts_with("../");
                let dir = (local || matches!(*new, "." | ".."))
                    .then(|| join(directory(path), new))
                    .flatten();
                let version = Some(words[1]).filter(|v| *v != "=>");
                replaces
                    .entry(old.to_string())
                    .or_default()
                    .push((version, dir));
            }
            _ => {}
        }
    }
    // A replacement is followed only where the version the go command
    // selects cannot change it: one line, with no version or with the one
    // version this file requires. Otherwise every directory named may be it.
    for (old, lines) in replaces {
        let required = module.requires.get(&old).cloned().flatten();
        let to = match (lines.as_slice(), required.filter(|r| canonical(r))) {
            ([(None, dir)], _) => dir.clone().map_or(Replaced::Outside, Replaced::Dir),
            ([(Some(v), dir)], Some(r)) if canonical(v) => match (*v == r, dir) {
                (true, Some(dir)) => Replaced::Dir(dir.clone()),
                _ => Replaced::Outside,
            },
            _ => Replaced::List(lines.into_iter().filter_map(|l| l.1).collect()),
        };
        module.replaces.insert(old, to);
    }
    (!module.path.is_empty()).then_some(module)
}
