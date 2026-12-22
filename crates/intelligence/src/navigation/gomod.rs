//! What navigation reads from a `go.mod`: the module's path, the modules it
//! requires, and its replacements. Nothing is downloaded, so a package from
//! the module cache stays outside.
use super::resolve::directory;
use std::collections::HashMap;

#[derive(Default)]
pub(super) struct Module {
    pub path: String,
    /// Each required module path, with its version unless it is required
    /// at several.
    pub requires: HashMap<String, Option<String>>,
    pub replaces: HashMap<String, Replaced>,
    /// The directories a `go.work` uses.
    pub uses: Vec<String>,
}

/// Where the go command finds a replaced module.
#[derive(Debug, PartialEq)]
pub(super) enum Replaced {
    /// A directory, and whether the line names the version.
    Dir(String, bool),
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
            p.split('.').all(|id| {
                let digits = id.bytes().all(|b| b.is_ascii_digit());
                !id.is_empty()
                    && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
                    && !(digits && id.len() > 1 && id.starts_with('0'))
            })
        })
}

/// The module a `go.mod` at `path` declares, or None without a `module` line.
pub(super) fn module(path: &str, text: &str) -> Option<Module> {
    Some(parse(path, text)).filter(|m| !m.path.is_empty())
}

/// What a `go.mod` or `go.work` at `path` says.
pub(super) fn parse(path: &str, text: &str) -> Module {
    let mut module = Module::default();
    let mut replaces = HashMap::<String, Vec<_>>::new();
    for (verb, words) in directives(text) {
        match (verb, words.as_slice()) {
            ("module", [name, ..]) => module.path = name.to_string(),
            ("require", [name, version, ..]) => {
                let v = match module.requires.get(*name) {
                    Some(was) if was.as_deref() != Some(*version) => None,
                    _ => Some(version.to_string()),
                };
                module.requires.insert(name.to_string(), v);
            }
            ("use", [dir, ..]) => module.uses.extend(join(directory(path), dir)),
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
    // Go's own choice where this file states the version: the line for that
    // version, or else the line for every version. Where it does not, only a
    // line for every version is sure, and only if no other line names
    // another directory.
    for (old, lines) in replaces {
        let pinned = || lines.iter().filter_map(|l| l.0);
        let stated = (module.requires.get(&old).cloned().flatten())
            .filter(|r| canonical(r) && pinned().all(canonical));
        let every = lines.iter().find(|l| l.0.is_none());
        let line = match &stated {
            Some(r) => lines.iter().find(|l| l.0 == Some(r.as_str())).or(every),
            None => every.filter(|e| lines.iter().all(|l| l.1 == e.1)),
        };
        let to = match line {
            Some((v, Some(dir))) => Replaced::Dir(dir.clone(), v.is_some()),
            Some((_, None)) => Replaced::Outside,
            None if stated.is_some() => Replaced::Outside,
            None => Replaced::List(lines.into_iter().filter_map(|l| l.1).collect()),
        };
        module.replaces.insert(old, to);
    }
    module
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_a_version_as_go_writes_it_is_canonical() {
        for (v, canonical) in [
            ("v1.2.3", true),
            ("v0.0.0-20200101000000-abcdef123456", true),
            ("v2.0.0+incompatible", true),
            ("v1.2.3-rc.1", true),
            ("v1.2", false),
            ("1.2.3", false),
            ("v01.2.3", false),
            ("v1.x.3", false),
            ("v1.2.3-01", false),
            ("v1.2.3-a..b", false),
            ("v1.2.3-a_b", false),
            ("v1.2.3+meta", false),
        ] {
            assert_eq!(super::canonical(v), canonical, "{v}");
        }
    }
}
