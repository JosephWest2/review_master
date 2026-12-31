//! Finds declarations by a part of their name. It reads the names where the index
//! has them, so that there is no second copy of all names in memory.
use super::{Definition, File, Index, Kind, Span, Symbols, resolve};
use crate::Grammar;
use serde::Serialize;
use std::cmp::{Ordering, Reverse};

#[derive(Debug, Serialize)]
pub struct Found<'a> {
    /// With what it is inside of, as in `SessionStore.load`.
    pub name: String,
    /// The characters of `name` that match, by position.
    pub marks: Vec<u32>,
    pub kind: &'static str,
    pub path: &'a str,
    #[serde(flatten)]
    pub span: Span,
    /// Only the base of the comparison has it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub removed: bool,
}

/// Whether a declaration that is not local belongs in a list of names, so no fields,
/// variables and modules.
fn listed(grammar: Grammar, name: &str, d: &Definition) -> bool {
    if d.type_parameter {
        return false;
    }
    match d.kind {
        // A prototype in C is a declaration, whose definition can be elsewhere.
        Kind::Function
        | Kind::Method
        | Kind::Type
        | Kind::Constant
        | Kind::Macro
        | Kind::Declaration => true,
        // Only a word or how they are written says that these are constants.
        Kind::Variable | Kind::Field => {
            function_value(grammar, d)
                || prototype(grammar, d)
                || match grammar {
                    Grammar::Python => {
                        name.chars().any(char::is_uppercase)
                            && !name.chars().any(char::is_lowercase)
                    }
                    Grammar::Java => says(d, "static") && says(d, "final"),
                    Grammar::CSharp => says(d, "const") || says(d, "static") && says(d, "readonly"),
                    _ => says(d, "const") || says(d, "constexpr"),
                }
        }
        _ => false,
    }
}

/// Whether the declaration has this word among its first ones.
fn says(d: &Definition, word: &str) -> bool {
    d.signature.split_whitespace().take(6).any(|w| w == word)
}

/// `const load = () => …` and the like are the functions of JavaScript.
fn function_value(grammar: Grammar, d: &Definition) -> bool {
    if resolve::family(grammar) != Grammar::Typescript {
        return false;
    }
    let Some((_, value)) = d.signature.split_once(" = ") else {
        return false;
    };
    let value = value.trim_start().trim_start_matches("async ");
    let one = value
        .split_once(" =>")
        .map_or("", |(parameter, _)| parameter);
    value.starts_with("function")
        || value.starts_with(['(', '<']) && value.contains("=>")
        || !one.is_empty() && one.chars().all(|c| c.is_alphanumeric() || "_$".contains(c))
}

/// `void load();` in a class of C++, whose body is elsewhere.
fn prototype(grammar: Grammar, d: &Definition) -> bool {
    grammar == Grammar::Cpp
        && d.kind == Kind::Field
        && d.owner.is_some()
        && (d.signature.split_once('(')).is_some_and(|(_, rest)| !rest.starts_with(['*', '&']))
        && !d.signature.contains('=')
}

/// What a list calls it.
fn label(grammar: Grammar, name: &str, d: &Definition) -> &'static str {
    match d.kind {
        Kind::Method => "method",
        Kind::Macro => "macro",
        Kind::Declaration => "declaration",
        Kind::Type => {
            const TYPES: [&str; 7] = [
                "class",
                "interface",
                "struct",
                "enum",
                "trait",
                "union",
                "record",
            ];
            // Before the name, or right after it in Go. What follows is not about it, as in
            // `type A = { class: B }`.
            let words = d
                .signature
                .split(|c: char| !c.is_alphanumeric() && c != '_');
            let words: Vec<_> = words.collect();
            let at = words.iter().position(|word| *word == name);
            let near = words.iter().take(at.map_or(0, |at| at + 2));
            let word = near
                .copied()
                .find_map(|word| TYPES.into_iter().find(|t| *t == word));
            word.unwrap_or("type")
        }
        // `exports.LIMIT = 1` is one for the index.
        Kind::Function if !d.signature.starts_with("exports.") => "function",
        _ if function_value(grammar, d) => "function",
        _ if prototype(grammar, d) => "method",
        _ => "constant",
    }
}

