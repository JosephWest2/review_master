//! What scip-dotnet gets wrong or leaves out. It counts the overloads of a method in
//! each compilation, and calls an overload that it does not find there the first
//! one. It records a use only where a plain name stands for the thing itself.
use super::wire;
use anyhow::Result;
use prost::{Message, bytes::Bytes};
use rvw_intelligence::Grammar;
use std::{
    collections::{HashMap, HashSet},
    ops::Range,
    time::{Duration, Instant},
};

/// How it names what is not from a package.
pub(super) const OWN: &str = "scip-dotnet nuget . . ";

/// The start of a method's symbol, before the number of its overload, and that
/// number. The parameters of a method have both too.
pub(super) fn overload(symbol: &str) -> Option<(&str, &str)> {
    let own = symbol.strip_prefix(OWN)?;
    let method = match symbol.strip_suffix(')') {
        Some(parameter) => parameter.rsplit_once(".(")?.0,
        None => symbol.strip_suffix('.')?,
    };
    let (start, number) = method.strip_suffix(')')?.rsplit_once('(')?;
    (start.len() > symbol.len() - own.len()).then_some((start, number))
}

/// The strings and comments of a file, by byte. The grammar finds these well, but
/// loses names where an #if cuts through a statement.
fn texts(text: &str) -> Vec<Range<usize>> {
    let deadline = Instant::now() + Duration::from_secs(5);
    let Ok(tree) = Grammar::CSharp.parse(text, deadline) else {
        return vec![];
    };
    let mut found = vec![];
    let mut cursor = tree.walk();
    loop {
        let node = cursor.node();
        let kind = node.kind();
        if kind == "comment" || kind == "string_content" || kind.ends_with("string_literal") {
            found.push(node.byte_range());
        } else if cursor.goto_first_child() {
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return found;
            }
        }
    }
}

/// Every word that can be a name, by line and byte.
pub(super) fn words(text: &str) -> Vec<(usize, usize, &str)> {
    let mut found = vec![];
    let mut texts = texts(text).into_iter().peekable();
    let word = |c: char| c.is_alphanumeric() || c == '_';
    let (mut row, mut line) = (0, 0);
    let mut at = 0;
    for part in text.split_inclusive(|c| !word(c)) {
        let name = part.trim_end_matches(|c| !word(c));
        while texts.next_if(|t| t.end <= at).is_some() {}
        if !name.is_empty() && texts.peek().is_none_or(|t| at < t.start) {
            found.push((row, at - line, name));
        }
        at += part.len();
        if part.ends_with('\n') {
            (row, line) = (row + 1, at);
        }
    }
    found
}

/// Whether a name that ends here is followed by a colon, as that of an argument is.
pub(super) fn argument(lines: &[&str], row: usize, end: usize) -> bool {
    let rest = lines.get(row).and_then(|l| l.get(end..));
    let rest = match rest.unwrap_or_default().trim_start() {
        "" => lines.get(row + 1).map_or("", |l| l.trim_start()),
        rest => rest,
    };
    rest.starts_with(':') && !rest.starts_with("::")
}

/// The methods that this file can declare in some builds only, each with its type:
/// those in an #if, or all if the index does not have the file. A call of one
/// counts as well, because the difference is not worth a mistake.
pub(super) fn conditional(
    text: &str,
    names: &[(usize, usize, &str)],
    left_out: bool,
    found: &mut HashSet<(String, String)>,
) {
    let mut depth = usize::from(left_out);
    let lines = text.split('\n').map(|line| {
        let directive = line.trim_start().strip_prefix('#').map(str::trim_start);
        let directive = directive.unwrap_or_default();
        if directive.starts_with("if") {
            depth += 1;
        } else if directive.starts_with("endif") {
            depth = depth.saturating_sub(1);
        }
        (line, depth > 0)
    });
    let lines: Vec<_> = lines.collect();
    let (mut types, mut methods) = (vec![], HashSet::new());
    for &(row, at, name) in names {
        let Some(&(line, some)) = lines.get(row) else {
            continue;
        };
        let before = line[..at].trim_end();
        let declares = ["class", "struct", "interface", "record"];
        if declares.iter().any(|kind| before.ends_with(kind)) {
            types.push(name);
        }
        let after = line[at + name.len()..].trim_start();
        if some && (after.is_empty() || after.starts_with(['(', '<'])) {
            methods.insert(name);
        }
    }
    for of in types {
        let own = methods.iter().map(|&m| if m == of { ".ctor" } else { m });
        found.extend(own.map(|m| (of.to_owned(), m.to_owned())));
    }
}

/// Where two projects that both compile a file mean different things in it, and the
/// methods whose overloads they count differently.
pub(super) fn differ(one: &Bytes, other: &Bytes) -> Result<(HashSet<[usize; 4]>, HashSet<String>)> {
    let read = |record: &Bytes| -> Result<HashMap<[usize; 4], String>> {
        let sites = wire::Document::decode(record.clone())?.occurrences;
        let sites = sites.into_iter().map(|site| {
            let site = wire::Occurrence::decode(site)?;
            Ok((site.bounds()?, site.symbol))
        });
        sites.collect()
    };
    let other = read(other)?;
    let (mut places, mut methods) = (HashSet::new(), HashSet::new());
    for (at, a) in read(one)? {
        // Each counts its local names from zero.
        let local = |symbol: &str| symbol.starts_with("local ");
        if let Some(b) = other.get(&at)
            && *b != a
            && !(local(&a) && local(b))
        {
            places.insert(at);
            let both = [a.as_str(), b].into_iter().filter_map(overload);
            methods.extend(both.map(|(start, _)| start.to_owned()));
        }
    }
    Ok((places, methods))
}
