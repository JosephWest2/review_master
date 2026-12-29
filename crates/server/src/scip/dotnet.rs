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

/// Where each line of C# begins, by the row and the UTF-16 column that the reader has
/// for it. C# also ends a line at a lone "\r" and at three other characters.
pub(super) fn starts(text: &str) -> Vec<(usize, usize)> {
    let mut starts = vec![(0, 0)];
    let (mut row, mut units) = (0, 0);
    let mut rest = text.chars().peekable();
    while let Some(c) = rest.next() {
        (row, units) = match c {
            '\n' => (row + 1, 0),
            _ => (row, units + c.len_utf16()),
        };
        let ends = matches!(c, '\n' | '\u{85}' | '\u{2028}' | '\u{2029}');
        if ends || c == '\r' && rest.peek() != Some(&'\n') {
            starts.push((row, units));
        }
    }
    starts
}

/// Whether some lines end where the reader does not see it. The grammar can take what
/// follows for a comment then.
pub(super) fn odd(text: &str) -> bool {
    starts(text).len() != text.split('\n').count()
}

/// What the reader has for a place in such a line. None if the line ends before it.
pub(super) fn shown(starts: &[(usize, usize)], line: usize, at: usize) -> Option<(usize, usize)> {
    let &(row, units) = starts.get(line)?;
    let next = starts.get(line + 1).filter(|next| next.0 == row);
    let at = units + at;
    next.is_none_or(|next| at < next.1).then_some((row, at))
}

