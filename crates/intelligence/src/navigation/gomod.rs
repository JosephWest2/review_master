//! What navigation reads from a `go.mod`: the module's path, the modules it
//! requires, and its replacements; and from a `go.work`, the directories it
//! uses and its replacements; and from a `vendor/modules.txt`, the packages it lists. Nothing is
//! downloaded, so a package from the module cache stays outside.
use std::collections::{HashMap, HashSet};

#[derive(Default)]
pub(super) struct Module {
    pub path: String,
    /// Each required module path, with its version.
    pub requires: HashMap<String, String>,
    /// Each replaced module path with the directory that replaces it, or None
    /// for another module or a directory outside the snapshot.
    pub replaces: HashMap<String, Option<String>>,
    /// The directories a `go.work` uses.
    pub uses: Vec<String>,
    /// The go command builds from a `vendor/` beside this without being
    /// asked: the `go` line says 1.14 or later.
    pub vendors: bool,
}

/// What a `vendor/modules.txt` says.
pub(super) struct Vendor {
    /// Written by `go work vendor`. Only a workspace uses it.
    pub workspace: bool,
    pub packages: HashSet<String>,
}

/// A parsed `go.mod`, `go.work` or `vendor/modules.txt`, read before the
/// index is locked.
pub struct GoManifest {
    /// Its directory, or the one that `vendor/` is in.
    pub(super) dir: String,
    pub(super) says: Says,
}

pub(super) enum Says {
    Mod(Module),
    Work(Module),
    Vendor(Vendor),
}

impl GoManifest {
    pub fn parse(path: &str, text: &str) -> Self {
        let dir = super::resolve::directory(path);
        let (dir, says) = match path.rsplit('/').next() {
            Some("modules.txt") => (super::resolve::directory(dir), Says::Vendor(vendor(text))),
            Some("go.work") => (dir, Says::Work(parse(dir, text))),
            _ => (dir, Says::Mod(parse(dir, text))),
        };
        let dir = dir.to_owned();
        Self { dir, says }
    }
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
        // A comment starts at `//` outside a quoted path.
        let mut quoted = false;
        let end = (line.char_indices())
            .find(|&(i, c)| {
                quoted ^= c == '"';
                !quoted && line[i..].starts_with("//")
            })
            .map_or(line.len(), |(i, _)| i);
        let line = line[..end].trim();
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

fn vendor(text: &str) -> Vendor {
    let first = text.lines().next().and_then(|l| l.strip_prefix("## "));
    Vendor {
        workspace: first.is_some_and(|l| l.split(';').any(|e| e.trim() == "workspace")),
        packages: (text.lines().map(str::trim))
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .map(str::to_owned)
            .collect(),
    }
}

/// Whether a `go` line names Go 1.14 or later.
fn vendors(version: &str) -> bool {
    let mut parts = version.split(|c: char| !c.is_ascii_digit());
    let mut next = || parts.next().and_then(|n| n.parse::<u32>().ok());
    (next(), next()) >= (Some(1), Some(14))
}

/// What a `go.mod` or `go.work` in `dir` says.
fn parse(dir: &str, text: &str) -> Module {
    let mut module = Module::default();
    let mut lines = vec![];
    for (verb, words) in directives(text) {
        match (verb, words.as_slice()) {
            ("module", [name, ..]) => module.path = name.to_string(),
            ("require", [name, version, ..]) => {
                (module.requires).insert(name.to_string(), version.to_string());
            }
            ("go", [version, ..]) => module.vendors = vendors(version),
            ("use", [used, ..]) => module.uses.extend(join(dir, used)),
            // `old [version] => new [version]`: only a path is a directory.
            ("replace", [old, .., "=>", new] | [old, .., "=>", new, _]) => {
                let local = new.starts_with("./") || new.starts_with("../");
                let to = (local || matches!(*new, "." | ".."))
                    .then(|| join(dir, new))
                    .flatten();
                lines.push((*old, Some(words[1]).filter(|v| *v != "=>"), to));
            }
            _ => {}
        }
    }
    // The line for the required version applies, or else the line for every
    // version. Where no version is required, a line for one may apply. In a
    // `go.work`, which requires nothing, every line counts.
    for (old, version, to) in &lines {
        let required = module.requires.get(*old).map(String::as_str);
        let pinned = |v: &str| required.is_none_or(|r| r == v);
        let applies = match version {
            Some(_) => *version == required || module.path.is_empty(),
            None => !(lines.iter()).any(|l| l.0 == *old && l.1.is_some_and(pinned)),
        };
        if applies {
            module.replaces.insert(old.to_string(), to.clone());
        }
    }
    module
}