struct Term {
    word: Vec<char>,
    // The same in bytes, for the first look at each name.
    bytes: Option<Vec<u8>>,
    sensitive: bool,
    prefix: bool,
    suffix: bool,
    exclude: bool,
    // Letter for letter.
    literal: bool,
}

impl Term {
    /// `'word`, `^word`, `word$` and `!word` mean what they do in *Find a file*.
    fn new(raw: &str) -> Self {
        let marked = |raw: &mut &str, mark: char| {
            let rest = raw.strip_prefix(mark).filter(|rest| !rest.is_empty());
            *raw = rest.unwrap_or(raw);
            rest.is_some()
        };
        let mut word = raw;
        let exclude = marked(&mut word, '!');
        let prefix = marked(&mut word, '^');
        let exact = !prefix && marked(&mut word, '\'');
        let end = word
            .strip_suffix('$')
            .filter(|rest| !rest.is_empty() && !exact);
        let suffix = end.is_some();
        let word = end.unwrap_or(word);
        Self {
            word: word.chars().collect(),
            bytes: word.is_ascii().then(|| word.into()),
            sensitive: word.chars().any(|c| lower(c) != c),
            prefix,
            suffix,
            exclude,
            literal: prefix || suffix || exact || exclude,
        }
    }
    fn is(&self, c: char, wanted: char) -> bool {
        c == wanted || !self.sensitive && lower(c) == wanted
    }
    /// Whether its letters are there in this order.
    fn within(&self, parts: [&str; 3]) -> bool {
        let Some(bytes) = &self.bytes else {
            let mut text = parts.into_iter().flat_map(str::chars);
            return (self.word.iter()).all(|&wanted| text.any(|c| self.is(c, wanted)));
        };
        let mut j = 0;
        for part in parts {
            for &b in part.as_bytes() {
                if b == bytes[j] || !self.sensitive && b.to_ascii_lowercase() == bytes[j] {
                    j += 1;
                    if j == bytes.len() {
                        return true;
                    }
                }
            }
        }
        false
    }
}

fn lower(c: char) -> char {
    if c.is_ascii() {
        return c.to_ascii_lowercase();
    }
    c.to_lowercase().next().unwrap_or(c)
}

/// The best place of each letter so far, and what it is worth.
#[derive(Clone, Copy)]
struct Hit {
    at: usize,
    score: i32,
    run: i32,
    prev: u32,
}
const NONE: u32 = u32::MAX;

/// Whether a word starts at a letter, which then counts for more.
fn bonus(text: &[char], base: usize, at: usize) -> i32 {
    let Some(before) = at.checked_sub(1).map(|i| text[i]) else {
        return 10;
    };
    let c = text[at];
    if at == base {
        9
    } else if !before.is_alphanumeric() {
        8
    } else if before.is_ascii_lowercase() && c.is_ascii_uppercase()
        || !before.is_ascii_digit() && c.is_ascii_digit()
    {
        7
    } else {
        0
    }
}

/// The same worth as in *Find a file* (`best` in `fuzzy.ts`), with the name in the place
/// of the last part of a path.
fn best(text: &[char], base: usize, term: &Term, hits: &mut Vec<Hit>) -> Option<Hit> {
    hits.clear();
    let mut row = 0..0;
    let mut winner = None;
    for (j, &wanted) in term.word.iter().enumerate() {
        let start = hits.len();
        let (mut k, mut gap) = (row.start, None::<usize>);
        winner = None;
        for at in j..text.len() {
            if !term.is(text[at], wanted)
                || term.prefix && at != j && at != base + j
                || term.suffix && at + term.word.len() != text.len() + j
            {
                continue;
            }
            while k < row.end && hits[k].at + 1 < at {
                let worth = |h: Hit| h.score + h.at as i32;
                if gap.is_none_or(|g| worth(hits[k]) > worth(hits[g])) {
                    gap = Some(k);
                }
                k += 1;
            }
            let bonus = bonus(text, base, at);
            let mut hit = Hit {
                at,
                score: 16 + 2 * bonus + if at >= base { 4 } else { 0 },
                run: bonus,
                prev: NONE,
            };
            if j > 0 {
                hit.score = i32::MIN;
                if let Some(g) = gap.filter(|_| !term.literal) {
                    hit.score = hits[g].score + 16 + bonus - 3 - (at - hits[g].at - 2) as i32;
                    hit.prev = g as u32;
                }
                if k < row.end && hits[k].at + 1 == at {
                    let before = hits[k];
                    let run = if bonus >= 8 && bonus > before.run {
                        bonus
                    } else {
                        before.run
                    };
                    let score = before.score + 16 + run.max(bonus).max(4);
                    if score >= hit.score {
                        hit = Hit {
                            at,
                            score,
                            run,
                            prev: k as u32,
                        };
                    }
                }
                if hit.prev == NONE {
                    continue;
                }
            }
            hits.push(hit);
            if winner.is_none_or(|w: Hit| hit.score > w.score) {
                winner = Some(hit);
            }
        }
        winner?;
        row = start..hits.len();
    }
    winner
}