/// Every word that can be a name, by line and byte. In a page any can be.
pub(super) fn words(text: &str, page: bool) -> Vec<(usize, usize, &str)> {
    let mut found = vec![];
    let texts = if page { vec![] } else { texts(text) };
    let mut texts = texts.into_iter().peekable();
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

/// Whether each project is for a platform such as Windows, by the directory of what
/// MSBuild generates for it.
pub(super) fn platforms(documents: &[(String, Bytes)]) -> Result<HashMap<String, bool>> {
    let mut found = HashMap::new();
    for (path, record) in documents {
        if let Some((directory, name)) = path.rsplit_once('/')
            && name.ends_with(".AssemblyInfo.cs")
        {
            let (sites, _) = read(record)?;
            let platform = |s: &String| s.contains("/TargetPlatformAttribute#");
            found.insert(directory.to_owned(), sites.values().any(platform));
        }
    }
    Ok(found)
}

/// The framework that this generated file says a project is built for. Its name lacks
/// the platform, as in net10.0-windows. Most directories have that, but also what does
/// not matter here, as in debug_net10.0_linux-x64. Without either, the directory
/// itself stands for a framework that no other project has.
pub(super) fn framework(path: &str, platforms: &HashMap<String, bool>) -> Option<String> {
    let (directory, name) = path
        .strip_suffix(".AssemblyAttributes.cs")?
        .rsplit_once('/')?;
    let Some(version) = name.strip_prefix(".NETCoreApp,Version=v") else {
        return Some(name.to_owned());
    };
    let after = |part: &str| {
        let part = part
            .strip_prefix("netcoreapp")
            .or(part.strip_prefix("net"))?;
        Some(part.strip_prefix(version)?.to_owned())
    };
    let named = directory.rsplit(['/', '_']).take(3).find_map(after);
    let platform = match (named, platforms.get(directory)) {
        (Some(platform), _) if !platform.is_empty() => platform,
        (Some(_), None) | (_, Some(false)) => String::new(),
        _ => directory.to_owned(),
    };
    Some(format!("{name}{platform}"))
}

/// The names of a type and of its member that a symbol or a parameter belongs to.
pub(super) fn member(symbol: &str) -> (String, String) {
    let of = overload(symbol).map_or(symbol.trim_end_matches(['.', '#']), |(start, _)| start);
    let mut parts = of
        .rsplit(['#', '/', ' '])
        .map(|p| p.trim_matches('`').to_owned());
    let name = parts.next().unwrap_or_default();
    let of = parts.next().filter(|_| !symbol.ends_with('#'));
    (of.unwrap_or_else(|| name.clone()), name)
}

/// Whether a name can be that of something that is declared here, after this text on
/// its line or on the one above: a type or a modifier is there, and no operator.
fn declares(line: &str, above: &str) -> bool {
    let (text, own) = match (line.trim(), above.trim()) {
        ("", above) => (
            above,
            !above.starts_with(['#', '/']) && !above.ends_with(')'),
        ),
        (line, _) => (line, true),
    };
    let word = |c: char| c.is_alphanumeric() || c == '_';
    let last = text.rsplit(|c| !word(c)).next().unwrap_or_default();
    let call = [
        "return", "await", "new", "throw", "else", "do", "in", "is", "or", "and", "not",
    ];
    let of_type = text.ends_with(['>', ']', ')', '?', '*']) && !text.ends_with("=>");
    own && !call.contains(&last) && (of_type || !last.is_empty())
}

/// What this file declares in an #if, each with its type and itself, and whether that
/// is code which the index does not have. It has nothing on those rows.
pub(super) fn conditional(
    text: &str,
    words: &[(usize, usize, &str)],
    rows: Option<&HashSet<usize>>,
    found: &mut HashMap<(String, String), bool>,
) {
    if rows.is_some() && !text.contains('#') {
        return;
    }
    let mut depth = usize::from(rows.is_none());
    let (mut at, mut lines) = (0, vec![]);
    for line in text.split_inclusive(['\n', '\r', '\u{85}', '\u{2028}', '\u{2029}']) {
        if !(line == "\n" && text[..at].ends_with('\r')) {
            let directive = line.trim_start_matches('\u{feff}').trim_start();
            let directive = directive.strip_prefix('#').unwrap_or_default().trim_start();
            if directive.starts_with("if") {
                depth += 1;
            } else if directive.starts_with("endif") {
                depth = depth.saturating_sub(1);
            }
            lines.push((at, line, depth > 0));
        }
        at += line.len();
    }
    let (mut types, mut members) = (HashSet::new(), HashMap::<_, bool>::new());
    for (_, _, name) in words {
        // Each word is a part of the text.
        let at = name.as_ptr() as usize - text.as_ptr() as usize;
        let row = lines.partition_point(|line| line.0 <= at) - 1;
        let (start, line, some) = lines[row];
        let before = line[..at - start].trim_end();
        let left_out = rows.is_none_or(|rows| !rows.contains(&row));
        let kinds = ["class", "struct", "interface", "record", "enum"];
        if kinds.iter().any(|kind| before.ends_with(kind)) {
            types.insert(*name);
            for member in [name, ".ctor"].into_iter().filter(|_| some) {
                let of = (name.to_string(), member.to_string());
                *found.entry(of).or_default() |= left_out;
            }
            continue;
        }
        let above = row.checked_sub(1).map_or("", |row| lines[row].1);
        if some && declares(before, above) {
            *members.entry(*name).or_default() |= left_out;
        }
    }
    for of in types {
        for (&name, left_out) in &members {
            // A constructor is not its type.
            let name = if name == of { ".ctor" } else { name };
            *found.entry((of.to_owned(), name.to_owned())).or_default() |= left_out;
        }
    }
}

/// Where two projects that both compile a file mean different things in it, and what
/// the first document cannot answer for: symbols that the other one declares in
/// another branch of an #if, and methods whose overloads they count differently.
pub(super) fn differ(one: &Bytes, other: &Bytes) -> Result<(HashSet<Place>, HashSet<String>)> {
    let (one, declared) = read(one)?;
    let (other, elsewhere) = read(other)?;
    let (mut places, mut unsure) = (HashSet::new(), HashSet::new());
    let local = |symbol: &str| symbol.starts_with("local ");
    for (at, a) in one {
        let Some(b) = other.get(&at) else {
            continue;
        };
        // Each counts its local names from zero.
        let same = match local(&a) && local(b) {
            true => declared.get(&a) == elsewhere.get(b),
            false => a == *b,
        };
        if !same {
            places.insert(at);
            let both = [a.as_str(), b].into_iter().filter_map(overload);
            unsure.extend(both.map(|(start, _)| start.to_owned()));
        }
    }
    for (symbol, at) in elsewhere {
        let known = declared.get(&symbol).is_some_and(|d| at.is_subset(d));
        if !known && !local(&symbol) {
            unsure.insert(symbol);
        }
    }
    Ok((places, unsure))
}

type Place = [usize; 4];

/// The symbol at each place of a document, and the places that declare each.
#[allow(clippy::type_complexity)]
fn read(record: &Bytes) -> Result<(HashMap<Place, String>, HashMap<String, HashSet<Place>>)> {
    let (mut sites, mut declared) = (HashMap::new(), HashMap::<_, HashSet<_>>::new());
    for site in wire::Document::decode(record.clone())?.occurrences {
        let site = wire::Occurrence::decode(site)?;
        let at = site.bounds()?;
        if site.roles & 1 != 0 {
            declared.entry(site.symbol.clone()).or_default().insert(at);
        }
        sites.insert(at, site.symbol);
    }
    Ok((sites, declared))
}