struct Query {
    terms: Vec<Term>,
}

impl Query {
    fn new(text: &str) -> Self {
        Self {
            terms: text.split_whitespace().map(Term::new).collect(),
        }
    }
    /// Most names fail here, before anything is copied.
    fn possible(&self, grammar: Grammar, name: &str, owner: Option<&str>) -> bool {
        let before = match owner {
            Some(owner) if !owner.is_empty() => [owner, separator(grammar)],
            _ => ["", ""],
        };
        (self.terms.iter()).all(|term| term.exclude || term.within([before[0], before[1], name]))
    }
}

fn separator(grammar: Grammar) -> &'static str {
    match grammar {
        Grammar::Rust | Grammar::Cpp | Grammar::Php => "::",
        _ => ".",
    }
}

/// The name as a list shows it, and where the name itself starts.
fn whole(symbols: &Symbols, name: &str, owner: Option<&str>, text: &mut Vec<char>) -> usize {
    text.clear();
    if let Some(owner) = owner.filter(|owner| !owner.is_empty()) {
        text.extend(owner.chars().chain(separator(symbols.grammar).chars()));
    }
    let base = text.len();
    text.extend(name.chars());
    base
}

struct Row<'a> {
    rank: i32,
    file: &'a File,
    name: &'a str,
    d: &'a Definition,
}

impl Row<'_> {
    fn span(&self) -> Span {
        self.file.symbols.names[self.d.pos as usize].span
    }
    /// The best first, then the short ones, then in a fixed order.
    fn order(&self, other: &Self) -> Ordering {
        let key = |r: &Self| {
            let owner = r.d.owner.as_deref().map_or(0, str::len);
            (
                Reverse(r.rank),
                r.d.kind == Kind::Declaration,
                r.name.len() + owner,
            )
        };
        (key(self).cmp(&key(other)))
            .then_with(|| self.file.path.cmp(&other.file.path))
            .then_with(|| self.d.pos.cmp(&other.d.pos))
    }
}

impl Index {
    /// The declarations that match, the best first, and how many there are. Without a
    /// query it is all of them, in the order of each file.
    pub fn find(&self, query: &str, path: Option<&str>, most: usize) -> (Vec<Found<'_>>, usize) {
        self.find_without(None, query, path, most)
    }

    /// Those of a base that the changed files of `head` no longer have. One that moved
    /// to another file is still there.
    pub fn find_removed(
        &self,
        head: &Index,
        query: &str,
        path: Option<&str>,
        most: usize,
    ) -> (Vec<Found<'_>>, usize) {
        self.find_without(Some(head), query, path, most)
    }

    fn changed_has(&self, grammar: Grammar, name: &str, d: &Definition) -> bool {
        let files = self.definitions.get(&resolve::family(grammar));
        let mut files = files
            .and_then(|names| names.get(name))
            .into_iter()
            .flatten();
        files.any(|&id| {
            let file = &self.files[id];
            file.changed
                && file
                    .named(name)
                    .any(|other| !other.local && other.owner == d.owner)
        })
    }

    /// Whether the parser reads the names in this kind of file. A limit can still have
    /// left this one out.
    pub fn reads(&self, path: &str) -> bool {
        let read = |&id: &usize| self.files[id].symbols.grammar.navigable();
        self.paths.get(path).is_some_and(read) || self.left_out.contains_key(path)
    }

    /// How many source files have no names here, because of a limit.
    pub fn unread_count(&self) -> usize {
        self.left_out.len()
    }

    fn find_without(
        &self,
        head: Option<&Index>,
        query: &str,
        path: Option<&str>,
        most: usize,
    ) -> (Vec<Found<'_>>, usize) {
        let query = Query::new(query);
        let files = match path {
            Some(path) => match self.paths.get(path) {
                Some(&id) => &self.files[id..=id],
                None => &[],
            },
            None => &self.files[..],
        };
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get().clamp(1, 4));
        let each = files.len().div_ceil(threads).max(512);
        let mut parts: Vec<_> = std::thread::scope(|scope| {
            let work = |files| {
                let query = &query;
                move || matching(files, head, query, most)
            };
            let mut chunks = files.chunks(each);
            let first = chunks.next();
            let others: Vec<_> = chunks.map(|files| scope.spawn(work(files))).collect();
            let mut parts: Vec<_> = first.map(|files| work(files)()).into_iter().collect();
            parts.extend(others.into_iter().map(|t| t.join().expect("search")));
            parts
        });
        let total = parts.iter().map(|(_, n)| n).sum();
        let mut rows: Vec<_> = parts
            .iter_mut()
            .flat_map(|(rows, _)| rows.drain(..))
            .collect();
        rows.sort_unstable_by(Row::order);
        rows.truncate(most);
        let found = rows.iter().map(|row| found(row, &query, head.is_some()));
        (found.collect(), total)
    }
}

fn matching<'a>(
    files: &'a [File],
    head: Option<&Index>,
    query: &Query,
    most: usize,
) -> (Vec<Row<'a>>, usize) {
    let (mut rows, mut total): (Vec<Row>, _) = (vec![], 0);
    let (mut text, mut hits) = (vec![], vec![]);
    for file in files.iter().filter(|f| head.is_none() || f.changed) {
        for (name, defs) in &file.symbols.definitions {
            for d in defs {
                let owner = d.owner.as_deref();
                if d.local || !query.possible(file.symbols.grammar, name, owner) {
                    continue;
                }
                if !listed(file.symbols.grammar, name, d)
                    || file.cppm && file.symbols.directive(d)
                    || head.is_some_and(|h| h.changed_has(file.symbols.grammar, name, d))
                {
                    continue;
                }
                let mut rank = i32::from(file.changed);
                if query.terms.is_empty() {
                    rank = -(d.pos.min(i32::MAX as u32) as i32);
                } else {
                    let base = whole(&file.symbols, name, owner, &mut text);
                    let worth = query.terms.iter().map(|term| {
                        let hit = best(&text, base, term, &mut hits);
                        match term.exclude {
                            true => hit.is_none().then_some(0),
                            false => Some(hit?.score),
                        }
                    });
                    let Some(worth) = worth.sum::<Option<i32>>() else {
                        continue;
                    };
                    rank += worth;
                }
                total += 1;
                rows.push(Row {
                    rank,
                    file,
                    name,
                    d,
                });
                if rows.len() >= 4 * most.max(1) {
                    rows.select_nth_unstable_by(most, Row::order);
                    rows.truncate(most);
                }
            }
        }
    }
    (rows, total)
}

fn found<'a>(row: &Row<'a>, query: &Query, removed: bool) -> Found<'a> {
    let (mut text, mut hits) = (vec![], vec![]);
    let owner = row.d.owner.as_deref();
    let base = whole(&row.file.symbols, row.name, owner, &mut text);
    let mut marks = vec![];
    for term in &query.terms {
        let mut hit = best(&text, base, term, &mut hits);
        while let Some(h) = hit {
            marks.push(h.at as u32);
            hit = hits.get(h.prev as usize).copied();
        }
    }
    marks.sort_unstable();
    marks.dedup();
    Found {
        name: text.into_iter().collect(),
        marks,
        kind: label(row.file.symbols.grammar, row.name, row.d),
        path: &row.file.path,
        span: row.span(),
        removed,
    }
}
